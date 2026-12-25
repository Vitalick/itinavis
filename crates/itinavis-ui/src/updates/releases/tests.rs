use super::*;
use github::{latest, read_page};
mod sources;
use serde_json::{Value, json};

const MSI: &str = "x86_64-pc-windows-msvc.msi";
const BASELINE: Version = Version::new(0, 0, 0);

fn target(suffix: &'static str) -> Installation {
    Installation {
        launcher: "app".into(),
        suffix,
    }
}

fn release(number: &str, suffix: &str) -> Value {
    let name = format!("Itinavis-{number}-stable-{suffix}");
    let url = format!("https://github.com/Vitalick/itinavis/releases/download/v{number}/{name}");
    json!({
        "name": format!("Itinavis {number}"),
        "tag_name": format!("v{number}"),
        "prerelease": false, "draft": false,
        "assets": [
            {"name": name, "size": 7, "digest":format!("sha256:{}", "a".repeat(64)), "state": "uploaded", "browser_download_url": url},
            {"name": format!("{name}.sig"), "size": 64, "state": "uploaded", "browser_download_url": format!("{url}.sig")}
        ]
    })
}

fn select(entries: Value, target: Option<Installation>) -> Option<Candidate> {
    latest(target.as_ref(), &BASELINE, |_| {
        Ok((read_page(entries.to_string().as_bytes())?, false))
    })
    .unwrap()
}

#[test]
fn selects_only_the_installations_exact_signed_package() {
    for suffix in [
        "x86_64-pc-windows-msvc.portable.zip",
        MSI,
        "x86_64-unknown-linux-gnu.AppImage",
        "aarch64-apple-darwin.dmg",
    ] {
        let releases = json!([release("42.10.0", suffix)]);
        let Some(update) = select(releases, Some(target(suffix))) else {
            panic!("Expected an automatic update for {suffix}");
        };

        assert_eq!(update.version, Version::new(42, 10, 0));
        assert_eq!(update.package.unwrap().size, 7);
    }
}

#[test]
fn ignores_drafts_prereleases_and_nonstandard_tags_or_titles_even_without_flags() {
    let mut list = vec![
        release(env!("CARGO_PKG_VERSION"), MSI),
        release("0.0.1", MSI),
    ];
    for flag in ["draft", "prerelease"] {
        let mut item = release("43.0.0", MSI);
        item[flag] = json!(true);
        list.push(item);
    }
    for tag in [
        "v43.0.0-preview",
        "v43.0.0-rc.1",
        "v43.0.0+build",
        "v43.0",
        "43.0.0",
        "v043.0.0",
        "v43.0.0/other",
        "plugin-v43.0.0",
    ] {
        let mut item = release("43.0.0", MSI);
        item["tag_name"] = json!(tag);
        item["name"] = Value::Null;
        list.push(item);
    }
    for title in [
        "Itinavis 43.0.0 Preview",
        "Itinavis 43.0.0 RC1",
        "Release Candidate",
        "Itinavis 43.0.0-beta",
        "Itinavis 44.0.0",
        "Other 43.0.0",
    ] {
        let mut item = release("43.0.0", MSI);
        item["name"] = json!(title);
        list.push(item);
    }
    for channel in ["preview", "RC1", "release-candidate", "nightly"] {
        let item = release("43.0.0", MSI)
            .to_string()
            .replace("-stable-", &format!("-{channel}-"));
        list.push(serde_json::from_str(&item).unwrap());
    }
    assert_eq!(
        select(json!(list), Some(target(MSI)))
            .unwrap()
            .version
            .to_string(),
        env!("CARGO_PKG_VERSION")
    );
    list.push(release("42.9.0", MSI));
    assert!(
        matches!(select(json!(list), Some(target(MSI))), Some(update) if update.version == Version::new(42,9,0))
    );
}

#[test]
fn selects_by_version_across_pages_independent_of_branches_and_publish_order() {
    let mut newest = release("42.10.0", MSI);
    newest["name"] = json!("Itinavis v42.10.0 (Stable)");
    newest["target_commitish"] = json!("release/42");
    let result = latest(Some(&target(MSI)), &Version::new(42, 9, 9), |page| {
        let list = match page {
            1 => json!([release("42.9.9", MSI)]),
            2 => json!([newest, release("41.0.5", MSI)]),
            _ => panic!("read past last page"),
        };
        Ok((read_page(list.to_string().as_bytes())?, page == 1))
    });
    assert!(matches!(result, Ok(Some(update)) if update.version == Version::new(42,10,0)));
}

#[test]
fn unusable_newest_release_never_disappears_or_installs_an_older_package() {
    let mut examples = Vec::new();
    for assets in [Value::Null, json!({}), json!([]), json!([{"id": 12}])] {
        let mut item = release("42.10.0", MSI);
        item["assets"] = assets;
        examples.push(item);
    }
    for index in 0..2 {
        let mut item = release("42.10.0", MSI);
        item["assets"].as_array_mut().unwrap().remove(index);
        examples.push(item);
        let mut item = release("42.10.0", MSI);
        let asset = item["assets"][index].clone();
        item["assets"].as_array_mut().unwrap().push(asset);
        examples.push(item);
        for (field, value) in [
            ("state", json!("starter")),
            ("size", json!(0)),
            ("size", json!(MAX_PACKAGE + 1)),
            (
                "browser_download_url",
                json!("https://example.org/untrusted"),
            ),
            (
                "name",
                json!("Itinavis-42.10.0-preview-x86_64-pc-windows-msvc.msi"),
            ),
        ] {
            let mut item = release("42.10.0", MSI);
            item["assets"][index][field] = value;
            examples.push(item);
        }
    }
    examples.push(release("42.10.0", "x86_64-pc-windows-msvc.portable.zip"));
    for digest in [Value::Null, json!("sha1:abc"), json!("sha256:xxx")] {
        let mut item = release("42.10.0", MSI);
        item["assets"][0]["digest"] = digest;
        examples.push(item);
    }
    for newest in examples {
        let list = json!([release("42.9.0", MSI), newest]);
        assert!(
            matches!(select(list, Some(target(MSI))), Some(Candidate {version, package:None, ..}) if version == Version::new(42,10,0))
        );
    }
    assert!(matches!(
        select(json!([release("42.10.0", MSI)]), None),
        Some(Candidate { package: None, .. })
    ));
}

#[test]
fn failed_or_truncated_queries_never_report_current_or_install_partial_results() {
    assert!(read_page(&b"not json"[..]).is_err());
    assert!(read_page(&b"[{}]"[..]).is_err());
    assert!(read_page(io::repeat(b' ')).is_err());
    let partial = latest(Some(&target(MSI)), &BASELINE, |page| {
        if page == 1 {
            Ok((
                read_page(json!([release("42.9.0", MSI)]).to_string().as_bytes())?,
                true,
            ))
        } else {
            Err(CHECK_ERROR)
        }
    });
    assert!(partial.is_err());
    assert!(latest(None, &BASELINE, |_| Ok((vec![], true))).is_err());
}

#[test]
fn manual_links_only_open_the_official_repository_and_version() {
    assert_eq!(repository_url(), "https://github.com/Vitalick/itinavis");
    assert_eq!(
        release_url(None),
        "https://github.com/Vitalick/itinavis/releases"
    );
    assert_eq!(
        release_url(Some(&Version::new(42, 10, 0))),
        "https://github.com/Vitalick/itinavis/releases/tag/v42.10.0"
    );
}
