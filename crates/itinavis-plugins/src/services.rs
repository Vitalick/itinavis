//! Service providers return a versioned C function table. Only the host
//! resolves libraries, and its registry retains them for the whole process.
use super::{Plugin, REGISTRY, Registry, native::Module};
use std::{
    collections::BTreeMap,
    ffi::{CStr, c_void},
    mem::{size_of, transmute_copy},
    ptr,
    sync::{OnceLock, RwLock},
};

type EntryPoint = extern "C" fn() -> *const c_void;
type Builtins = BTreeMap<&'static CStr, EntryPoint>;
static BUILTINS: RwLock<Builtins> = RwLock::new(BTreeMap::new());

/// Register an application-owned service. Repeated installation by host
/// facades leaves existing clients and their function pointers untouched.
///
/// # Safety
/// The entry point and the table it returns must live for the process
/// lifetime and implement the exact ABI identified by the versioned name.
pub unsafe fn register_builtin(name: &'static CStr, entry: EntryPoint) {
    super::client::install_local();
    BUILTINS
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .entry(name)
        .or_insert(entry);
}

/// The loader supplies the caller's slot once. Zero as a target denotes
/// a host service, all other targets are single plugin bits.
pub type ServiceQuery = unsafe extern "C" fn(u64, u64, *const u8, usize) -> *const c_void;
type Bind = unsafe extern "C" fn(u64, ServiceQuery);
static HOST: OnceLock<(u64, ServiceQuery)> = OnceLock::new();

/// # Safety
/// The host callback must remain valid while the plugin is loaded.
#[doc(hidden)]
pub unsafe fn install_services(caller: u64, query: ServiceQuery) {
    let _ = HOST.set((caller, query));
}

pub(super) fn bind(module: &Module, id: Plugin) -> Result<(), &'static str> {
    // SAFETY: this optional initialization hook has a fixed v1 signature.
    if let Some(bind) = unsafe { module.symbol::<Bind>(b"itinavis_bind_services_v1\0") } {
        // SAFETY: binding only stores the process-lifetime callback and bit.
        unsafe { bind(id.bit(), lookup) };
    } else if matches!(id, Plugin::Network | Plugin::S3 | Plugin::WebDav)
        || (id == Plugin::Ftp && module.query(super::sdk::REVISION, 0) >= 3)
    {
        return Err("incompatible");
    }
    Ok(())
}

fn builtin(name: &CStr) -> Option<*const c_void> {
    BUILTINS.read().ok()?.get(name).map(|p| *p as *const c_void)
}

fn dependency(registry: &Registry, caller: u64, target: u64) -> Option<Plugin> {
    if caller == target || registry.active & caller == 0 || registry.active & target == 0 {
        return None;
    }
    let from = Plugin::ALL.iter().find(|p| p.bit() == caller)?;
    let to = Plugin::ALL.iter().find(|p| p.bit() == target)?;
    let entry = registry.entries.iter().find(|e| e.id == from.id())?;
    entry
        .requires
        .iter()
        .chain(&entry.optional)
        .any(|s| s == to.id())
        .then_some(*to)
}

pub(super) fn resolve(registry: &Registry, id: Plugin, name: &CStr) -> Option<*const c_void> {
    let (_, module) = registry.modules.iter().find(|(p, _)| *p == id)?;
    // SAFETY: address lookup only. The client checks the SDK signature.
    unsafe { module.symbol(name.to_bytes_with_nul()) }
}

unsafe extern "C" fn lookup(
    caller: u64,
    target: u64,
    bytes: *const u8,
    len: usize,
) -> *const c_void {
    let Some(registry) = REGISTRY.get() else {
        // Never re-enter discovery during a registration callback.
        return ptr::null();
    };
    if !caller.is_power_of_two()
        || caller & registry.active == 0
        || bytes.is_null()
        || !(1..=256).contains(&len)
    {
        return ptr::null();
    }
    // SAFETY: caller lends exactly len bytes for this synchronous lookup.
    let Ok(name) = CStr::from_bytes_with_nul(unsafe { std::slice::from_raw_parts(bytes, len) })
    else {
        return ptr::null();
    };
    if !name.to_bytes().starts_with(b"itinavis_") {
        return ptr::null();
    }
    if target == 0 {
        builtin(name)
    } else {
        dependency(registry, caller, target).and_then(|id| resolve(registry, id, name))
    }
    .unwrap_or(ptr::null())
}

