//! Round trip of a real extracted `.unitypackage` directory (skipped when it is missing).

use std::path::Path;
use unity_package::Package;

const FIXTURES: &str = "/Volumes/D/work/unity-yaml-fixtures";

#[test]
fn real_package_survives_write_and_read() {
    if !Path::new(FIXTURES).is_dir() {
        eprintln!("skipped: {FIXTURES} is missing");
        return;
    }
    let original = Package::from_dir(FIXTURES).unwrap();
    assert!(original.len() >= 28, "only {} entries", original.len());
    assert!(original.problems().is_empty(), "{:?}", original.problems());

    let bytes = original.to_bytes().unwrap();
    let again = Package::from_bytes(&bytes).unwrap();
    assert_eq!(original.len(), again.len());
    for ((ga, ea), (gb, eb)) in original.entries().zip(again.entries()) {
        assert_eq!(ga, gb, "entry order");
        assert_eq!(ea.asset_bytes, eb.asset_bytes, "{ga} asset");
        assert_eq!(ea.meta.text(), eb.meta.text(), "{ga} meta");
        assert_eq!(ea.pathname, eb.pathname, "{ga} pathname");
        assert_eq!(ea.preview, eb.preview, "{ga} preview");
    }
    // Writing the re-read package is byte-stable.
    assert_eq!(bytes, again.to_bytes().unwrap());
}

#[test]
fn unpack_then_load_gives_the_same_package() {
    if !Path::new(FIXTURES).is_dir() {
        return;
    }
    let original = Package::from_dir(FIXTURES).unwrap();
    let dir = std::env::temp_dir().join(format!("unity-package-unpack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    original.unpack(&dir).unwrap();
    let loaded = Package::from_dir(&dir).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(original.to_bytes().unwrap(), loaded.to_bytes().unwrap());
}
