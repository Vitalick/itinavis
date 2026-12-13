use crate::{invalid, malformed};
use aws_credential_types::Credentials as AwsCredentials;
use aws_sigv4::http_request::{
    PayloadChecksumKind, PercentEncodingMode, SignableBody, SignableRequest, SigningSettings,
    UriPathNormalizationMode, sign,
};
use http::Request;
use std::io;
use std::time::SystemTime;
use zeroize::Zeroizing;

/// An explicitly chosen credential source. Never discover an instance role,
/// run programs from a profile or contact external login services implicitly.
#[derive(Clone)]
pub struct Credentials(Option<AwsCredentials>);

impl std::fmt::Debug for Credentials {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Credentials([redacted])")
    }
}

impl Credentials {
    pub fn anonymous() -> Self {
        Self(None)
    }

    pub fn new(access: &str, secret: &str, token: Option<&str>) -> io::Result<Self> {
        if [Some(access), Some(secret), token]
            .into_iter()
            .flatten()
            .any(|field| field.is_empty() || field.bytes().any(|b| !b.is_ascii_graphic()))
            || access.contains(['/', ','])
        {
            return Err(invalid("Invalid S3 credentials"));
        }
        Ok(Self(Some(AwsCredentials::new(
            access,
            secret,
            token.map(str::to_owned),
            None,
            "itinavis",
        ))))
    }

    pub fn from_env() -> io::Result<Self> {
        let access = Zeroizing::new(
            std::env::var("AWS_ACCESS_KEY_ID")
                .map_err(|_| invalid("AWS_ACCESS_KEY_ID unavailable"))?,
        );
        let secret = Zeroizing::new(
            std::env::var("AWS_SECRET_ACCESS_KEY")
                .map_err(|_| invalid("AWS_SECRET_ACCESS_KEY unavailable"))?,
        );
        let token = match std::env::var("AWS_SESSION_TOKEN") {
            Ok(token) => Some(Zeroizing::new(token)),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err(invalid("Invalid AWS_SESSION_TOKEN")),
        };
        Self::new(&access, &secret, token.as_ref().map(|t| t.as_str()))
    }

    /// Reads only the requested section of the shared credentials file.
    /// Profiles that require an external credential process are unsupported here.
    pub fn profile(name: &str) -> io::Result<Self> {
        Self::parse_profile(name, &Self::shared_file()?)
    }

    /// Enumerate section names only on explicit request. No role assumption,
    /// external credential process, login or network requests are performed.
    pub fn profile_names() -> io::Result<Vec<String>> {
        Ok(Self::names(&Self::shared_file()?))
    }

    fn names(text: &str) -> Vec<String> {
        let mut names: Vec<_> = text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(|s| s.trim().strip_prefix('[')?.strip_suffix(']').map(str::trim))
            .filter(|s| !s.is_empty() && !s.contains(char::is_control) && !s.contains(['[', ']']))
            .map(str::to_owned)
            .collect();
        names.sort();
        names.dedup();
        names
    }

    fn shared_file() -> io::Result<Zeroizing<String>> {
        use std::io::Read;
        let path = std::env::var_os("AWS_SHARED_CREDENTIALS_FILE")
            .map(std::path::PathBuf::from)
            .or_else(|| dirs::home_dir().map(|h| h.join(".aws").join("credentials")))
            .ok_or_else(|| invalid("Shared AWS credentials path unavailable"))?;
        const LIMIT: u64 = 4 * 1024 * 1024;
        let mut file = Zeroizing::new(String::new());
        std::fs::File::open(path)
            .and_then(|f| f.take(LIMIT + 1).read_to_string(&mut file))
            .map_err(|e| io::Error::new(e.kind(), "Cannot read shared AWS credentials"))?;
        if file.len() as u64 > LIMIT {
            return Err(invalid("Shared AWS credentials file too large"));
        }
        Ok(file)
    }

    fn parse_profile(name: &str, text: &str) -> io::Result<Self> {
        if name.trim().is_empty() || name.contains(['\n', '\r', '[', ']']) {
            return Err(invalid("Invalid AWS profile name"));
        }
        let (mut active, mut found) = (false, false);
        let (mut access, mut secret, mut token) = (None, None, None);
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.starts_with('[') {
                active = line
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .map(str::trim)
                    == Some(name);
                if active && found {
                    return Err(invalid("Duplicate AWS profile"));
                }
                found |= active;
            } else if active && let Some((key, value)) = line.split_once('=') {
                let field = match key.trim().to_ascii_lowercase().as_str() {
                    "aws_access_key_id" => &mut access,
                    "aws_secret_access_key" => &mut secret,
                    "aws_session_token" => &mut token,
                    _ => continue,
                };
                if field.replace(value.trim()).is_some() {
                    return Err(invalid("Duplicate AWS credential field"));
                }
            }
        }
        Self::new(
            access.ok_or_else(|| invalid("No access key in the selected AWS profile"))?,
            secret.ok_or_else(|| invalid("No secret key in the selected AWS profile"))?,
            token,
        )
    }

    pub(crate) fn is_anonymous(&self) -> bool {
        self.0.is_none()
    }

    pub(crate) fn sign<B>(
        &self,
        request: &mut Request<B>,
        payload: &[u8],
        region: &str,
        at: SystemTime,
    ) -> io::Result<()> {
        let Some(creds) = &self.0 else { return Ok(()) };
        let mut settings = SigningSettings::default();
        settings.percent_encoding_mode = PercentEncodingMode::Single;
        settings.uri_path_normalization_mode = UriPathNormalizationMode::Disabled;
        settings.payload_checksum_kind = PayloadChecksumKind::XAmzSha256;
        let identity = creds.clone().into();
        let params = aws_sigv4::sign::v4::SigningParams::builder()
            .identity(&identity)
            .region(region)
            .name("s3")
            .time(at)
            .settings(settings)
            .build()
            .map_err(|_| invalid("Invalid S3 signing parameters"))?
            .into();
        let headers = request
            .headers()
            .iter()
            .map(|(key, value)| value.to_str().map(|v| (key.as_str(), v)))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| invalid("Invalid S3 request header"))?;
        let uri = request.uri().to_string();
        let signable = SignableRequest::new(
            request.method().as_str(),
            uri.as_str(),
            headers.into_iter(),
            SignableBody::Bytes(payload),
        )
        .map_err(|_| invalid("Invalid S3 signature input"))?;
        // Never allow the signing library's trace output to include credentials.
        let instructions =
            tracing::subscriber::with_default(tracing::subscriber::NoSubscriber::default(), || {
                sign(signable, &params)
            })
            .map_err(|_| malformed("S3 request signing failed"))?
            .into_parts()
            .0;
        instructions.apply_to_request_http1x(request);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_selected_profile_is_used() {
        let fields = "[alpha]\naws_access_key_id = a\naws_secret_access_key = b\n[beta]\naws_access_key_id=c\naws_secret_access_key=d\naws_session_token=x==\n";
        let c = Credentials::parse_profile("beta", fields).unwrap();
        assert_eq!(Credentials::names(fields), ["alpha", "beta"]);
        assert_eq!(format!("{c:?}"), "Credentials([redacted])");
        let cred = c.0.unwrap();
        assert_eq!(cred.access_key_id(), "c");
        assert_eq!(cred.secret_access_key(), "d");
        assert_eq!(cred.session_token(), Some("x=="));
        assert!(Credentials::parse_profile("gamma", fields).is_err());
        assert!(Credentials::parse_profile("alpha", &format!("{fields}[alpha]")).is_err());
        assert!(Credentials::new("x", "y", Some("invalid\nheader")).is_err());
    }
}
