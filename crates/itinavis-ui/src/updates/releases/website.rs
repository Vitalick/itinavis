use super::*;

pub(super) const BASE: &str = "https://itinavis.com/updates";
const INDEX: &str = "index.json";
const METADATA: &str = "metadata.json";
const MAX_JSON: u64 = 2 * 1024 * 1024;

#[derive(Deserialize)]
struct Index {
    schema: u32,
    versions: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    version: String,
    branch: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Notes {
    en: String,
    ru: String,
    zh: String,
}

#[derive(Deserialize)]
struct Metadata {
    schema: u32,
    version: String,
    branch: String,
    #[serde(default)]
    notes: Notes,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    sha256: String,
}

fn signed_json<T: serde::de::DeserializeOwned>(
    http: &Http,
    url: &str,
    name: &str,
    key: &[u8],
    report: impl Fn(CheckPhase),
) -> Result<T, &'static str> {
    let bytes = http.bytes(url, MAX_JSON)?;
    report(match name {
        INDEX => CheckPhase::IndexSignature,
        _ => CheckPhase::MetadataSignature,
    });
    let signature = http.bytes(&format!("{url}.sig"), 64)?;
    verify(&bytes[..], name, &signature, key).map_err(|_| CHECK_ERROR)?;
    serde_json::from_slice(&bytes).map_err(|_| CHECK_ERROR)
}

pub(super) fn query(
    http: &Http,
    target: Option<&Installation>,
    key: &[u8],
    installed: &Version,
    report: impl Fn(CheckPhase) + Copy,
) -> Result<Option<Candidate>, &'static str> {
    let target = target.ok_or(CHECK_ERROR)?;
    let index: Index = signed_json(http, &format!("{BASE}/{INDEX}"), INDEX, key, report)?;
    if index.schema != 2 {
        return Err(CHECK_ERROR);
    }
    let mut releases = std::collections::BTreeSet::new();
    for entry in index.versions {
        if let Ok(version) = Version::parse(&entry.version)
            && version.pre.is_empty()
            && version.build.is_empty()
            && (entry.branch != format!("{}.{}.x", version.major, version.minor)
                || !releases.insert(version))
        {
            return Err(CHECK_ERROR);
        }
    }
    let version = releases.pop_last().ok_or(CHECK_ERROR)?;
    if &version <= installed {
        return Ok(None);
    }
    report(CheckPhase::Metadata);
    let url = Source::Website.url(&version, METADATA);
    let metadata: Metadata = signed_json(http, &url, METADATA, key, report)?;
    if metadata.schema != 1
        || metadata.version != version.to_string()
        || metadata.branch != format!("{}.{}.x", version.major, version.minor)
    {
        return Err(CHECK_ERROR);
    }
    let name = asset_name(&version, target);
    let mut matches = metadata
        .assets
        .into_iter()
        .filter(|asset| asset.name == name);
    let asset = matches.next().ok_or(CHECK_ERROR)?;
    if matches.next().is_some() {
        return Err(CHECK_ERROR);
    }
    Ok(Some(Candidate {
        version,
        notes: ReleaseNotes::Website {
            en: metadata.notes.en,
            ru: metadata.notes.ru,
            zh: metadata.notes.zh,
        },
        package: Package::new(asset.size, &asset.sha256),
    }))
}
