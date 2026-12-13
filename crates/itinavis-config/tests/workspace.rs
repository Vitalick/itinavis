use itinavis_config::{config_file, set_workspace, workspace, write_json};

#[test]
fn workspace_is_isolated_and_cannot_switch_under_a_live_job() {
    assert!(workspace().is_none());
    assert!(set_workspace("relative".into()).is_err());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("profiles");
    set_workspace(root.clone()).unwrap();
    assert!(set_workspace(temp.path().join("other")).is_err());
    assert!(!temp.path().join("other").exists());
    let file = config_file("connections.json").unwrap();
    write_json(&file, &vec!["test"]).unwrap();
    assert_eq!(file, root.canonicalize().unwrap().join("connections.json"));
    assert!(config_file("../escape").is_err());
}
