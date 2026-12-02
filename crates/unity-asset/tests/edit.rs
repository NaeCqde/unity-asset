//! Editing one field of one document of a Unity-written file.
//!
//! `split()` keeps each document's original chunk, so re-emitting a file after editing one
//! document has to give back every other document byte for byte, and the edited one has to
//! differ in exactly the line that was set.

use std::path::{Path, PathBuf};
use unity_asset::{node_get, node_set, FieldPath, TextAsset};
use unity_yaml::Node;

/// The first GameObject of `2022/fixture_prefab.prefab`.
const GAME_OBJECT: i64 = 564584836897337511;

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(rel)
}

/// `text` cut into the chunks `split()` works with: one per `--- !u!` marker.
fn chunks(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        if out.is_empty() || line.starts_with("--- ") {
            out.push(String::new());
        }
        if let Some(last) = out.last_mut() {
            last.push_str(line);
            last.push('\n');
        }
    }
    out
}

#[test]
fn setting_one_name_changes_only_that_line() {
    let path = data("2022/fixture_prefab.prefab");
    let before = std::fs::read_to_string(&path).expect("read fixture");
    let mut asset = TextAsset::from_text(&before).expect("parse fixture");
    let at = asset
        .documents()
        .iter()
        .position(|d| d.file_id() == GAME_OBJECT)
        .expect("the first GameObject");
    assert_eq!(asset.documents()[at].type_name(), "GameObject");
    let field = FieldPath::parse("m_Name").expect("a field path");
    let mut doc = asset.documents()[at].to_document();
    let current = node_get(&doc.body, &field).expect("m_Name in the text");
    assert_eq!(unity_yaml::node_to_string(current, 0).trim(), "empty_a");
    assert!(node_set(&mut doc.body, &field, Node::str("edited")));
    asset.documents_mut()[at].set_document(doc);
    let after = asset.to_text();

    let (old, new) = (chunks(&before), chunks(&after));
    assert_eq!(old.len(), new.len());
    assert_eq!(new.len(), 16, "15 documents plus the directive preamble");
    let mut changed: Vec<usize> = Vec::new();
    for (i, (a, b)) in old.iter().zip(&new).enumerate() {
        if a != b {
            changed.push(i);
        }
    }
    assert_eq!(changed, [1], "only the first GameObject's chunk may change");
    assert!(new[1].starts_with("--- !u!1 &564584836897337511\n"));
    let (a, b): (Vec<&str>, Vec<&str>) = (old[1].lines().collect(), new[1].lines().collect());
    assert_eq!(a.len(), b.len());
    let lines: Vec<usize> = a
        .iter()
        .zip(&b)
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(lines.len(), 1, "one line changed, not {lines:?}");
    assert_eq!(b[lines[0]], "  m_Name: edited");
    // The value is what a reader sees, and the original file is untouched on disk.
    assert_eq!(
        asset.documents()[at].val().get("m_Name"),
        Some(&unity_io::Val::Str("edited".to_owned()))
    );
    assert_eq!(std::fs::read_to_string(&path).expect("read"), before);
}

#[test]
fn a_set_struct_keeps_the_flow_spelling() {
    let path = data("2022/fixture_prefab.prefab");
    let before = std::fs::read_to_string(&path).expect("read fixture");
    let mut asset = TextAsset::from_text(&before).expect("parse fixture");
    let at = asset
        .documents()
        .iter()
        .position(|d| d.file_id() == 8962456486344264816)
        .expect("the SkinnedMeshRenderer");
    let field = FieldPath::parse("m_Materials").expect("a field path");
    let mut doc = asset.documents()[at].to_document();
    let empty = unity_yaml::parse(&format!("{}--- !u!1 &1\nType: []\n", unity_yaml::HEADER))
        .expect("parse a flow sequence")
        .remove(0)
        .body;
    assert!(node_set(&mut doc.body, &field, empty));
    asset.documents_mut()[at].set_document(doc);
    let after = asset.to_text();
    assert!(after.contains("\n  m_Materials: []\n"), "flow form kept");
    assert_eq!(
        asset.documents()[at].val().get("m_Materials"),
        Some(&unity_io::Val::Arr(Vec::new()))
    );
}
