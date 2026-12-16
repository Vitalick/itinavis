use itinavis_tls_sdk::Config;
use std::io::ErrorKind;

#[test]
fn host_registration_enables_system_trust_and_is_idempotent() {
    assert!(matches!(Config::new(), Err(e) if e.kind() == ErrorKind::NotFound));
    itinavis_network_tls::install();
    let mut roots = rustls::RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if roots.is_empty() {
        assert!(matches!(Config::new(), Err(e) if e.kind() == ErrorKind::NotFound));
        return;
    }
    let config = Config::new().unwrap();
    itinavis_network_tls::install();
    config.session("itinavis.test").unwrap();
    Config::new().unwrap().session("127.0.0.1").unwrap();
}
