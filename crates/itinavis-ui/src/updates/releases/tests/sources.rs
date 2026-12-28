use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};

type Routes = HashMap<String, (u16, Vec<u8>)>;

const INDEX: &str = "/itinavis.com/updates/index.json";
const GITHUB: &str = "/api.github.com/repos/Vitalick/itinavis/releases?per_page=100&page=1";

fn key() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap()
}

fn sha(bytes: &[u8]) -> String {
    digest::digest(&digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sign(bytes: &[u8], name: &str) -> Vec<u8> {
    key()
        .sign(format!("{}  {name}\n", sha(bytes)).as_bytes())
        .as_ref()
        .to_vec()
}

fn package(source: Source, version: &str) -> String {
    let name = format!("Itinavis-{version}-stable-{MSI}");
    match source {
        Source::GitHub => {
            format!("/github.com/Vitalick/itinavis/releases/download/v{version}/{name}")
        }
        Source::Website => format!("/itinavis.com/updates/v{version}/{name}"),
    }
}

fn feed(site: &str, github: &str) -> Routes {
    let mut routes = Routes::new();
    for (source, version) in [(Source::Website, site), (Source::GitHub, github)] {
        let bytes = b"package";
        let url = package(source, version);
        let name = url.rsplit('/').next().unwrap();
        routes.insert(format!("{url}.sig"), (200, sign(bytes, name)));
        routes.insert(url.clone(), (200, bytes.to_vec()));
        if source == Source::Website {
            let branch = format!("{}.x", version.rsplit_once('.').unwrap().0);
            let index = json!({"schema":2,"versions":[
                {"version":"88.0.0-rc.1","branch":"88.0.x"},
                {"version":version,"branch":branch},
                {"version":"0.0.1","branch":"0.0.x"}
            ]})
            .to_string()
            .into_bytes();
            routes.insert(format!("{INDEX}.sig"), (200, sign(&index, "index.json")));
            routes.insert(INDEX.into(), (200, index));
            let path = format!("/itinavis.com/updates/v{version}/metadata.json");
            let metadata = json!({"schema":1, "version":version, "branch":branch,
                "notes":{"en":"New tabs","ru":"Новые вкладки","zh":"新标签页"},
                "assets":[{"name":name,"size":7,"sha256":sha(bytes)}]})
            .to_string()
            .into_bytes();
            routes.insert(
                format!("{path}.sig"),
                (200, sign(&metadata, "metadata.json")),
            );
            routes.insert(path, (200, metadata));
        } else {
            let mut item = release(version, MSI);
            item["body"] = json!("New tabs\n\nНовые вкладки");
            item["assets"][0]["digest"] = json!(format!("sha256:{}", sha(bytes)));
            routes.insert(GITHUB.into(), (200, json!([item]).to_string().into_bytes()));
        }
    }
    routes
}

// Serve independent responses for both origins on a disposable loopback port.
// Production clients are HTTPS-only and never read an endpoint from user data.
fn run(routes: Routes) -> Check {
    serve(routes, |http| {
        check_sources(
            http,
            Some(&target(MSI)),
            key().public_key().as_ref(),
            |_, _| {},
        )
    })
}

fn serve<T>(routes: Routes, test: impl FnOnce(&Http) -> T) -> T {
    record_requests(routes, test).0
}

fn record_requests<T>(routes: Routes, test: impl FnOnce(&Http) -> T) -> (T, Vec<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let http = Http {
        client: Client::builder().no_proxy().build().unwrap(),
        deadline: Instant::now() + Duration::from_secs(8),
        local_server: Some(format!("http://{address}")),
    };
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut requests = Vec::new();
            for incoming in listener.incoming() {
                let mut stream = incoming.unwrap();
                if done.load(Ordering::Acquire) {
                    break;
                }
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut request = BufReader::new(&stream);
                let mut first = String::new();
                request.read_line(&mut first).unwrap();
                for line in request.lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let path = first.split_whitespace().nth(1).unwrap();
                requests.push(format!(
                    "{} {path}",
                    first.split_whitespace().next().unwrap()
                ));
                let missing = (404, vec![]);
                let (code, body) = routes.get(path).unwrap_or(&missing);
                write!(
                    stream,
                    "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                if !first.starts_with("HEAD ") {
                    stream.write_all(body).unwrap();
                }
            }
            requests
        });
        let result = test(&http);
        done.store(true, Ordering::Release);
        std::net::TcpStream::connect(address).unwrap();
        (result, server.join().unwrap())
    })
}

