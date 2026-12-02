//! `unity materials`: every Material with its shader, typed properties and textures.

use super::usage::{node_paths, Usage};
use crate::output::print_json;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use unity_io::Bundle;
use unity_model::classes::ids;
use unity_model::classes::material::Material;
use unity_model::export::material::material_json;
use unity_model::scene::Scene;
use unity_model::Resolver;

/// Run `unity materials`.
pub fn run(path: &Path, json: bool) -> Result<()> {
    let bundle = Bundle::open(path)?;
    let resolver = Resolver::new(&bundle);
    let scene = Scene::build(&resolver)?;
    let usage = Usage::build(&resolver, &scene)?;
    let mut entries = Vec::new();
    let mut by_shader: BTreeMap<String, usize> = BTreeMap::new();
    for o in resolver.of_class(ids::MATERIAL) {
        let m: Material = o.typed()?;
        let mut doc = material_json(&resolver, o.file_index, &m)?;
        let shader = doc["shader"].as_str().unwrap_or("<unresolved>").to_owned();
        *by_shader.entry(shader).or_default() += 1;
        if let Value::Object(map) = &mut doc {
            map.insert("pathId".into(), json!(o.path_id()));
            map.insert(
                "usedBy".into(),
                node_paths(&scene, usage.materials.get(&(o.file_index, o.path_id()))),
            );
        }
        entries.push(doc);
    }
    if json {
        return print_json(&json!({
            "materialCount": entries.len(),
            "shaders": by_shader,
            "materials": entries,
        }));
    }
    for e in &entries {
        let textures = e["textures"]
            .as_array()
            .map_or(0, |t| t.iter().filter(|x| x["file"].is_string()).count());
        println!(
            "{}  shader={}  textures={textures}  used by {} node(s)",
            e["name"].as_str().unwrap_or(""),
            e["shader"].as_str().unwrap_or("?"),
            e["usedBy"].as_array().map_or(0, Vec::len)
        );
    }
    println!("# {} materials, {} shaders", entries.len(), by_shader.len());
    Ok(())
}
