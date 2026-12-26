//! Explicit output-only recording. Never capture typed keys. Like a screen
//! export, echoed text can still contain secrets and requires user consent.
use super::*;
use gpui_kit::component::menu::PopupMenu;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

trait JournalPermissions {
    fn journal_permissions(&mut self);
}

const PART_BYTES: usize = 8 * 1024 * 1024;
const PARTS: u8 = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Screen,
    Selection,
    Plain,
    Raw,
}

fn create(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    options.journal_permissions();
    options.open(path)
}

struct Segments {
    file: File,
    path: PathBuf,
    size: usize,
    part: u8,
}

impl Segments {
    fn new(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            file: create(&path)?,
            path,
            size: 0,
            part: 1,
        })
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.size + bytes.len() > PART_BYTES {
            self.file.flush()?;
            if self.part >= PARTS {
                return Err(io::Error::other(label("terminal.log.limit")));
            }
            self.part += 1;
            let mut path = self.path.as_os_str().to_os_string();
            path.push(format!(".{}", self.part));
            self.file = create(Path::new(&path))?;
            self.size = 0;
        }
        self.file.write_all(bytes)?;
        self.size += bytes.len();
        Ok(())
    }
}

#[derive(Default)]
struct Plain {
    text: String,
    line_started: bool,
    pending_cr: bool,
}

impl Plain {
    fn newline(&mut self) {
        self.text.push('\n');
        self.pending_cr = false;
        self.line_started = false;
    }
}

impl vte::Perform for Plain {
    fn print(&mut self, c: char) {
        if self.pending_cr {
            self.newline();
        }
        if !self.line_started {
            self.text.push_str(
                &chrono::Utc::now()
                    .format("[%Y-%m-%dT%H:%M:%SZ] ")
                    .to_string(),
            );
            self.line_started = true;
        }
        self.text.push(c);
    }

    fn execute(&mut self, b: u8) {
        match b {
            b'\t' => self.print('\t'),
            b'\r' => self.pending_cr = true,
            b'\n' => self.newline(),
            _ => {}
        }
    }
}

fn record(path: PathBuf, mode: Mode, reader: async_channel::Receiver<Vec<u8>>) -> io::Result<()> {
    let mut files = Segments::new(path)?;
    let mut parser = vte::Parser::new();
    let mut plain = Plain::default();
    while let Ok(bytes) = reader.recv_blocking() {
        if mode == Mode::Raw {
            files.append(&bytes)?;
        } else {
            parser.advance(&mut plain, &bytes);
            files.append(plain.text.as_bytes())?;
            plain.text.clear();
        }
    }
    if plain.pending_cr {
        files.append(b"\n")?;
    }
    files.file.flush()
}

