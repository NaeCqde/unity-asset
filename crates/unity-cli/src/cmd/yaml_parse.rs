//! `unity yaml-parse`: inspect a Unity text asset.

use crate::output::print_json;
use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::path::Path;
use unity_yaml::{Node, UnityDocument};

fn node_json(n: &Node) -> Value {
    match n {
        Node::Null => Value::Null,
        Node::Bool(b) => json!(b),
        Node::Int(num) | Node::Float(num) => num
            .as_i64()
            .map(Value::from)
            .or_else(|| {
                num.as_f64()
                    .and_then(|f| serde_json::Number::from_f64(f).map(Value::Number))
            })
            .unwrap_or_else(|| json!(num.text())),
        Node::Str(t) => json!(t.value()),
        Node::Seq(s) | Node::FlowSeq(s) => Value::Array(s.iter().map(node_json).collect()),
        Node::Map(m) | Node::Flow(m) => {
            let mut o = Map::new();
            for (k, v) in m {
                o.insert(k.clone(), node_json(v));
            }
            Value::Object(o)
        }
    }
}

fn doc_json(d: &UnityDocument, fields: bool) -> Value {
    let mut v = json!({
        "classId": d.class_id,
        "fileId": d.file_id,
        "type": d.r#type,
        "stripped": d.stripped,
        "fields": d.body.as_map().map_or(0, |m| m.len()),
    });
    if fields {
        v["body"] = node_json(&d.body);
    }
    v
}

/// Run `unity yaml-parse`.
pub fn run(path: &Path, json: bool) -> Result<()> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let docs = unity_yaml::parse(&text).with_context(|| path.display().to_string())?;
    let identical = unity_yaml::to_string(&docs) == text;
    if json {
        let list: Vec<Value> = docs.iter().map(|d| doc_json(d, true)).collect();
        print_json(&json!({
            "file": path.display().to_string(),
            "documents": list,
            "byteIdentical": identical,
        }))
    } else {
        println!(
            "{}: {} document(s), byte-identical re-emit: {identical}",
            path.display(),
            docs.len()
        );
        for d in &docs {
            let stripped = if d.stripped { " stripped" } else { "" };
            println!(
                "  !u!{:<5} &{:<22} {:<28} {} field(s){stripped}",
                d.class_id,
                d.file_id,
                d.r#type,
                d.body.as_map().map_or(0, |m| m.len())
            );
        }
        Ok(())
    }
}
