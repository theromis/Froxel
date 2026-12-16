// Command-line arguments of the window: `--version` and the file to open.

use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| arg.to_string()).collect()
}

#[test]
fn version_flags_ask_for_the_version() {
    for flag in ["--version", "-V"] {
        let parsed = parse_gui(&args(&[flag])).expect("the flag parses");
        assert!(parsed.version, "{flag} asks for the version");
    }
    assert!(!parse_gui(&args(&[])).expect("no arguments").version);
}

#[test]
fn version_line_names_the_crate_version() {
    assert_eq!(
        version_line(),
        format!("froxel {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn a_missing_start_file_is_an_error() {
    let dir = std::env::temp_dir().join(format!("froxel-args-{}", std::process::id()));
    let path = dir.join("version");
    let mut session = Session::new();
    let err = open_start_file(&mut session, &path).expect_err("a missing file fails");
    assert!(err.contains("version"), "the error names the file: {err}");
    assert!(session.path.is_none(), "nothing was opened");
}

#[test]
fn a_start_file_that_exists_opens() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/examples/lily_pad.vox");
    let mut session = Session::new();
    open_start_file(&mut session, &path).expect("the fixture opens");
    assert_eq!(session.path.as_deref(), Some(path.as_path()));
}
