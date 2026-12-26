use super::{Metadata, Plugin, sdk};
use libloading::Library;
use std::path::Path;

type Query = unsafe extern "C" fn(u32, u64) -> u64;
type Bytes = unsafe extern "C" fn(u32, *const u8, usize) -> u64;

pub(super) struct Module {
    _library: Library,
    query: Query,
    bytes: Option<Bytes>,
    pub(super) metadata: Metadata,
    pub(super) sidebar: Vec<super::SidebarSection>,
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
        let path = directory.join(id.library_name());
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
        let mut module = Self {
            _library: library,
            query,
            bytes,
            metadata: Metadata::offline(id),
            sidebar: Vec::new(),
        };
        if module.query(sdk::VERSION, 0) != sdk::ABI
            || module.query(sdk::SLOT, 0) != id.bit()
            || module.query(sdk::PROBE, sdk::symbol(id.id())) != 1
            || module.query(sdk::REVISION, 0) == 0
            || (matches!(
                id,
                Plugin::Ssh | Plugin::Sftp | Plugin::Ftp | Plugin::S3 | Plugin::Import
            ) && (module.query(sdk::REVISION, 0) < 2 || module.bytes.is_none()))
            // Replacements can require extra modules, but cannot drop a
            // dependency the host relies on (e.g. the source viewer).
            || super::bundled_dependencies(id).0 & !module.query(sdk::REQUIRES, 0) != 0
            || module.query(sdk::REQUIRES, 0)
                & !Plugin::ALL.iter().fold(0, |mask, p| mask | p.bit())
                != 0
        {
            return Err("incompatible");
        }
        super::bridge::bind(&module, id)?;
        let bytes = module.registration(sdk::METADATA_LEN, sdk::METADATA_CHUNK)?;
        if !bytes.is_empty() {
            module.metadata = Metadata::read(&bytes, id.kind())?;
            if !module.metadata.settings.is_empty() {
                super::settings::bind(&module)?;
            }
        }
        let sidebar = module.registration(sdk::SIDEBAR_LEN, sdk::SIDEBAR_CHUNK)?;
        if !sidebar.is_empty() {
            module.sidebar = super::sidebar::read(&sidebar, |name| {
                module.query(sdk::MENU, sdk::symbol(name)) == 1
            })?;
        }
        Ok(module)
    }

    fn registration(&self, length: u32, chunk_op: u32) -> Result<Vec<u8>, &'static str> {
        let len = self.query(length, 0);
        if len > 65536 {
            return Err("invalid");
        }
        let mut bytes = vec![0; len as usize];
        for (index, chunk) in bytes.chunks_mut(8).enumerate() {
            let word = self.query(chunk_op, (index * 8) as u64);
            chunk.copy_from_slice(&word.to_le_bytes()[..chunk.len()]);
        }
        Ok(bytes)
    }
}
