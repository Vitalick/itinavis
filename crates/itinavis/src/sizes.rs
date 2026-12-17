//! Display units are independent of byte counts used by storage and byte ranges.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Units {
    #[default]
    Binary,
    Decimal,
    Bits,
    Bytes,
    KiB,
    MiB,
    GiB,
    KB,
    MB,
    GB,
    Kbit,
    Mbit,
    Gbit,
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);

impl Units {
    pub const ALL: [Self; 13] = [
        Self::Binary,
        Self::Decimal,
        Self::Bits,
        Self::Bytes,
        Self::KiB,
        Self::MiB,
        Self::GiB,
        Self::KB,
        Self::MB,
        Self::GB,
        Self::Kbit,
        Self::Mbit,
        Self::Gbit,
    ];
    pub fn apply(self) {
        ACTIVE.store(self as u8, Ordering::Relaxed);
    }
    pub fn active() -> Self {
        Self::ALL[ACTIVE.load(Ordering::Relaxed) as usize]
    }
    pub fn title(self) -> String {
        match self {
            Self::Binary => crate::label("units.iec"),
            Self::Decimal => crate::label("units.si"),
            Self::Bits => crate::label("units.bits"),
            Self::Bytes => crate::label("units.byte"),
            _ => self.scale().1.to_string(),
        }
    }

    fn scale(self) -> (f64, &'static str) {
        match self {
            Self::KiB => (1024., "KiB"),
            Self::MiB => (1048576., "MiB"),
            Self::GiB => (1073741824., "GiB"),
            Self::KB => (1e3, "kB"),
            Self::MB => (1e6, "MB"),
            Self::GB => (1e9, "GB"),
            Self::Kbit => (125., "kbit"),
            Self::Mbit => (125000., "Mbit"),
            Self::Gbit => (125000000., "Gbit"),
            _ => (1., "B"),
        }
    }

    pub fn format(self, bytes: u64) -> String {
        let exact = || format!("{bytes} {}", crate::label("units.byte"));
        let (value, suffix, precision) = match self {
            Self::Bytes => return exact(),
            Self::Binary | Self::Decimal | Self::Bits => {
                let (base, units) = match self {
                    Self::Binary => (1024., ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"]),
                    Self::Decimal => (1000., ["kB", "MB", "GB", "TB", "PB", "EB"]),
                    _ => (1000., ["kbit", "Mbit", "Gbit", "Tbit", "Pbit", "Ebit"]),
                };
                let mut value = bytes as f64 * if self == Self::Bits { 8. } else { 1. };
                if value < base {
                    return if self == Self::Bits {
                        format!("{} bit", bytes * 8)
                    } else {
                        exact()
                    };
                }
                let mut chosen = units[0];
                for unit in units {
                    value /= base;
                    chosen = unit;
                    if value < base {
                        break;
                    }
                }
                (value, chosen, 1)
            }
            _ => {
                let (scale, unit) = self.scale();
                (bytes as f64 / scale, unit, 3)
            }
        };
        let mut number = if bytes > 0 && value < 0.001 {
            "<0.001".into()
        } else {
            format!("{value:.precision$}")
        };
        if rust_i18n::locale().starts_with("ru") {
            number = number.replace('.', ",");
        }
        format!("{number} {suffix}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_bits_and_binary_are_distinct() {
        let normalized = |u: Units, size| u.format(size).replace(',', ".");
        assert_eq!(normalized(Units::Binary, 1 << 20), "1.0 MiB");
        assert_eq!(normalized(Units::Decimal, 1_000_000), "1.0 MB");
        assert_eq!(normalized(Units::Bits, 1_000_000), "8.0 Mbit");
        assert_eq!(normalized(Units::Mbit, 125_000), "1.000 Mbit");
        assert_eq!(normalized(Units::GB, 1), "<0.001 GB");
        assert!(Units::Bits.format(u64::MAX).ends_with("Ebit"));
    }
}
