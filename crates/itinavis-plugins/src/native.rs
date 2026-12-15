use super::{Plugin, sdk};
use libloading::Library;
use std::path::Path;

type Query = unsafe extern "C" fn(u32, u64) -> u64;
type Bytes = unsafe extern "C" fn(u32, *const u8, usize) -> u64;

pub(super) struct Module {
    _library: Library,
    query: Query,
    bytes: Option<Bytes>,
}

impl Module {
    pub(super) unsafe fn symbol<T: Copy>(&self, name: &[u8]) -> Option<T> {
        // SAFETY: the public caller supplies the signature for this export.
        unsafe { self._library.get::<T>(name) }
            .ok()
            .map(|symbol| *symbol)
    }
    pub(super) fn bytes(&self, op: u32, data: &[u8]) -> std::io::Result<u64> {
        let callback = self.bytes.ok_or(std::io::ErrorKind::Unsupported)?;
        // SAFETY: data stays live and read-only during this synchronous call.
        Ok(unsafe { callback(op, data.as_ptr(), data.len()) })
    }

    pub(super) fn query(&self, op: u32, key: u64) -> u64 {
        // SAFETY: the module is retained for the entire call. ABI v1 accepts
        // all integer inputs and never shares an allocator or Rust objects.
        unsafe { (self.query)(op, key) }
    }

    pub(super) fn load(directory: &Path, id: Plugin) -> Result<Self, &'static str> {
        if !directory.is_absolute() {
            return Err("missing");
        }
        let path = directory.join(format!(
            "itinavis-{}.{}",
            id.id(),
            std::env::consts::DLL_EXTENSION
        ));
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err("missing");
        }
        // SAFETY: native plugins are trusted installed code. Load a known
        // basename by absolute path only, never from a document, PATH or cwd.
        let library = unsafe { Library::new(&path) }.map_err(|_| "invalid")?;
        // SAFETY: the versioned export has a fixed scalar C calling convention.
        let query = *unsafe { library.get::<Query>(b"itinavis_plugin_v1\0") }
            .map_err(|_| "incompatible")?;
        // SAFETY: optional v1 byte operations accept a borrowed slice only.
        let bytes = unsafe { library.get::<Bytes>(b"itinavis_plugin_bytes_v1\0") }
            .ok()
            .map(|symbol| *symbol);
        let module = Self {
            _library: library,
            query,
            bytes,
        };
        if module.query(sdk::VERSION, 0) != sdk::ABI
            || module.query(sdk::SLOT, 0) != id.bit()
            || module.query(sdk::PROBE, sdk::symbol(id.id())) != 1
            || module.query(sdk::REVISION, 0) == 0
            || (matches!(
                id,
                Plugin::Ssh | Plugin::Sftp | Plugin::Ftp | Plugin::S3 | Plugin::Import
            ) && (module.query(sdk::REVISION, 0) < 2 || module.bytes.is_none()))
            // These adapters need another engine even when installed alone.
            // Reject stale registration-only copies that omit the dependency.
            || (id == Plugin::Http && module.query(sdk::REQUIRES, 0) & Plugin::WebDav.bit() == 0)
            || (id == Plugin::Sftp && module.query(sdk::REQUIRES, 0) & Plugin::Ssh.bit() == 0)
            || module.query(sdk::REQUIRES, 0)
                & !Plugin::ALL.iter().fold(0, |mask, p| mask | p.bit())
                != 0
        {
            return Err("incompatible");
        }
        super::bridge::bind(&module, id)?;
        Ok(module)
    }
}
