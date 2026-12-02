//! Resolving `--class` arguments (an id or a class name) against a bundle.

use anyhow::{bail, Result};
use unity_io::{class_ids, Bundle};

/// Resolve `spec` (`28`, `Texture2D`, case-insensitive) to a class id.
///
/// Names are looked up in Unity's class table first, then in the bundle's own type trees
/// (which also knows names of classes the table lacks).
pub fn resolve(bundle: &Bundle, spec: &str) -> Result<i32> {
    if let Ok(id) = spec.parse::<i32>() {
        return Ok(id);
    }
    let lower = spec.to_ascii_lowercase();
    if let Some(&(id, _)) = class_ids::CLASS_NAMES
        .iter()
        .find(|(_, n)| n.to_ascii_lowercase() == lower)
    {
        return Ok(id);
    }
    for f in bundle.files() {
        for t in f.types() {
            let name = t.tree.as_ref().map_or("", |tree| tree.type_name());
            if name.to_ascii_lowercase() == lower {
                return Ok(t.class_id);
            }
        }
    }
    bail!("unknown class `{spec}` (give a class id such as 28 or a name such as Texture2D)")
}
