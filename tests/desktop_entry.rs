//! Exercise the native desktop entry without creating a window or opening user data.
#![cfg(feature = "desktop")]

use std::process::Command;

#[test]
fn version_does_not_open_the_desktop_or_user_data() {
    let root = tempfile::tempdir().unwrap();
    let isolated = root.path().join("must-not-be-created");
    let version = Command::new(env!("CARGO_BIN_EXE_mantash"))
        .env("MANTASH_DATA_DIR", &isolated)
        .current_dir(root.path())
        .arg("--version")
        .output()
        .unwrap();
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim(),
        format!("MantaSH {}", env!("CARGO_PKG_VERSION"))
    );
    assert!(!isolated.exists());
}
