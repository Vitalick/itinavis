use itinavis_files::{LocalFiles, Location};
use itinavis_storage::S3Profile;
use percent_encoding::percent_decode_str;
use std::{env, io, path::PathBuf, sync::Arc};
use url::Url;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "invalid address, credentials or unsupported protocol",
    )
}

/// Keep credentials out of arguments and saved jobs. Decode only once, without
/// feeding a storage key through URL path normalization.
pub fn validate(address: &str) -> io::Result<()> {
    if address.is_empty() || address.chars().any(char::is_control) {
        return Err(invalid());
    }
    if let Some((scheme, rest)) = address.split_once("://") {
        let authority = rest.split('/').next().unwrap_or_default();
        if authority.is_empty() || rest.contains(['?', '#', '\\']) {
            return Err(invalid());
        }
        match scheme {
            "webdav+http" | "webdav+https" | "https" | "http" | "ftp" | "ftps" | "ftpsi"
                if !authority.contains('@') => {}
            "s3" if authority
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)) => {}
            "rclone"
                if authority
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b" ._+-@".contains(&c)) => {}
            "sftp" => {
                let url = Url::parse(address).map_err(|_| invalid())?;
                if url.password().is_some()
                    || url.username().is_empty()
                    || authority.contains('%')
                    || authority.split('@').next() != Some(url.username())
                    || authority.split('@').count() != 2
                    || url.host().is_none()
                {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
    Ok(())
}

pub fn absolute(address: &str) -> io::Result<String> {
    validate(address)?;
    if address.contains("://") {
        return Ok(address.to_owned());
    }
    std::path::absolute(address)?
        .into_os_string()
        .into_string()
        .map_err(|_| invalid())
}

pub fn open(address: &str, item: bool) -> io::Result<Location> {
    validate(address)?;
    if matches!(
        address.split_once("://"),
        Some(("ftp" | "ftps" | "ftpsi" | "webdav+http" | "webdav+https", _))
    ) {
        let url = address.strip_prefix("webdav+").unwrap_or(address);
        let (folder, name) = if item {
            let (folder, raw) = url
                .trim_end_matches('/')
                .rsplit_once('/')
                .ok_or_else(invalid)?;
            if !folder.contains("://") {
                return Err(invalid());
            }
            let name = percent_decode_str(raw)
                .decode_utf8()
                .map_err(|_| invalid())?;
            (folder, Some(name))
        } else {
            (url, None)
        };
        let mut root = if address.starts_with("webdav+") {
            let (user, password) = web_credentials(url)?;
            itinavis_webdav::connect(folder, &user, &password, false)?
        } else {
            let (scheme, rest) = url.split_once("://").ok_or_else(invalid)?;
            let authority = rest.split('/').next().ok_or_else(invalid)?;
            let origin = format!("{scheme}://{authority}");
            if env::var("ITINAVIS_FTP_ORIGIN").as_deref() == Ok(&origin) {
                itinavis_ftp::connect_with_account(
                    folder,
                    &env::var("ITINAVIS_FTP_USER").unwrap_or_default(),
                    &env::var("ITINAVIS_FTP_PASSWORD").unwrap_or_default(),
                    &env::var("ITINAVIS_FTP_ACCOUNT").unwrap_or_default(),
                    true,
                )?
            } else {
                itinavis_ftp::connect(folder, "", "", true)?
            }
        };
        if let Some(name) = name {
            root.path = root.source.child(&root.path, name.as_ref().as_ref())?;
        }
        return Ok(root);
    }
    if address.starts_with("https://") || address.starts_with("http://") {
        let (user, password) = web_credentials(address)?;
        return itinavis_webdav::resource(address, &user, &password);
    }
    if let Some(rest) = address
        .strip_prefix("s3://")
        .or_else(|| address.strip_prefix("rclone://"))
    {
        let (bucket, key) = rest.split_once('/').unwrap_or((rest, ""));
        let key = percent_decode_str(key)
            .decode_utf8()
            .map_err(|_| invalid())?;
        let (prefix, name) = if item {
            let (folder, name) = key
                .rsplit_once('/')
                .map_or(("", key.as_ref()), |(f, n)| (&key[..=f.len()], n));
            if name.is_empty() {
                return Err(invalid());
            }
            (folder, Some(name))
        } else {
            (key.as_ref(), None)
        };
        let mut root = if address.starts_with("rclone://") {
            itinavis_rclone::connect(bucket, prefix, true)?
        } else {
            S3Profile {
                endpoint: env::var("ITINAVIS_S3_ENDPOINT").unwrap_or_default(),
                profile: env::var("AWS_PROFILE").unwrap_or_default(),
                anonymous: env::var("ITINAVIS_S3_ANONYMOUS").as_deref() == Ok("1"),
                path_style: env::var("ITINAVIS_S3_PATH_STYLE").as_deref() == Ok("1"),
                region: env::var("AWS_REGION")
                    .or_else(|_| env::var("AWS_DEFAULT_REGION"))
                    .unwrap_or_default(),
                bucket: bucket.to_owned(),
                prefix: prefix.to_owned(),
                ..Default::default()
            }
            .connect()?
        };
        if let Some(name) = name {
            root.path = root.source.child(&root.path, name.as_ref())?;
        }
        Ok(root)
    } else if let Some(sftp) = address.strip_prefix("sftp://") {
        let uri = Url::parse(address).map_err(|_| invalid())?;
        let host = uri.host_str().ok_or_else(invalid)?.trim_matches(['[', ']']);
        let path = sftp
            .split_once('/')
            .map(|(_, path)| path)
            .unwrap_or_default();
        let path = percent_decode_str(path)
            .decode_utf8()
            .map_err(|_| invalid())?;
        if path.contains('\\')
            || path.chars().any(char::is_control)
            || path.split('/').any(|p| matches!(p, "." | ".."))
            || path.starts_with('/')
            || !itinavis_ssh::valid_host(host)
        {
            return Err(invalid());
        }
        let connection = connect_ssh(address)?;
        let mut location = connection
            .files()
            .map_err(|_| io::Error::other("SFTP unavailable"))?;
        if sftp.contains('/') {
            location.path = PathBuf::from("/");
            for name in path
                .trim_end_matches('/')
                .split('/')
                .filter(|name| !name.is_empty())
            {
                location.path = location.source.child(&location.path, name.as_ref())?;
            }
        } else if item {
            return Err(invalid());
        }
        Ok(location)
    } else {
        Ok(Location {
            source: Arc::new(LocalFiles),
            path: std::path::absolute(address)?,
        })
    }
}

fn web_credentials(url: &str) -> io::Result<(String, String)> {
    let origin = Url::parse(url)
        .map_err(|_| invalid())?
        .origin()
        .ascii_serialization();
    if env::var("ITINAVIS_DAV_ORIGIN").as_deref() == Ok(&origin) {
        Ok((
            env::var("ITINAVIS_DAV_USER").unwrap_or_default(),
            env::var("ITINAVIS_DAV_PASSWORD").unwrap_or_default(),
        ))
    } else {
        Ok((String::new(), String::new()))
    }
}

pub fn connect_ssh(address: &str) -> io::Result<itinavis_ssh::Connection> {
    validate(address)?;
    if !address.starts_with("sftp://") {
        return Err(invalid());
    }
    let uri = Url::parse(address).map_err(|_| invalid())?;
    let host = uri.host_str().ok_or_else(invalid)?.trim_matches(['[', ']']);
    let port = uri.port().unwrap_or(22);
    // A saved job must never be able to reroute another server's password.
    let expected = format!(
        "{}@{}:{port}",
        uri.username(),
        uri.host_str().ok_or_else(invalid)?
    );
    if env::var("ITINAVIS_SSH_TARGET").as_deref() != Ok(expected.as_str()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "set ITINAVIS_SSH_TARGET to user@host:port for this connection",
        ));
    }
    let options = itinavis_ssh::Options {
        host: host.to_owned(),
        user: uri.username().to_owned(),
        port,
        private_key: env::var_os("ITINAVIS_SSH_KEY").map(PathBuf::from),
        agent: match env::var("ITINAVIS_SSH_AGENT").as_deref() {
            Ok("1" | "openssh") => Some(itinavis_ssh::Agent::OpenSsh),
            Ok("pageant") => Some(itinavis_ssh::Agent::Pageant),
            Ok("" | "0") | Err(env::VarError::NotPresent) => None,
            _ => return Err(invalid()),
        },
        password: env::var("ITINAVIS_SSH_PASSWORD").unwrap_or_default(),
        trusted_fingerprint: None,
        challenges: None,
    };
    itinavis_ssh::Connection::open(options).map_err(|_| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "SSH connection failed, check host key and credentials",
        )
    })
}
