use super::FontSize;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod unsupported;

#[cfg(target_os = "macos")]
use macos::Platform;
#[cfg(not(target_os = "macos"))]
use unsupported::Platform;

trait TerminalFont {
    fn default_size(&self) -> Option<f64>;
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