#[test]
fn each_check_reads_both_catalogs_but_skips_current_and_older_assets() {
    for version in [env!("CARGO_PKG_VERSION"), "0.0.2"] {
        let (results, mut requests) = record_requests(feed(version, version), |http| {
            [(); 2].map(|_| {
                check_sources(
                    http,
                    Some(&target(MSI)),
                    key().public_key().as_ref(),
                    |_, _| {},
                )
            })
        });
        assert!(results.iter().all(|result| matches!(result, Ok(None))));
        let mut expected = vec![
            format!("GET {INDEX}"),
            format!("GET {INDEX}.sig"),
            format!("GET {GITHUB}"),
        ];
        expected.extend_from_within(..);
        expected.sort();
        requests.sort();
        assert_eq!(requests, expected);
    }

    // A forged "up to date" index cannot stand in for a valid result.
    let mut invalid = feed(env!("CARGO_PKG_VERSION"), "0.0.2");
    invalid.remove(GITHUB);
    invalid.insert(format!("{INDEX}.sig"), (200, vec![0; 64]));
    assert!(run(invalid).is_err());
}

#[test]
fn reports_each_sources_progress_and_only_probes_newer_versions() {
    use CheckPhase::*;
    for (site, github, source) in [
        ("42.0.0", "0.0.2", Source::Website),
        ("0.0.2", "42.0.0", Source::GitHub),
    ] {
        let events = std::sync::Mutex::new(Vec::new());
        let (result, requests) = record_requests(feed(site, github), |http| {
            check_sources(
                http,
                Some(&target(MSI)),
                key().public_key().as_ref(),
                |origin, phase| {
                    events.lock().unwrap().push((origin, phase));
                },
            )
        });
        assert!(matches!(result, Ok(Some(Offer::Automatic(u))) if u.source == source));
        let events = events.into_inner().unwrap();
        for origin in [Source::Website, Source::GitHub] {
            let phases = events
                .iter()
                .filter_map(|&(s, phase)| (s == origin).then_some(phase))
                .collect::<Vec<_>>();
            let mut expected = vec![Releases];
            if origin == Source::Website {
                expected.push(IndexSignature);
                if origin == source {
                    expected.extend([Metadata, MetadataSignature]);
                }
            }
            if origin == source {
                expected.extend([PackageSignature, Available]);
                let path = package(origin, "42.0.0");
                assert!(requests.contains(&format!("GET {path}.sig")));
                assert!(!requests.iter().any(|request| request.ends_with(&path)));
            } else {
                expected.push(Current);
                assert!(!requests.iter().any(|request| request.contains("0.0.2")));
            }
            assert_eq!(phases, expected);
        }
    }
}

