//! Local SSH key file operations. Never replace a file, even if a destination
//! changes after the user has accepted the save dialog.
use super::{ConnectError as Error, HashAlg, Path, PathBuf, Zeroizing, io, keys};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use itinavis_ssh_api::wire::{KeyFile, KeyType};
use keys::ssh_key::{Algorithm, Certificate, EcdsaCurve, LineEnding, PrivateKey, PublicKey};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use std::io::{Read, Write};
use tempfile::NamedTempFile;

fn source(path: &Path) -> Result<Zeroizing<Vec<u8>>, Error> {
    const LIMIT: u64 = 1024 * 1024;
    let input = std::fs::File::open(path)?;
    if !input.metadata()?.is_file() {
        return Err(Error::KeyUnavailable);
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(LIMIT as usize + 1));
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::KeyUnavailable);
    }
    Ok(bytes)
}

fn stage(path: &Path, contents: &[u8]) -> io::Result<NamedTempFile> {
    if path.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let mut output = NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    output.write_all(contents)?;
    output.as_file().sync_all()?;
    Ok(output)
}

fn extract_certificate(bytes: &[u8]) -> Result<(String, String), Error> {
    if let Ok(text) = std::str::from_utf8(bytes)
        && let Ok(cert) = Certificate::from_openssh(text.trim())
    {
        let key = PublicKey::new(cert.public_key().clone(), "");
        let line = key.to_openssh().map_err(|_| Error::KeyUnavailable)?;
        return Ok((
            format!("{line}\n"),
            key.fingerprint(HashAlg::Sha256).to_string(),
        ));
    }
    let cert = if bytes.starts_with(b"-----BEGIN") {
        CertificateDer::from_pem_slice(bytes).map_err(|_| Error::KeyUnavailable)?
    } else {
        CertificateDer::from(bytes)
    };
    let spki = webpki::EndEntityCert::try_from(&cert)
        .map_err(|_| Error::KeyUnavailable)?
        .subject_public_key_info();
    let digest = ring::digest::digest(&ring::digest::SHA256, spki.as_ref());
    let mut output = String::from("-----BEGIN PUBLIC KEY-----\n");
    for line in STANDARD.encode(spki.as_ref()).as_bytes().chunks(64) {
        output.push_str(std::str::from_utf8(line).map_err(|_| Error::KeyUnavailable)?);
        output.push('\n');
    }
    output.push_str("-----END PUBLIC KEY-----\n");
    Ok((output, format!("SHA256:{}", STANDARD_NO_PAD.encode(digest))))
}

fn public_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".pub");
    name.into()
}

