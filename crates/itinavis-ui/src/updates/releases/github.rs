use super::*;

const MAX_PAGES: usize = 10;
const MAX_PAGE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct Release {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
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

    fn package(&self, version: &Version, target: &Installation) -> Option<Package> {
        let assets = self.assets.as_array()?;
        let find = |name: &str| {
            let mut matching = assets.iter().filter(|asset| asset["name"] == name);
            let asset = matching.next()?;
            (matching.next().is_none()
                && asset["state"] == "uploaded"
                && asset["browser_download_url"] == Source::GitHub.url(version, name))
            .then_some(asset)
        };
        let name = asset_name(version, target);
        let asset = find(&name)?;
        if find(&format!("{name}.sig"))?["size"] != 64 {
            return None;
        }
        Package::new(
            asset["size"].as_u64()?,
            asset["digest"].as_str()?.strip_prefix("sha256:")?,
        )
    }
}

pub(super) fn read_page(source: impl Read) -> Result<Vec<Release>, &'static str> {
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

pub(super) fn latest(
    target: Option<&Installation>,
    installed: &Version,
    mut fetch: impl FnMut(usize) -> Result<(Vec<Release>, bool), &'static str>,
) -> Result<Option<Candidate>, &'static str> {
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
            let (version, release) = best.ok_or(CHECK_ERROR)?;
            if &version <= installed {
                return Ok(None);
            }
            let package = target.and_then(|t| release.package(&version, t));
            let notes = ReleaseNotes::GitHub(release.body.unwrap_or_default());
            return Ok(Some(Candidate {
                version,
                package,
                notes,
            }));
        }
    }
    Err(CHECK_ERROR)
}

pub(super) fn query(
    http: &Http,
    target: Option<&Installation>,
    installed: &Version,
) -> Result<Option<Candidate>, &'static str> {
    latest(target, installed, |page| {
        let url =
            format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=100&page={page}");
        let response = http.get(&url)?;
        let more = response
            .headers()
            .get_all(reqwest::header::LINK)
            .iter()
            .any(|link| link.to_str().is_ok_and(|s| s.contains(r#"rel="next""#)));
        Ok((read_page(response)?, more))
    })
}
