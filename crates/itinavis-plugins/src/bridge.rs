//! Native providers use the host's resolved plugin dependencies. They must
//! never rediscover modules or read another profile from DLL-local statics.
use super::{Plugin, native::Module};
use std::{io, sync::OnceLock};

pub type HostQuery = unsafe extern "C" fn(u64, u32, u64, *const u8, usize, *mut u64) -> bool;
type Bind = unsafe extern "C" fn(HostQuery);
static HOST: OnceLock<HostQuery> = OnceLock::new();

/// # Safety
/// Query must implement the v1 signature and outlive every module operation.
pub unsafe fn install_bridge(query: HostQuery) {
    let _ = HOST.set(query);
}

/// Include once in every native module that calls host operations or services.
/// Both bindings are installed before the plugin can receive work.
#[macro_export]
macro_rules! export_host_bridge {
    () => {
        /// # Safety
        /// The loader installs the application's permanent v1 callback.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn itinavis_bind_host_v1(query: $crate::HostQuery) {
            // SAFETY: v1 host callback remains loaded while this DLL is in use.
            unsafe { $crate::install_bridge(query) }
        }

        /// # Safety
        /// The loader installs the application's permanent service resolver.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn itinavis_bind_services_v1(
            caller: u64,
            query: $crate::ServiceQuery,
        ) {
            // SAFETY: the host retains the registry and its resolved modules.
            unsafe { $crate::install_services(caller, query) }
        }
    };
}

pub(super) type Dispatch = fn(Plugin, u32, u64, Option<&[u8]>) -> io::Result<u64>;
pub(super) fn host() -> Option<Dispatch> {
    HOST.get().map(|_| forward as Dispatch)
}

fn forward(id: Plugin, op: u32, key: u64, data: Option<&[u8]>) -> io::Result<u64> {
    let (ptr, len) = data.map_or((std::ptr::null(), 0), |b| (b.as_ptr(), b.len()));
    let mut result = 0;
    let query = HOST.get().ok_or(io::ErrorKind::Unsupported)?;
    // SAFETY: all buffers and the single result slot live through this call.
    if unsafe { query(id.bit(), op, key, ptr, len, &mut result) } {
        Ok(result)
    } else {
        Err(io::ErrorKind::Unsupported.into())
    }
}

unsafe extern "C" fn query(
    bit: u64,
    op: u32,
    key: u64,
    data: *const u8,
    len: usize,
    out: *mut u64,
) -> bool {
    let Some(&id) = Plugin::ALL.iter().find(|p| p.bit() == bit) else {
        return false;
    };
    if out.is_null() || len > isize::MAX as usize || super::REGISTRY.get().is_none() {
        return false;
    }
    if op == 0 {
        return super::enabled(id);
    }
    let result = if data.is_null() {
        super::dispatch(id, op, key)
    } else {
        // SAFETY: provider lends this slice for the duration of the request.
        super::dispatch_bytes(id, op, unsafe { std::slice::from_raw_parts(data, len) })
    };
    let Ok(result) = result else { return false };
    // SAFETY: output points to one writable u64 in the calling module.
    unsafe { out.write(result) };
    true
}

pub(super) fn bind(module: &Module, id: Plugin) -> Result<(), &'static str> {
    // The old registration-only modules cannot implement the new operations.
    let operations: &[&[u8]] = match id {
        Plugin::Sql => &[b"itinavis_sql_query_v1\0"],
        Plugin::Network => &[b"itinavis_network_v1\0"],
        Plugin::Markdown | Plugin::Json | Plugin::Yaml | Plugin::Toml => {
            &[b"itinavis_document_v1\0"]
        }
        Plugin::Pdf => &[b"itinavis_pdf_render_v1\0"],
        Plugin::Image => &[b"itinavis_image_render_v1\0"],
        Plugin::Table => &[b"itinavis_table_v1\0"],
        Plugin::Web => &[b"itinavis_web_v1\0"],
        Plugin::Svg => &[b"itinavis_svg_render_v1\0"],
        Plugin::Compat => &[b"itinavis_compat_v1\0"],
        Plugin::Ini => &[crate::ini::SYMBOL],
        Plugin::Import => &[b"itinavis_import_xml_v1\0"],
        Plugin::Ssh => &[b"itinavis_fs_v1\0", b"itinavis_ssh_channels_v1\0"],
        Plugin::Sftp => &[b"itinavis_fs_v1\0", b"itinavis_sftp_bind_v1\0"],
        Plugin::Analysis => &[
            b"itinavis_analysis_layout_v1\0",
            b"itinavis_analysis_export_v1\0",
        ],
        Plugin::S3 | Plugin::Ftp | Plugin::WebDav => &[b"itinavis_fs_v1\0"],
        _ => &[],
    };
    for name in operations {
        // SAFETY: only test symbol presence, never call through the raw pointer.
        unsafe { module.symbol::<*const ()>(name) }.ok_or("incompatible")?;
    }
    // SAFETY: bind is the SDK's fixed, versioned initialization entry point.
    if let Some(bind) = unsafe { module.symbol::<Bind>(b"itinavis_bind_host_v1\0") } {
        // SAFETY: query is process-lifetime code. Binding only stores a pointer.
        unsafe { bind(query) };
    } else if matches!(
        id,
        Plugin::Ssh | Plugin::Sftp | Plugin::S3 | Plugin::Ftp | Plugin::WebDav | Plugin::Network
    ) {
        return Err("incompatible");
    }
    super::services::bind(module, id)
}