#[test]
fn discovery_never_contacts_an_installer_and_download_gets_one_native_package() {
    const VERSION: &str = "42.1.0";
    let suffixes = [
        MSI,
        "x86_64-unknown-linux-gnu.AppImage",
        "aarch64-apple-darwin.dmg",
        "x86_64-apple-darwin.dmg",
    ];
    let mut routes = feed(VERSION, VERSION);
    let meta = format!("/itinavis.com/updates/v{VERSION}/metadata.json");
    let mut metadata: Value = serde_json::from_slice(&routes[&meta].1).unwrap();
    let mut github: Value = serde_json::from_slice(&routes[GITHUB].1).unwrap();
    for suffix in &suffixes[1..] {
        let mut other = release(VERSION, suffix);
        other["assets"][0]["digest"] = json!(format!("sha256:{}", sha(b"package")));
        github[0]["assets"]
            .as_array_mut()
            .unwrap()
            .append(other["assets"].as_array_mut().unwrap());
        let name = format!("Itinavis-{VERSION}-stable-{suffix}");
        metadata["assets"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":name,"size":7,"sha256":sha(b"package")}));
        for source in [Source::Website, Source::GitHub] {
            let url = package(source, VERSION).replace(MSI, suffix);
            routes.insert(format!("{url}.sig"), (200, sign(b"package", &name)));
            routes.insert(url, (200, b"package".to_vec()));
        }
    }
    let body = metadata.to_string().into_bytes();
    routes.insert(format!("{meta}.sig"), (200, sign(&body, "metadata.json")));
    routes.insert(meta.clone(), (200, body));
    routes.insert(GITHUB.into(), (200, github.to_string().into_bytes()));
    for suffix in suffixes {
        let (result, mut requests) = record_requests(routes.clone(), |http| {
            check_sources(
                http,
                Some(&target(suffix)),
                key().public_key().as_ref(),
                |_, _| {},
            )
        });
        let Ok(Some(Offer::Automatic(update))) = result else {
            panic!("no offer for {suffix}");
        };
        let site = package(Source::Website, VERSION).replace(MSI, suffix);
        let gh = package(Source::GitHub, VERSION).replace(MSI, suffix);
        let mut expected = vec![
            format!("GET {INDEX}"),
            format!("GET {INDEX}.sig"),
            format!("GET {meta}"),
            format!("GET {meta}.sig"),
            format!("GET {GITHUB}"),
            format!("GET {site}.sig"),
            format!("GET {gh}.sig"),
        ];
        requests.sort();
        expected.sort();
        assert_eq!(requests, expected);
        let (download, requests) = record_requests(routes.clone(), |http| {
            update.download_with(http, key().public_key().as_ref(), |_| {})
        });
        assert!(download.is_ok());
        assert_eq!(requests, [format!("GET {site}")]);
    }
}

#[test]
fn shows_the_mirror_then_verifies_the_download_before_installation() {
    use DownloadPhase::*;
    let update = automatic(feed("42.1.0", "42.1.0"));
    let mut routes = feed("42.1.0", "42.1.0");
    routes.remove(&package(Source::Website, "42.1.0"));
    let phases = std::cell::RefCell::new(Vec::new());
    let download = serve(routes, |http| {
        update.download_with(http, key().public_key().as_ref(), |phase| {
            phases.borrow_mut().push(phase)
        })
    });
    assert!(download.is_ok());
    assert_eq!(
        phases.into_inner(),
        [
            Fetching(Source::Website),
            Fetching(Source::GitHub),
            Verifying
        ]
    );
}

#[test]
fn download_uses_only_the_chosen_version_and_checks_the_actual_bytes() {
    let download = |update: &Update, routes| {
        serve(routes, |http| {
            update.download_with(http, key().public_key().as_ref(), |_| {})
        })
    };
    let update = automatic(feed("42.1.0", "42.1.0"));
    let mut routes = feed("42.1.0", "42.1.0");
    let site = package(Source::Website, "42.1.0");
    let github = package(Source::GitHub, "42.1.0");
    routes.remove(&github);
    let staged = download(&update, routes.clone()).unwrap();
    assert_eq!(staged.job.version, "42.1.0");
    routes.insert(github, (200, b"package".to_vec()));
    for failure in [
        (503, vec![]),
        (403, b"package".to_vec()),
        (200, b"wrong size".to_vec()),
    ] {
        routes.insert(site.clone(), failure);
        assert!(download(&update, routes.clone()).is_ok());
    }
    routes.insert(site, (200, b"changed".to_vec()));
    assert_eq!(download(&update, routes).err(), Some("update.invalid"));
    let newer_site = automatic(feed("42.2.0", "42.1.0"));
    assert_eq!(
        download(&newer_site, feed("42.1.0", "42.1.0")).err(),
        Some("update.download_error")
    );
}

fn automatic(routes: Routes) -> Update {
    let Ok(Some(Offer::Automatic(update))) = run(routes) else {
        panic!("expected verified update")
    };
    update
}

#[test]
fn compares_both_signed_sources_by_version_and_prefers_website_on_ties() {
    let site = automatic(feed("42.10.0", "42.9.9"));
    assert_eq!(site.source, Source::Website);
    assert_eq!(site.version, Version::new(42, 10, 0));
    assert_eq!(site.notes.text("ru"), "Новые вкладки");
    assert_eq!(site.notes.text("zh-CN"), "新标签页");
    assert_eq!(site.notes.text("en"), "New tabs");
    assert!(!site.mirror);
    let gh = automatic(feed("42.1.0", "42.2.0"));
    assert_eq!(gh.source, Source::GitHub);
    for locale in ["ru", "en"] {
        assert_eq!(gh.notes.text(locale), "New tabs\n\nНовые вкладки");
    }
    let same = automatic(feed("42.1.0", "42.1.0"));
    assert_eq!(same.source, Source::Website);
    assert!(same.mirror);
    assert!(matches!(run(feed("0.0.2", "0.0.1")), Ok(None)));
}

#[test]
fn each_source_works_alone_and_rejects_bad_signatures_and_http_failures() {
    for source in [Source::Website, Source::GitHub] {
        let other = if source == Source::Website {
            Source::GitHub
        } else {
            Source::Website
        };
        let index = if source == Source::Website {
            INDEX
        } else {
            GITHUB
        };
        let path = package(source, "42.1.0");
        for (url, status, body) in [
            (index.to_string(), 503, vec![]),
            (index.to_string(), 200, b"<html>parked</html>".to_vec()),
            (format!("{path}.sig"), 200, vec![0; 64]),
            (format!("{path}.sig"), 404, vec![]),
        ] {
            let mut routes = feed("42.1.0", "42.1.0");
            routes.insert(url, (status, body));
            let update = automatic(routes);
            assert_eq!(update.source, other);
            assert!(!update.mirror);
        }
    }
    assert!(run(Routes::new()).is_err());
    let mut routes = feed("44.0.0", "42.0.0");
    routes.insert(format!("{INDEX}.sig"), (200, vec![0; 64]));
    assert_eq!(automatic(routes).source, Source::GitHub);
    let mut routes = feed("42.0.0", "44.0.0");
    routes.remove(&format!("{}.sig", package(Source::GitHub, "44.0.0")));
    assert_eq!(automatic(routes).source, Source::Website);
}

#[test]
fn empty_or_unsupported_signed_indexes_cannot_displace_github() {
    for index in [
        json!({"schema":2,"versions":[]}),
        json!({"schema":3,"versions":[{"version":"44.0.0","branch":"44.0.x"}]}),
        json!({"schema":2,"versions":[{"version":"44.0.0","branch":"43.0.x"}]}),
        json!({"schema":2,"versions":[{"version":"88.0.0-preview","branch":"88.0.x"}]}),
    ] {
        let mut routes = feed("44.0.0", "42.0.0");
        let body = index.to_string().into_bytes();
        routes.insert(format!("{INDEX}.sig"), (200, sign(&body, "index.json")));
        routes.insert(INDEX.into(), (200, body));
        assert_eq!(automatic(routes).source, Source::GitHub);
    }
    let mut incomplete = feed("44.0.0", "42.0.0");
    incomplete.remove(INDEX);
    incomplete.remove(&format!("{}.sig", package(Source::GitHub, "42.0.0")));
    assert!(
        matches!(run(incomplete),Ok(Some(Offer::Manual(v, notes))) if v == Version::new(42,0,0) && notes.text("ru")=="New tabs\n\nНовые вкладки")
    );
}

#[test]
fn rejects_missing_modified_or_misplaced_release_metadata() {
    let path = "/itinavis.com/updates/v44.0.0/metadata.json";
    let signature = format!("{path}.sig");
    let other = feed("43.0.0", "42.0.0");
    for invalid in ["missing", "modified", "another version"] {
        let mut routes = feed("44.0.0", "42.0.0");
        match invalid {
            "missing" => {
                routes.remove(&signature);
            }
            "modified" => routes.get_mut(path).unwrap().1.push(b' '),
            _ => {
                for key in [path, &signature] {
                    routes.insert(key.into(), other[&key.replace("44.0.0", "43.0.0")].clone());
                }
            }
        }
        assert_eq!(automatic(routes).source, Source::GitHub, "{invalid}");
    }
}
