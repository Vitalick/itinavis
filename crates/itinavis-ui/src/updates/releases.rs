//! A release is discoverable independently of whether it can be installed.
//! Only the repository and a validated version are ever used to build URLs.
use super::*;
use std::time::Instant;

#[cfg(test)]
mod tests;

const CHECK_ERROR: &str = "update.check_error";
const MAX_PAGES: usize = 10;
const MAX_PAGE_BYTES: u64 = 8 * 1024 * 1024;

pub(super) enum Offer {
    Automatic(Update),
    Manual(Version),
}

pub(super) fn repository_url() -> String {
    format!("https://github.com/{REPOSITORY}")
}

pub(super) fn release_url(version: Option<&Version>) -> String {
    let releases = format!("{}/releases", repository_url());
    match version {
        Some(version) => format!("{releases}/tag/v{version}"),
        None => releases,
    }
}

pub(super) fn download_url(version: &Version, name: &str) -> String {
    format!("{}/download/v{version}/{name}", release_url(None))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    name: Option<String>,
    draft: bool,
    prerelease: bool,
    // A changed asset schema must not hide a newer stable release.
    #[serde(default)]
    assets: serde_json::Value,
}

impl Release {
    fn stable_version(&self) -> Option<Version> {
        if self.draft || self.prerelease {
            return None;
        }
        let number = self.tag_name.strip_prefix('v')?;
        let version = Version::parse(number).ok()?;
        if !version.pre.is_empty() || !version.build.is_empty() {
            return None;
        }
        // Keep this allowlist in sync with distribute.py. A preview with a
        // plain tag and a missing GitHub prerelease flag must also be ignored.
        let title = self.name.as_deref().unwrap_or_default().trim();
        if !title.is_empty() {
            let title = title.strip_prefix("Itinavis ").unwrap_or(title);
            let title = title
                .strip_suffix(" (Stable)")
                .or_else(|| title.strip_suffix(" Stable"))
                .unwrap_or(title);
            if title != number && title != self.tag_name {
                return None;
            }
        }
        // A release can be mislabelled on GitHub while the packages still
        // carry the preview channel. Never advertise those as stable.
        let prefix = format!("Itinavis-{number}-");
        let mut preview = false;
        for asset in self.assets.as_array().into_iter().flatten() {
            if let Some(channel) = asset["name"].as_str().and_then(|s| s.strip_prefix(&prefix)) {
                let channel = channel.to_ascii_lowercase();
                if channel.starts_with("stable-") {
                    return Some(version);
                }
                preview |= [
                    "preview",
                    "rc",
                    "release-candidate",
                    "alpha",
                    "beta",
                    "nightly",
                ]
                .iter()
                .any(|marker| channel.starts_with(marker));
            }
        }
        (!preview).then_some(version)
    }

    fn package_size(&self, version: &Version, target: &Installation) -> Option<u64> {
        let assets = self.assets.as_array()?;
        let size = |name: &str| {
            let mut matching = assets.iter().filter(|asset| asset["name"] == name);
            let asset = matching.next()?;
            if matching.next().is_some()
                || asset["state"] != "uploaded"
                || asset["browser_download_url"] != download_url(version, name)
            {
                return None;
            }
            asset["size"].as_u64()
        };
        let name = asset_name(version, target);
        let bytes = size(&name)?;
        ((1..=MAX_PACKAGE).contains(&bytes) && size(&format!("{name}.sig"))? == 64).then_some(bytes)
    }
}

fn read_page(source: impl Read) -> Result<Vec<Release>, &'static str> {
    let mut bytes = Vec::new();
    source
        .take(MAX_PAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| CHECK_ERROR)?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(CHECK_ERROR);
    }
    serde_json::from_slice(&bytes).map_err(|_| CHECK_ERROR)
}

fn latest(
    target: Option<Installation>,
    mut fetch: impl FnMut(usize) -> Result<(Vec<Release>, bool), &'static str>,
) -> Result<Option<Offer>, &'static str> {
    let mut best: Option<(Version, Release)> = None;
    for page in 1..=MAX_PAGES {
        let (releases, more) = fetch(page)?;
        for release in releases {
            if let Some(version) = release.stable_version()
                && best.as_ref().is_none_or(|(current, _)| version > *current)
            {
                best = Some((version, release));
            }
        }
        if !more {
            let Some((version, release)) = best else {
                return Ok(None);
            };
            if version <= Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo version") {
                return Ok(None);
            }
            // Never install an older release just because it has a matching asset.
            return Ok(Some(
                if let Some(target) = target
                    && let Some(size) = release.package_size(&version, &target)
                {
                    Offer::Automatic(Update {
                        version,
                        target,
                        size,
                    })
                } else {
                    Offer::Manual(version)
                },
            ));
        }
    }
    // A partial response cannot establish which stable release is newest.
    Err(CHECK_ERROR)
}

pub(super) fn check(at_startup: bool) -> Result<Option<Offer>, &'static str> {
    let target = itinavis_config::installation_exe()
        .ok()
        .and_then(|exe| Native::detect(&exe));
    if at_startup && target.is_none() {
        return Err("update.unsupported");
    }
    let client = client().map_err(|_| CHECK_ERROR)?;
    let deadline = Instant::now() + Duration::from_secs(20);
    latest(target, |page| {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(CHECK_ERROR)?;
        let response = client
            .get(format!(
                "https://api.github.com/repos/{REPOSITORY}/releases?per_page=100&page={page}"
            ))
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .timeout(remaining)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|_| CHECK_ERROR)?;
        let more = response
            .headers()
            .get_all(reqwest::header::LINK)
            .iter()
            .any(|link| link.to_str().is_ok_and(|s| s.contains(r#"rel="next""#)));
        Ok((read_page(response)?, more))
    })
}