pub fn write_key_file(
    operation: KeyFile,
    destination: &Path,
    old: &str,
    new: &str,
) -> Result<String, Error> {
    if !destination.is_absolute() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }
    if let KeyFile::Certificate(path) = operation {
        let (output, fingerprint) = extract_certificate(&source(&path)?)?;
        stage(destination, output.as_bytes())?
            .persist_noclobber(destination)
            .map_err(|e| e.error)?;
        return Ok(fingerprint);
    }
    if new.is_empty() {
        return Err(Error::UnlockKey);
    }
    let mut rng = rand::rng();
    let private = match operation {
        KeyFile::Convert(path) => {
            let input = source(&path)?;
            let text = std::str::from_utf8(&input).map_err(|_| Error::KeyUnavailable)?;
            keys::decode_secret_key(text, (!old.is_empty()).then_some(old))
                .map_err(|_| Error::UnlockKey)?
        }
        KeyFile::Create(kind) => {
            let algorithm = match kind {
                KeyType::Ed25519 => Algorithm::Ed25519,
                KeyType::EcdsaP256 => Algorithm::Ecdsa {
                    curve: EcdsaCurve::NistP256,
                },
                KeyType::Rsa4096 => Algorithm::Rsa { hash: None },
            };
            PrivateKey::random(&mut rng, algorithm).map_err(|_| Error::KeyUnavailable)?
        }
        KeyFile::Certificate(_) => unreachable!("certificate export returned above"),
    };
    // Omit source comments, which can contain newlines or options.
    let public = PublicKey::new(private.public_key().key_data().clone(), "");
    let fingerprint = public.fingerprint(HashAlg::Sha256).to_string();
    let private_text = private
        .encrypt(&mut rng, new)
        .map_err(|_| Error::KeyUnavailable)?
        .to_openssh(LineEnding::LF)
        .map_err(|_| Error::KeyUnavailable)?;
    let public_text = public.to_openssh().map_err(|_| Error::KeyUnavailable)?;
    let sidecar = public_path(destination);
    let key = stage(destination, private_text.as_bytes())?;
    let companion = stage(&sidecar, format!("{public_text}\n").as_bytes())?;
    // If a concurrent writer takes either path, never delete an unrelated file.
    companion.persist_noclobber(&sidecar).map_err(|e| e.error)?;
    key.persist_noclobber(destination).map_err(|e| e.error)?;
    Ok(fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn encrypted_pair_round_trips_and_conversion_preserves_original() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("id");
        let copy = dir.path().join("converted");
        let fp = write_key_file(KeyFile::Create(KeyType::Ed25519), &file, "", "test").unwrap();
        let original = fs::read_to_string(&file).unwrap();
        assert!(PrivateKey::from_openssh(&original).unwrap().is_encrypted());
        let convert = || KeyFile::Convert(file.clone());
        assert!(write_key_file(convert(), &copy, "wrong", "new").is_err());
        assert!(!copy.exists() && !public_path(&copy).exists());
        assert_eq!(fp, write_key_file(convert(), &copy, "test", "new").unwrap());
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
        let converted = PrivateKey::read_openssh_file(&copy)
            .unwrap()
            .decrypt("new")
            .unwrap();
        assert_eq!(
            converted
                .public_key()
                .fingerprint(HashAlg::Sha256)
                .to_string(),
            fp
        );
        assert_eq!(
            PublicKey::read_openssh_file(public_path(&copy))
                .unwrap()
                .key_data(),
            converted.public_key().key_data()
        );
    }

    #[test]
    fn collisions_and_empty_passphrase_leave_files_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("id");
        assert!(write_key_file(KeyFile::Create(KeyType::Ed25519), &path, "", "").is_err());
        fs::write(public_path(&path), "existing").unwrap();
        assert!(write_key_file(KeyFile::Create(KeyType::Ed25519), &path, "", "test").is_err());
        assert!(!path.exists());
        assert_eq!(fs::read_to_string(public_path(&path)).unwrap(), "existing");
    }

    #[test]
    fn ssh_certificate_exports_the_subject_not_the_issuer() {
        let mut rng = rand::rng();
        let signing_key = PrivateKey::random(&mut rng, Algorithm::Ed25519).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("id_ecdsa");
        let fp = write_key_file(KeyFile::Create(KeyType::EcdsaP256), &file, "", "test").unwrap();
        let key = PublicKey::read_openssh_file(public_path(&file)).unwrap();
        let mut builder =
            keys::ssh_key::certificate::Builder::new_with_random_nonce(&mut rng, &key, 1, 2)
                .unwrap();
        builder.valid_principal("test").unwrap();
        let certificate = builder.sign(&signing_key).unwrap().to_openssh().unwrap();
        let (export, actual) = extract_certificate(certificate.as_bytes()).unwrap();
        assert_eq!(fp, actual);
        assert_eq!(key.to_openssh().unwrap(), export.trim());
    }

    #[test]
    fn x509_pem_and_der_export_only_public_info() {
        let der = include_bytes!("../../../internal_plugins/network-tls/tests/fixtures/server.der");
        let pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            STANDARD.encode(der)
        );
        let pair = extract_certificate(der).unwrap();
        assert_eq!(pair, extract_certificate(pem.as_bytes()).unwrap());
        assert!(pair.0.starts_with("-----BEGIN PUBLIC KEY-----\n"));
        assert!(pair.1.starts_with("SHA256:"));
        assert!(extract_certificate(b"invalid").is_err());
    }
}
