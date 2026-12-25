//! Only version numbers and known filenames participate in URL construction.
//! Check both sources in parallel. Never cross versions after the user clicks.
use super::*;
use reqwest::blocking::{Client, Response};
use std::time::Instant;

mod github;
#[cfg(test)]
mod tests;
mod website;

const CHECK_ERROR: &str = "update.check_error";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum CheckPhase {
    Releases,
    IndexSignature,
    Metadata,
    MetadataSignature,
    PackageSignature,
    Availability,
    Current,
    Available,
    Manual,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Source {
    Website,
    GitHub,
}

impl Source {
    pub(super) fn url(self, version: &Version, name: &str) -> String {
        match self {
            Self::Website => format!("{}/v{version}/{name}", website::BASE),
            Self::GitHub => format!("{}/download/v{version}/{name}", release_url(None)),
        }
    }
}

pub(super) enum Offer {
    Automatic(Update),
    Manual(Version, ReleaseNotes),
}

pub(crate) fn repository_url() -> String {
    format!("https://github.com/{REPOSITORY}")
}

pub(super) fn release_url(version: Option<&Version>) -> String {
    let releases = format!("{}/releases", repository_url());
    match version {
        Some(version) => format!("{releases}/tag/v{version}"),
        None => releases,
    }
}

struct Package {
    size: u64,
    sha256: String,
}

impl Package {
    fn new(size: u64, hash: &str) -> Option<Self> {
        ((1..=MAX_PACKAGE).contains(&size)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| Self {
            size,
            sha256: hash.to_ascii_lowercase(),
        })
    }
}

struct Candidate {
    version: Version,
    notes: ReleaseNotes,
    package: Option<Package>,
}

pub(super) struct Http {
    client: Client,
    deadline: Instant,
    #[cfg(test)]
    local_server: Option<String>,
}

impl Http {
    pub(super) fn new(timeout: Duration) -> reqwest::Result<Self> {
        Ok(Self {
            client: client()?,
            deadline: Instant::now() + timeout,
            #[cfg(test)]
            local_server: None,
        })
    }

    fn request(&self, method: reqwest::Method, url: &str) -> Result<Response, &'static str> {
        #[cfg(test)]
        let url = self.local_server.as_ref().map_or_else(
            || url.to_owned(),
            |base| format!("{base}/{}", url.trim_start_matches("https://")),
        );
        let timeout = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or(CHECK_ERROR)?;
        let response = self
            .client
            .request(method, url)
            .timeout(timeout)
            .send()
            .map_err(|_| CHECK_ERROR)?;
        if !response.status().is_success() {
            return Err(CHECK_ERROR);
        }
        Ok(response)
    }

    pub(super) fn get(&self, url: &str) -> Result<Response, &'static str> {
        self.request(reqwest::Method::GET, url)
    }

    fn bytes(&self, url: &str, limit: u64) -> Result<Vec<u8>, &'static str> {
        let mut bytes = Vec::new();
        self.get(url)?
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| CHECK_ERROR)?;
        if bytes.is_empty() || bytes.len() as u64 > limit {
            return Err(CHECK_ERROR);
        }
        Ok(bytes)
    }

    // Only read the headers. Static servers and GitHub both support HEAD.
    fn available(&self, url: &str, size: u64) -> bool {
        self.request(reqwest::Method::HEAD, url).is_ok_and(|r| {
            r.headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .is_none_or(|length| length == size.to_string().as_str())
        })
    }
}

type Check = Result<Option<Offer>, &'static str>;

fn probe(
    source: Source,
    candidate: Candidate,
    target: Option<&Installation>,
    http: &Http,
    key: &[u8],
    report: impl Fn(CheckPhase),
) -> Check {
    let Candidate {
        version,
        package,
        notes,
    } = candidate;
    // An unverified package may only be viewed on the public releases page.
    let unavailable = |notes| {
        if source == Source::GitHub {
            Ok(Some(Offer::Manual(version.clone(), notes)))
        } else {
            Err(CHECK_ERROR)
        }
    };
    let Some((package, target)) = package.zip(target) else {
        return unavailable(notes);
    };
    let name = asset_name(&version, target);
    let url = source.url(&version, &name);
    report(CheckPhase::PackageSignature);
    let Ok(signature) = http.bytes(&format!("{url}.sig"), 64) else {
        return unavailable(notes);
    };
    if verify_hash(&package.sha256, &name, &signature, key).is_err() {
        return unavailable(notes);
    }
    report(CheckPhase::Availability);
    if !http.available(&url, package.size) {
        return unavailable(notes);
    }
    Ok(Some(Offer::Automatic(Update {
        version,
        target: target.clone(),
        size: package.size,
        signature,
        source,
        notes,
        mirror: false,
    })))
}

fn choose(website: Check, github: Check) -> Check {
    use Offer::Automatic;
    match (website, github) {
        (Ok(Some(Automatic(mut site))), Ok(Some(Automatic(gh)))) => {
            if gh.version > site.version {
                return Ok(Some(Automatic(gh)));
            }
            site.mirror = site.version == gh.version
                && site.size == gh.size
                && site.signature == gh.signature;
            Ok(Some(Automatic(site)))
        }
        (Ok(Some(Automatic(site))), _) => Ok(Some(Automatic(site))),
        (_, Ok(Some(offer))) => Ok(Some(offer)),
        (Ok(None), _) | (_, Ok(None)) => Ok(None),
        _ => Err(CHECK_ERROR),
    }
}

pub(super) fn check(automatic: bool, report: impl Fn(Source, CheckPhase) + Sync) -> Check {
    let target = itinavis_config::installation_exe()
        .ok()
        .and_then(|exe| Native::detect(&exe));
    if let Some(target) = target.as_ref() {
        Native::validate_profile(target, itinavis_config::workspace())?;
    } else if automatic {
        return Err("update.unsupported");
    }
    let http = Http::new(Duration::from_secs(20)).map_err(|_| CHECK_ERROR)?;
    check_sources(&http, target.as_ref(), KEY, report)
}

fn check_sources(
    http: &Http,
    target: Option<&Installation>,
    key: &[u8],
    report: impl Fn(Source, CheckPhase) + Sync,
) -> Check {
    let installed = Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo version");
    let check_source = |source| {
        let progress = |phase| report(source, phase);
        progress(CheckPhase::Releases);
        let candidate = match source {
            Source::Website => website::query(http, target, key, &installed, progress),
            Source::GitHub => github::query(http, target, &installed),
        };
        let result = match candidate {
            Ok(Some(release)) => probe(source, release, target, http, key, progress),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };
        progress(match &result {
            Ok(Some(Offer::Automatic(_))) => CheckPhase::Available,
            Ok(Some(Offer::Manual(..))) => CheckPhase::Manual,
            Ok(None) => CheckPhase::Current,
            Err(_) => CheckPhase::Failed,
        });
        result
    };
    if target.is_none() {
        return check_source(Source::GitHub);
    }
    std::thread::scope(|scope| {
        let site = scope.spawn(|| check_source(Source::Website));
        let github = check_source(Source::GitHub);
        choose(site.join().unwrap_or(Err(CHECK_ERROR)), github)
    })
}
