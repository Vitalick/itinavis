//! SSH policy ABI. Channel contents, credentials and host keys never cross
//! this interface. The host checks both queue sizes before allocating.

/// Key: PTY or EXEC. Reply: output route in the low byte, then PTY queue
/// capacities (16 bits each, input first). Zero indicates no such profile.
pub const CHANNEL: u32 = 0x100;
pub const PTY: u64 = 1;
pub const EXEC: u64 = 2;
pub const MERGE_EXTENDED: u64 = 1;
pub const SEPARATE_EXTENDED: u64 = 2;
pub const IGNORE_EXTENDED: u64 = 3;
pub const INPUT_SHIFT: u32 = 8;
pub const OUTPUT_SHIFT: u32 = 24;

/// Bytes: SSH exit-signal name. Reply: conventional shell status (129..255)
/// or zero for an unknown signal. An explicit exit-status has precedence.
pub const SIGNAL_STATUS: u32 = 0x101;
