//! `unity ls`: list objects.

use super::all_objects;
use crate::classes;
use crate::output::print_json;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;
use unity_io::Bundle;

/// Run `unity ls`.
pub fn run(path: &Path, class: Option<&str>, limit: Option<usize>, json: bool) -> Result<()> {
    let bundle = Bundle::open(path)?;
    let wanted = class.map(|c| classes::resolve(&bundle, c)).transpose()?;
    let mut rows: Vec<Value> = Vec::new();
    for (f, o) in all_objects(&bundle) {
        if wanted.is_some_and(|w| w != o.class_id) {
            continue;
        }
        if limit.is_some_and(|l| rows.len() >= l) {
            break;
        }
        rows.push(json!({
            "file": f.node_name(),
            "pathId": o.path_id,
            "classId": o.class_id,
            "class": f.class_name(o.class_id),
            "size": o.byte_size,
            "name": f.object_name(o),
        }));
    }
    if json {
        return print_json(&json!({
            "bundle": path.display().to_string(),
            "count": rows.len(),
            "objects": rows,
        }));
    }
    for r in &rows {
        println!(
            "{:>20} {:>5} {:<24} {:>9}  {}",
            r["pathId"],
            r["classId"],
            r["class"].as_str().unwrap_or(""),
            r["size"],
            r["name"].as_str().unwrap_or("")
        );
    }
    println!("{} objects", rows.len());
    Ok(())
}