unsafe fn symbol<T: Copy>(target: Option<Plugin>, name: &[u8]) -> Option<T> {
    if size_of::<T>() != size_of::<*const c_void>()
        || name.len() > 256
        || !name.starts_with(b"itinavis_")
    {
        return None;
    }
    let key = CStr::from_bytes_with_nul(name).ok()?;
    let address = if let Some(&(caller, query)) = HOST.get() {
        // SAFETY: only the loader sets the callback, and name lives until it returns.
        unsafe {
            query(
                caller,
                target.map_or(0, Plugin::bit),
                name.as_ptr(),
                name.len(),
            )
        }
    } else if super::bridge::host().is_some() {
        // An older host has no service API. Never load a second copy of a dependency.
        return None;
    } else if let Some(id) = target {
        super::client::local_symbol(id, key)?
    } else {
        builtin(key)?
    };
    // SAFETY: the public API requires the matching function pointer type,
    // with its size checked above. A null result is never a function pointer.
    (!address.is_null()).then(|| unsafe { transmute_copy(&address) })
}

/// Find an entry point in a required or optional active dependency.
///
/// # Safety
/// T must be the exact C function pointer type for the named SDK operation.
pub unsafe fn service_symbol<T: Copy>(target: Plugin, name: &[u8]) -> Option<T> {
    // SAFETY: forwarded caller contract.
    unsafe { symbol(Some(target), name) }
}

/// Find a versioned service in the host, without linking its implementation.
///
/// # Safety
/// T must be the exact C function pointer type registered for this name.
pub unsafe fn builtin_service<T: Copy>(name: &[u8]) -> Option<T> {
    // SAFETY: forwarded caller contract.
    unsafe { symbol(None, name) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Plugin::*;

    #[test]
    fn service_lookups_are_limited_to_direct_active_dependencies() {
        let mut registry = Registry::load(Default::default(), &Default::default());
        registry.active |=
            Network.bit() | WebDav.bit() | Http.bit() | S3.bit() | Ftp.bit() | Analysis.bit();
        let can_use = |caller: Plugin, provider: Plugin| {
            dependency(&registry, caller.bit(), provider.bit()).is_some()
        };
        assert!(can_use(WebDav, Network));
        assert!(can_use(S3, Network));
        assert!(can_use(Http, WebDav));
        assert!(can_use(Viewer, Analysis)); // optional
        assert!(!can_use(Http, Network)); // transitive
        assert!(!can_use(Ftp, Network));
        assert!(!can_use(Network, Network));
        assert_eq!(
            dependency(&registry, S3.bit() | Ftp.bit(), Network.bit()),
            None
        );
        registry.active &= !Network.bit();
        assert_eq!(dependency(&registry, S3.bit(), Network.bit()), None);
        registry.active &= !Http.bit();
        assert_eq!(dependency(&registry, Http.bit(), WebDav.bit()), None);
    }

    #[test]
    fn builtin_tables_are_versioned_and_stable() {
        extern "C" fn first() -> *const c_void {
            ptr::from_ref(&1u8).cast()
        }
        extern "C" fn replacement() -> *const c_void {
            ptr::null()
        }
        // SAFETY: both entries match the test ABI and live until exit.
        unsafe {
            register_builtin(c"itinavis_test_v1", first);
            register_builtin(c"itinavis_test_v1", replacement);
            let entry = builtin_service::<EntryPoint>(b"itinavis_test_v1\0").unwrap();
            assert_eq!(entry(), first());
            for name in [
                b"itinavis_test_v2\0".as_slice(),
                b"itinavis_test_v1",
                b"itinavis_test_v1\0extra\0",
            ] {
                assert!(builtin_service::<EntryPoint>(name).is_none());
            }
        }
    }
}
