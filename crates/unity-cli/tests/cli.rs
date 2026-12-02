//! End-to-end tests of the `unity` binary against the sample bundles.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

const SAMPLE_B: &str = "/tmp/sm4task/sample_b.bundle";

fn unity(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_unity"))
        .args(args)
        .output()
        .expect("run unity")
}

fn json_of(args: &[&str]) -> Value {
    let out = unity(args);
    assert!(
        out.status.success(),
        "unity {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is exactly one JSON document")
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("unity-cli-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

const WANT: [(i64, i64); 20] = [
    (1, 364),
    (4, 364),
    (21, 15),
    (23, 4),
    (28, 141),
    (33, 4),
    (43, 15),
    (48, 10),
    (74, 595),
    (82, 7),
    (83, 7),
    (90, 1),
    (91, 8),
    (95, 1),
    (108, 9),
    (114, 1750),
    (115, 20),
    (137, 13),
    (142, 1),
    (319, 1),
];

#[test]
fn info_json_matches_the_inventory() {
    let doc = json_of(&["info", "--json", SAMPLE_B]);
    let b = &doc["bundles"][0];
    assert_eq!(b["totalObjects"], 3330);
    assert_eq!(b["serializedFiles"], 1);
    assert_eq!(b["nodeCount"], 3);
    let got: Vec<(i64, i64)> = b["classes"]
        .as_array()
        .expect("classes")
        .iter()
        .map(|c| {
            (
                c["classId"].as_i64().unwrap_or(-1),
                c["count"].as_i64().unwrap_or(-1),
            )
        })
        .collect();
    assert_eq!(got, WANT);
    assert!(b["classes"]
        .as_array()
        .is_some_and(|c| c.iter().any(|x| x["name"] == "GameObject")));
}

#[test]
fn info_strict_is_clean_on_samples() {
    let out = unity(&["info", "--strict", "--json", SAMPLE_B]);
    assert!(out.status.success());
}

#[test]
fn ls_filters_by_class_name_and_id() {
    let by_name = json_of(&["ls", SAMPLE_B, "--class", "Mesh", "--json"]);
    let by_id = json_of(&["ls", SAMPLE_B, "--class", "43", "--json"]);
    assert_eq!(by_name, by_id);
    let text = by_name.to_string();
    assert!(text.contains("pathId") || text.contains("path_id"));
}

#[test]
fn formats_is_a_texture_histogram() {
    let doc = json_of(&["formats", SAMPLE_B]);
    let total: i64 = doc["histogram"]
        .as_array()
        .expect("histogram")
        .iter()
        .filter_map(|h| h["count"].as_i64())
        .sum();
    assert_eq!(total, 141);
    assert!(doc["histogram"][0]["mipCount"].is_number());
}

#[test]
fn peek_and_tree_emit_json() {
    let peek = json_of(&["peek", SAMPLE_B, "--class", "142", "--json", "--depth", "2"]);
    assert!(peek.is_object());
    let tree = json_of(&["tree", SAMPLE_B, "--class", "142", "--json"]);
    assert!(tree.is_object() || tree.is_array());
}

#[test]
fn objects_writes_per_class_documents() {
    let dir = temp_dir("objects");
    let dir_s = dir.to_string_lossy().into_owned();
    let doc = json_of(&["objects", SAMPLE_B, "--out", &dir_s, "--json"]);
    assert_eq!(doc["classes"].as_array().map(Vec::len), Some(WANT.len()));
    let go = std::fs::read(dir.join("1_GameObject/objects.json")).expect("GameObject objects.json");
    let go: Value = serde_json::from_slice(&go).expect("valid json");
    assert_eq!(go["class"], "GameObject");
    assert_eq!(go["classId"], 1);
    assert_eq!(go["count"], 364);
    assert_eq!(go["objects"].as_array().map(Vec::len), Some(364));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn extract_writes_nodes_and_manifest() {
    let dir = temp_dir("extract");
    let dir_s = dir.to_string_lossy().into_owned();
    let doc = json_of(&["extract", SAMPLE_B, "--out", &dir_s, "--json"]);
    let nodes = doc["nodes"].as_array().expect("nodes");
    assert_eq!(nodes.len(), 3);
    for n in nodes {
        let file = dir.join(n["file"].as_str().expect("file"));
        let len = std::fs::metadata(&file).expect("extracted node").len();
        assert_eq!(Some(len), n["size"].as_u64());
    }
    assert!(dir.join("manifest.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failures_exit_non_zero() {
    assert!(!unity(&["info", "/nonexistent.bundle"]).status.success());
    let junk = temp_dir("junk");
    std::fs::create_dir_all(&junk).expect("mkdir");
    let f = junk.join("bad.bundle");
    std::fs::write(&f, b"UnityFS\0garbage").expect("write");
    let out = unity(&["info", "--json", &f.to_string_lossy()]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "no JSON on stdout when failing");
    let _ = std::fs::remove_dir_all(&junk);
}

#[test]
fn scene_json_parses_and_matches_the_sample() {
    let v = json_of(&["scene", SAMPLE_B, "--json"]);
    assert_eq!(v["nodeCount"], 364);
    assert_eq!(v["rootCount"], 2);
    let hist: Vec<(i64, i64)> = v["depthHistogram"]
        .as_array()
        .expect("histogram")
        .iter()
        .map(|p| (p[0].as_i64().expect("depth"), p[1].as_i64().expect("count")))
        .collect();
    assert_eq!(hist.len(), 14);
    assert_eq!(hist[0], (0, 2));
    assert_eq!(hist[13], (13, 5));
    let root = &v["roots"][0];
    assert!(root["name"].is_string());
    assert_eq!(root["localPosition"].as_array().map(Vec::len), Some(3));
    assert_eq!(root["localRotation"].as_array().map(Vec::len), Some(4));
    assert_eq!(root["worldPosition"].as_array().map(Vec::len), Some(3));
}

#[test]
fn textures_writes_one_png_per_texture() {
    let dir = temp_dir("textures");
    let v = json_of(&[
        "textures",
        SAMPLE_B,
        "--out",
        dir.to_str().expect("utf8"),
        "--json",
    ]);
    assert_eq!(v["textureCount"], 141);
    assert_eq!(v["written"], 141);
    let pngs = std::fs::read_dir(&dir)
        .expect("out dir")
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
        .count();
    assert_eq!(pngs, 141);
    assert!(dir.join("manifest.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn meshes_materials_anims_avatar_emit_json() {
    let dir = temp_dir("meshes");
    let v = json_of(&[
        "meshes",
        SAMPLE_B,
        "--out",
        dir.to_str().expect("utf8"),
        "--obj",
        "--json",
    ]);
    assert_eq!(v["meshCount"], 15);
    assert_eq!(v["failed"], 0);
    let obj = std::fs::read_dir(&dir)
        .expect("out dir")
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "obj"))
        .count();
    assert_eq!(obj, 15);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        json_of(&["materials", SAMPLE_B, "--json"])["materialCount"],
        15
    );
    assert_eq!(json_of(&["anims", SAMPLE_B, "--json"])["clipCount"], 595);
    let a = json_of(&["avatar", SAMPLE_B, "--json"]);
    assert_eq!(a["avatars"][0]["humanBoneCount"], 53);
    assert_eq!(a["avatars"][0]["resolvedHumanBones"], 53);
}

#[test]
fn yaml_writes_and_checks_every_object() {
    let dir = temp_dir("yaml");
    let doc = json_of(&[
        "yaml",
        "--json",
        "--check",
        "--out",
        dir.to_str().expect("utf-8 path"),
        SAMPLE_B,
    ]);
    assert_eq!(doc["objects"], 3330);
    assert_eq!(doc["failures"], 0);
    let assets = doc["assets"].as_array().expect("assets");
    assert!(assets
        .iter()
        .all(|a| a["byteIdentical"] == true && a["valIdentical"] == true));
    assert!(dir.join("manifest.json").exists());
    let go = assets
        .iter()
        .find(|a| a["classId"] == 1)
        .expect("a GameObject");
    let file = dir.join(go["file"].as_str().expect("file name"));
    let parsed = json_of(&["yaml-parse", "--json", file.to_str().expect("utf-8 path")]);
    assert_eq!(parsed["byteIdentical"], true);
    assert_eq!(parsed["documents"][0]["type"], "GameObject");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn package_read_and_unpack_agree_with_package() {
    if !std::path::Path::new(SAMPLE_B).is_file() {
        return;
    }
    let dir = temp_dir("package");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("b.unitypackage");
    let file_s = file.to_str().unwrap();
    let assets = dir.join("project");
    let manifest = json_of(&[
        "package",
        SAMPLE_B,
        "--out",
        file_s,
        "--assets-dir",
        assets.to_str().unwrap(),
        "--json",
    ]);
    let entries = manifest["archive"]["entries"].as_u64().unwrap();
    assert_eq!(manifest["totals"]["assets"].as_u64(), Some(entries));
    assert!(assets.join("Assets/sample_b").is_dir());
    let read = json_of(&["package-read", file_s, "--json"]);
    assert_eq!(read["entries"].as_array().unwrap().len() as u64, entries);
    assert!(read["problems"].as_array().unwrap().is_empty());
    let out = dir.join("unpacked");
    let r = unity(&["package-unpack", file_s, "--out", out.to_str().unwrap()]);
    assert!(r.status.success());
    assert_eq!(std::fs::read_dir(&out).unwrap().count() as u64, entries);
    let _ = std::fs::remove_dir_all(&dir);
}
