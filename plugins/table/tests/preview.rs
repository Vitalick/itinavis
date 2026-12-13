use itinavis_viewer::{Format, ViewerPlugin};
use itinavis_viewer_sdk::{LIMIT, VERSION};
use std::path::Path;

#[test]
fn sdk_association_runs_on_a_bounded_stream_for_each_format() {
    let program = env!("CARGO_BIN_EXE_itinavis-table");
    let config = format!("csv,tsv,jsonl,ndjson={VERSION}|{program}");
    for (name, expected, data) in [
        ("records.CSV", "CSV", "a,b\r\n1,example\r\n"),
        ("records.tsv", "TSV", "a\tb\n1\texample\n"),
        ("records.jsonl", "JSONL", "{\"a\":1,\"b\":\"example\"}\n"),
    ] {
        let plugin = ViewerPlugin::resolve(Path::new(name), &config)
            .unwrap()
            .unwrap();
        let result = plugin.preview(data.as_bytes()).unwrap();
        assert_eq!(result.format, Format::Custom(expected.into()));
        assert!(result.body.contains("example"));
        assert!(!result.truncated);
        let mut bytes = data.as_bytes().to_vec();
        bytes.resize(LIMIT, b'x');
        bytes.extend_from_slice(b"\nnever read");
        let mut input = bytes.as_slice();
        let preview = plugin.preview(&mut input).unwrap();
        assert!(preview.truncated);
        assert!(preview.body.contains("example") && !preview.body.contains("xxxx"));
        assert_eq!(input, b"never read");
    }
}
