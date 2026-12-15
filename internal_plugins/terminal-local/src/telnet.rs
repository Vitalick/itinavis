//! Streaming Telnet options used by character terminals. Only terminal type
//! and the grid size can be disclosed by the option handler.
use itinavis_terminal::Emulation;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;
const BINARY: u8 = 0;
const ECHO: u8 = 1;
const SGA: u8 = 3;
const TTYPE: u8 = 24;
const NAWS: u8 = 31;

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Text,
    Escape,
    Option(u8),
    Sub,
    SubEscape,
}

pub(crate) struct Telnet {
    terminal: Emulation,
    state: State,
    sub: Vec<u8>,
    us: [bool; 256],
    them: [bool; 256],
    cols: u16,
    rows: u16,
    cr: bool,
}

fn escape(data: &[u8], out: &mut Vec<u8>) {
    for &byte in data {
        out.push(byte);
        if byte == IAC {
            out.push(byte);
        }
    }
}

impl Telnet {
    pub fn new(terminal: Emulation) -> Self {
        Self {
            terminal,
            state: State::default(),
            sub: Vec::new(),
            us: [false; 256],
            them: [false; 256],
            cols: 80,
            rows: 24,
            cr: false,
        }
    }
    pub fn resize(&mut self, cols: u16, rows: u16, out: &mut Vec<u8>) {
        self.cols = cols;
        self.rows = rows;
        if self.us[usize::from(NAWS)] {
            out.extend([IAC, SB, NAWS]);
            escape(&cols.to_be_bytes(), out);
            escape(&rows.to_be_bytes(), out);
            out.extend([IAC, SE]);
        }
    }

    fn option(&mut self, verb: u8, code: u8, out: &mut Vec<u8>) {
        let local = matches!(verb, DO | DONT);
        let enable = matches!(verb, DO | WILL);
        let allowed = if local {
            matches!(code, BINARY | SGA | TTYPE | NAWS)
        } else {
            matches!(code, BINARY | SGA | ECHO)
        };
        let (yes, no) = if local { (WILL, WONT) } else { (DO, DONT) };
        let active = if local { &mut self.us } else { &mut self.them };
        let active = &mut active[usize::from(code)];
        if enable && !allowed {
            out.extend([IAC, no, code]);
        } else if *active != enable {
            *active = enable;
            out.extend([IAC, if enable { yes } else { no }, code]);
            if local && enable && code == NAWS {
                self.resize(self.cols, self.rows, out);
            }
        }
    }
    pub fn send(&self, data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(data.len());
        escape(data, &mut bytes);
        bytes
    }
    pub fn feed(&mut self, data: &[u8], out: &mut Vec<u8>) -> Vec<u8> {
        let mut text = Vec::with_capacity(data.len());
        for &b in data {
            self.state = match (self.state, b) {
                (State::Text, IAC) => State::Escape,
                (State::Text, _) | (State::Escape, IAC) => {
                    if !self.cr || b != 0 || self.them[0] {
                        text.push(b);
                    }
                    self.cr = b == b'\r';
                    State::Text
                }
                (State::Escape, DO | DONT | WILL | WONT) => State::Option(b),
                (State::Escape, SB) => {
                    self.sub.clear();
                    State::Sub
                }
                (State::Escape, _) => State::Text,
                (State::Option(verb), _) => {
                    self.option(verb, b, out);
                    State::Text
                }
                (State::Sub, IAC) => State::SubEscape,
                (State::SubEscape, SE) => {
                    if self.sub.as_slice() == [TTYPE, 1] && self.us[usize::from(TTYPE)] {
                        out.extend([IAC, SB, TTYPE, 0]);
                        out.extend(self.terminal.term().bytes());
                        out.extend([IAC, SE]);
                    }
                    State::Text
                }
                (State::Sub | State::SubEscape, _) => {
                    if self.sub.len() < 3 {
                        self.sub.push(b);
                    }
                    State::Sub
                }
            };
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_options_and_subnegotiations_have_bounded_replies() {
        let mut t = Telnet::new(Emulation::Vt220);
        let mut out = Vec::new();
        assert_eq!(t.feed(&[b'a', IAC, WILL], &mut out), b"a");
        t.feed(
            &[ECHO, IAC, WILL, ECHO, IAC, DO, NAWS, IAC, DO, 38],
            &mut out,
        );
        assert_eq!(
            out,
            [
                IAC, DO, ECHO, IAC, WILL, NAWS, IAC, SB, NAWS, 0, 80, 0, 24, IAC, SE, IAC, WONT, 38
            ]
        );
        out.clear();
        t.resize(255, 60, &mut out);
        assert_eq!(out, [IAC, SB, NAWS, 0, IAC, IAC, 0, 60, IAC, SE]);
        out.clear();
        t.feed(&[IAC, DO, TTYPE, IAC, SB, TTYPE], &mut out);
        let text = t.feed(&[1, IAC, SE, IAC, IAC, b'\r', 0], &mut out);
        assert_eq!(out, b"\xff\xfb\x18\xff\xfa\x18\0vt220\xff\xf0");
        assert_eq!(text, [IAC, b'\r']);
        assert_eq!(t.send(&[IAC]), [IAC, IAC]);
        t.feed(&[IAC, SB], &mut out);
        t.feed(&[0; 8192], &mut out);
        assert!(t.sub.len() <= 3);
    }
}