impl Shell {
    // Neither an imported profile nor a remote process may choose a path or
    // silently start recording. Offer this only inside the relevant tab.
    pub(super) fn logging_offer(&self, mode: Logging, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(
                Button::new("term-profile-log")
                    .small()
                    .label(label(mode.label()))
                    .on_click(cx.listener(move |s, _, win, cx| {
                        s.confirm_log(
                            if mode == Logging::Raw {
                                Mode::Raw
                            } else {
                                Mode::Plain
                            },
                            win,
                            cx,
                        );
                    })),
            )
            .child(
                Button::new("term-profile-log-dismiss")
                    .small()
                    .ghost()
                    .label(label("common.dismiss"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.log_offer = None;
                        cx.notify();
                    })),
            )
    }

    pub(super) fn record_output(&mut self, bytes: &[u8]) {
        if let Some(queue) = &self.recording
            && queue.try_send(bytes.to_vec()).is_err()
        {
            self.recording = None;
            self.error = Some(label("terminal.log.stopped"));
        }
    }

    fn start_recording(&mut self, path: PathBuf, mode: Mode, cx: &mut Context<Self>) {
        if self.locked() || self.closed || self.recording.is_some() {
            return;
        }
        let (input, output) = async_channel::bounded(64);
        let (done, result) = async_channel::bounded(1);
        let worker = std::thread::Builder::new()
            .name("terminal-log".into())
            .spawn(move || {
                let _ = done.send_blocking(record(path, mode, output));
            });
        if let Err(e) = worker {
            self.error = Some(e.to_string());
            cx.notify();
            return;
        }
        self.log_id += 1;
        let id = self.log_id;
        self.log_offer = None;
        self.recording = Some(input);
        self.error = None;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let finished = result.recv().await;
            let _ = owner.update(cx, |s, cx| {
                if s.log_id == id {
                    s.recording = None;
                    if let Ok(Err(e)) = finished {
                        s.error = Some(e.to_string());
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn save_output(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let directory = std::env::home_dir().unwrap_or_default();
        let (name, snapshot) = match mode {
            Mode::Plain => ("terminal.log", None),
            Mode::Raw => ("terminal.bin", None),
            Mode::Screen => ("screen.txt", Some(self.parser.screen().contents())),
            Mode::Selection => {
                let Some(selection) = self.pointer.selected else {
                    return;
                };
                ("selection.txt", Some(selection.text(self.parser.screen())))
            }
        };
        let snapshot = snapshot.map(zeroize::Zeroizing::new);
        let filename = cx.prompt_for_new_path(&directory, Some(name));
        let epoch = self.epoch;
        cx.spawn(async move |owner, cx| {
            let Ok(Ok(Some(path))) = filename.await else {
                return;
            };
            let _ = owner.update(cx, |s, cx| {
                if s.locked() || s.epoch != epoch {
                    return;
                }
                if let Some(contents) = snapshot {
                    let job = cx.background_spawn(async move {
                        create(&path)?.write_all(contents.as_bytes())
                    });
                    cx.spawn(async move |owner, cx| {
                        if let Err(e) = job.await {
                            let _ = owner.update(cx, |s, cx| {
                                s.error = Some(e.to_string());
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                } else {
                    s.start_recording(path, mode, cx);
                }
            });
        })
        .detach();
    }

    fn confirm_log(&self, mode: Mode, win: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || self.closed {
            return;
        }
        let owner = cx.weak_entity();
        let epoch = self.epoch;
        win.open_alert_dialog(cx, move |d, _, _| {
            let owner = owner.clone();
            d.confirm()
                .title(label(if mode == Mode::Raw {
                    "terminal.log.raw"
                } else {
                    "terminal.log.text"
                }))
                .footer(commands::buttons("common.start"))
                .child(label("terminal.log.warn"))
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if s.epoch == epoch {
                            s.save_output(mode, cx)
                        }
                    });
                    true
                })
        });
    }

    pub(super) fn log_menu(
        menu: PopupMenu,
        owner: &WeakEntity<Self>,
        closed: bool,
        recording: bool,
        selected: bool,
    ) -> PopupMenu {
        let save = owner.clone();
        let selection = owner.clone();
        let mut menu = menu
            .separator()
            .item(
                PopupMenuItem::new(label("terminal.log.export")).on_click(move |_, _, cx| {
                    let _ = save.update(cx, |s, cx| s.save_output(Mode::Screen, cx));
                }),
            )
            .item(
                PopupMenuItem::new(label("terminal.log.export_selection"))
                    .disabled(!selected)
                    .on_click(move |_, _, cx| {
                        let _ = selection.update(cx, |s, cx| s.save_output(Mode::Selection, cx));
                    }),
            );
        if !closed {
            let inspector = owner.clone();
            menu = menu.item(PopupMenuItem::new(label("terminal.hex.title")).on_click(
                move |_, win, cx| {
                    let _ = inspector.update(cx, |s, cx| s.confirm_hex(win, cx));
                },
            ));
        }
        if recording {
            let stop = owner.clone();
            return menu.item(PopupMenuItem::new(label("terminal.log.stop")).on_click(
                move |_, _, cx| {
                    let _ = stop.update(cx, |s, cx| {
                        s.recording = None;
                        cx.notify();
                    });
                },
            ));
        }
        if !closed {
            for (key, mode) in [
                ("terminal.log.text", Mode::Plain),
                ("terminal.log.raw", Mode::Raw),
            ] {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(label(key)).on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |s, cx| s.confirm_log(mode, win, cx));
                }));
            }
        }
        menu
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, PART_BYTES, Segments, record};
    #[test]
    fn text_keeps_chunked_unicode_strips_osc_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let (tx, rx) = async_channel::unbounded();
        for b in "abc\x1b]7;file:///hidden\x07\x1b[34mЖ\r\n".as_bytes() {
            tx.try_send(vec![*b]).unwrap();
        }
        drop(tx);
        record(path.clone(), Mode::Plain, rx).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with("Z] abcЖ\n"));
        assert!(!text.contains("hidden"));
        assert!(Segments::new(path).is_err());
    }

    #[test]
    fn rotation_uses_new_files_and_preserves_binary_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mut output = Segments::new(dir.path().join("session.bin")).unwrap();
        output.append(&[0, 255]).unwrap();
        output.size = PART_BYTES;
        output.append(b"next").unwrap();
        assert_eq!(
            std::fs::read(dir.path().join("session.bin")).unwrap(),
            [0, 255]
        );
        assert_eq!(
            std::fs::read(dir.path().join("session.bin.2")).unwrap(),
            b"next"
        );
    }
}
