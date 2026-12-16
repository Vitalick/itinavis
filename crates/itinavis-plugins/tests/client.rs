use itinavis_plugins::{Plugin, client};
use std::io::ErrorKind;

#[test]
fn unbound_clients_never_start_a_private_registry() {
    // A separate test process keeps this check independent of test order.
    let id = Plugin::Files;
    assert_eq!(
        client::require(id).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    type Entry = unsafe extern "C" fn() -> *const std::ffi::c_void;
    // SAFETY: this is the v1 signature. No unbound lookup may load a library.
    assert!(
        unsafe {
            itinavis_plugins::service_symbol::<Entry>(Plugin::Network, b"itinavis_network_v1\0")
        }
        .is_none()
    );
    itinavis_plugins::registry();
    assert_eq!(client::require(id).is_ok(), itinavis_plugins::enabled(id));
}
