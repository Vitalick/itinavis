use super::{Action, Secret, SystemVault, denied};
use oo7::dbus::Service;
use std::io;

pub(super) struct SecretService;

impl SystemVault for SecretService {
    const LABEL: Option<&'static str> = Some("vault.linux");

    fn access(action: Action, tag: &str, payload: Secret) -> io::Result<Option<Secret>> {
        if action == Action::Change {
            return Err(denied());
        }
        async_io::block_on(async {
            // Login probes also run automatically. Never create or unlock a
            // collection as a side effect, or fall back to a file or session.
            let service = Service::encrypted().await.map_err(|_| denied())?;
            let collection = service
                .with_alias(Service::DEFAULT_COLLECTION)
                .await
                .map_err(|_| denied())?
                .ok_or_else(denied)?;
            if collection.is_locked().await.map_err(|_| denied())? {
                return Err(denied());
            }
            let attributes = [("application", "Itinavis"), ("account", tag)];
            if action == Action::Store {
                collection
                    .create_item("Itinavis", &attributes, payload, true, None)
                    .await
                    .map_err(|_| denied())?;
                return Ok(None);
            }
            let matches = collection
                .search_items(&attributes)
                .await
                .map_err(|_| denied())?;
            let item = match matches.as_slice() {
                [] => return Err(io::ErrorKind::NotFound.into()),
                [item] => item,
                _ => return Err(denied()),
            };
            if action == Action::Remove {
                item.delete(None).await.map_err(|_| denied())?;
                return Ok(None);
            }
            let secret = item.secret().await.map_err(|_| denied())?;
            Ok(Some(Secret::new(secret.as_bytes().to_vec())))
        })
    }
}
