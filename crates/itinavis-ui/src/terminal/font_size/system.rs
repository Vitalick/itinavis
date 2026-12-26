use super::FontSize;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(windows, target_os = "macos")))]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos::Platform;
#[cfg(not(any(windows, target_os = "macos")))]
use unix::Platform;
#[cfg(windows)]
use windows::Platform;

pub(in crate::terminal) const FONT: &str = Platform::FAMILY;

trait TerminalFont {
    const FAMILY: &'static str;

    fn default_size(&self) -> Option<f64> {
        None
    }
}

fn resolve(source: &impl TerminalFont) -> u16 {
    source
        .default_size()
        .map(|n| n.round() as u16)
        .filter(|n| FontSize::RANGE.contains(n))
        .unwrap_or(FontSize::DEFAULT)
}

impl FontSize {
    pub(crate) fn system_default() -> u16 {
        resolve(&Platform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Source(Option<f64>);
    impl TerminalFont for Source {
        const FAMILY: &'static str = "monospace";

        fn default_size(&self) -> Option<f64> {
            self.0
        }
    }
    #[test]
    fn use_only_supported_terminal_sizes() {
        for value in [None, Some(f64::NAN), Some(-1.), Some(97.)] {
            assert_eq!(resolve(&Source(value)), 14);
        }
        assert_eq!(resolve(&Source(Some(11.25))), 11);
        assert!(FontSize::RANGE.contains(&FontSize::system_default()));
    }
}
