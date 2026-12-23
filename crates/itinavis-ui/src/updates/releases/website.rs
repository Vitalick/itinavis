use super::*;

pub(super) const BASE: &str = "https://itinavis.com/updates";
const INDEX: &str = "index.json";
const MAX_INDEX: u64 = 2 * 1024 * 1024;

#[derive(Deserialize)]
struct Index {
    schema: u32,
    versions: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    version: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    sha256: String,
}

pub(super) fn query(
    http: &Http,
    target: Option<&Installation>,
    key: &[u8],
) -> Result<Candidate, &'static str> {
    let url = format!("{BASE}/{INDEX}");
    let bytes = http.bytes(&url, MAX_INDEX)?;
    let signature = http.bytes(&format!("{url}.sig"), 64)?;
    parse(&bytes, &signature, target, key)
}

pub(super) fn parse(
    bytes: &[u8],
    signature: &[u8],
    target: Option<&Installation>,
    key: &[u8],
) -> Result<Candidate, &'static str> {
    verify(bytes, INDEX, signature, key).map_err(|_| CHECK_ERROR)?;
    let index: Index = serde_json::from_slice(bytes).map_err(|_| CHECK_ERROR)?;
    if index.schema != 1 {
        return Err(CHECK_ERROR);
    }
    let mut releases = std::collections::BTreeMap::new();
    for entry in index.versions {
        if let Ok(version) = Version::parse(&entry.version)
            && version.pre.is_empty()
            && version.build.is_empty()
            && releases.insert(version, entry.assets).is_some()
        {
            return Err(CHECK_ERROR);
        }
    }
    let (version, assets) = releases.pop_last().ok_or(CHECK_ERROR)?;
    let name = asset_name(&version, target.ok_or(CHECK_ERROR)?);
    let mut matches = assets.into_iter().filter(|asset| asset.name == name);
    let asset = matches.next().ok_or(CHECK_ERROR)?;
    if matches.next().is_some() {
        return Err(CHECK_ERROR);
    }
    Ok(Candidate {
        version,
        package: Package::new(asset.size, &asset.sha256),
    })
}
