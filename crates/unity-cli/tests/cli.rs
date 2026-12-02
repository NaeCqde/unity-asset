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
fn meshes_materials_anims_emit_json() {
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

/// A fixture written by Unity itself, shared with `unity-asset`'s tests.
fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../unity-asset/tests/data")
        .join(name);
    path.to_str().expect("utf-8 path").to_owned()
}

#[test]
fn text_asset_is_read_by_extension() {
    let info = json_of(&["info", "--json", &fixture("2022/fixture_prefab.prefab")]);
    let doc = &info["bundles"][0];
    assert_eq!(doc["textAsset"], true);
    assert_eq!(doc["documentCount"], 15);
    let game_objects = doc["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["classId"] == 1)
        .expect("a GameObject");
    assert_eq!(game_objects["count"], 6);
}

#[test]
fn scene_from_text_has_the_same_hierarchy() {
    let scene = json_of(&[
        "scene",
        "--json",
        &fixture("2022/scene_prefab_instance.unity"),
    ]);
    assert_eq!(scene["nodeCount"], 4);
    assert_eq!(scene["rootCount"], 2);
    assert_eq!(scene["orphanCount"], 0);
    let root = &scene["roots"][0];
    assert_eq!(root["name"], "accept_root");
    let cube = &root["children"][0];
    assert_eq!(cube["name"], "accept_cube");
    assert_eq!(cube["worldPosition"], serde_json::json!([1.5, 2.0, 3.0]));
    let deep = &cube["children"][0];
    assert_eq!(deep["depth"], 2);
    assert_eq!(deep["worldPosition"], serde_json::json!([1.5, 2.25, 3.0]));
}

#[test]
fn material_properties_come_from_text() {
    let mats = json_of(&["materials", "--json", &fixture("2022/mat_standard.mat")]);
    assert_eq!(mats["materialCount"], 1);
    let m = &mats["materials"][0];
    assert_eq!(m["name"], "mat_standard");
    let floats = m["floats"].as_array().unwrap();
    assert!(floats.iter().any(|f| f["property"] == "_Glossiness"));
    let colors = m["colors"].as_array().unwrap();
    assert!(colors.iter().any(|c| c["property"] == "_Color"));
}

#[test]
fn bundle_only_commands_refuse_text_with_a_reason() {
    let out = unity(&["formats", &fixture("2022/fixture_prefab.prefab")]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("is a Unity text asset"), "stderr: {err}");
}

#[test]
fn yaml_parse_reports_the_round_trip_of_a_scene() {
    let parsed = json_of(&[
        "yaml-parse",
        "--json",
        &fixture("2022/scene_prefab_instance.unity"),
    ]);
    assert_eq!(parsed["byteIdentical"], true);
    assert_eq!(parsed["documents"].as_array().unwrap().len(), 18);
    // The emitter wraps this scene's m_Children lists differently; the file is still reproduced.
    assert_eq!(parsed["emitterIdentical"], false);
    assert!(!parsed["emitterDifferences"].as_array().unwrap().is_empty());
}

#[test]
fn yaml_parse_keeps_importer_metadata_verbatim() {
    let parsed = json_of(&[
        "yaml-parse",
        "--json",
        &fixture("2019/mat_standard.mat.meta"),
    ]);
    assert_eq!(parsed["plain"], true);
    assert_eq!(parsed["byteIdentical"], true);
    assert_eq!(parsed["documents"].as_array().unwrap().len(), 0);
}
