use super::{Action, Secret, SystemVault, denied};
use std::io;
use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
use windows_sys::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};

/// Only credentials previously addressed by this workspace and profile are eligible.
/// No discovery of other credentials, and no use of enterprise roaming.
pub(super) struct CredentialManager;

fn credential_error() -> io::Error {
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
        io::ErrorKind::NotFound.into()
    } else {
        error
    }
}

impl SystemVault for CredentialManager {
    const LABEL: Option<&'static str> = Some("vault.windows");

    fn access(action: Action, tag: &str, mut payload: Secret) -> io::Result<Option<Secret>> {
        let mut name: Vec<_> = format!("Itinavis/{tag}\0").encode_utf16().collect();
        let ok = match action {
            Action::Load => {
                let mut raw = std::ptr::null_mut();
                // SAFETY: name is NUL terminated. The out pointer is live through the call.
                if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
                    return Err(credential_error());
                }
                // SAFETY: a successful read yields a single credentials allocation. Copy only
                // its bounded byte slice and release it before returning.
                unsafe {
                    let Some(record) = raw.as_ref() else {
                        return Err(denied());
                    };
                    let data = if record.CredentialBlob.is_null()
                        || record.CredentialBlobSize > CRED_MAX_CREDENTIAL_BLOB_SIZE
                    {
                        Err(denied())
                    } else {
                        Ok(Some(Secret::new(
                            std::slice::from_raw_parts(
                                record.CredentialBlob,
                                record.CredentialBlobSize as usize,
                            )
                            .to_vec(),
                        )))
                    };
                    CredFree(raw.cast());
                    return data;
                }
            }
            Action::Store => {
                if payload.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
                    return Err(denied());
                }
                let record = CREDENTIALW {
                    Type: CRED_TYPE_GENERIC,
                    TargetName: name.as_mut_ptr(),
                    CredentialBlobSize: payload.len() as u32,
                    CredentialBlob: payload.as_mut_ptr(),
                    Persist: CRED_PERSIST_LOCAL_MACHINE,
                    ..Default::default()
                };
                // SAFETY: pointers in the record borrow live vectors for this synchronous call.
                unsafe { CredWriteW(&record, 0) }
            }
            Action::Remove => {
                // SAFETY: name is a live NUL-terminated UTF-16 buffer for this application.
                unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) }
            }
            Action::Change => return Err(denied()),
        };
        if ok == 0 {
            Err(credential_error())
        } else {
            Ok(None)
        }
    }
}
