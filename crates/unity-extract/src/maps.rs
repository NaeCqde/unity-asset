//! Optional lookup tables given on the command line: which GUID a compiled shader or a
//! script should be wired to.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use unity_package::Guid;

use crate::link::{SCRIPT_FILE_ID as ScriptFileId, SHADER_FILE_ID as ShaderFileId};

/// A reference target in another asset of the Unity project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetRef {
    /// The asset's GUID.
    pub guid: Guid,
    /// The local file id inside that asset (`4800000` for a `.shader`, `11500000` for a script).
    pub file_id: i64,
}

/// Name → reference table. JSON form: `{"Name": "<guid>"}` or
/// `{"Name": {"guid": "<guid>", "fileID": 4800000}}`.
#[derive(Clone, Debug, Default)]
pub struct RefMap {
    entries: BTreeMap<String, AssetRef>,
}

impl RefMap {
    /// Parse the JSON text; `default_file_id` is used for plain-string entries.
    pub fn from_json(text: &str, default_file_id: i64) -> Result<RefMap> {
        let doc: Value = serde_json::from_str(text).context("the map is not valid JSON")?;
        let Value::Object(obj) = doc else {
            bail!("the map must be a JSON object");
        };
        let mut entries = BTreeMap::new();
        for (name, v) in obj {
            let (guid, file_id) = match &v {
                Value::String(g) => (g.as_str(), default_file_id),
                Value::Object(o) => (
                    o.get("guid")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow!("`{name}`: missing \"guid\""))?,
                    o.get("fileID")
                        .and_then(Value::as_i64)
                        .unwrap_or(default_file_id),
                ),
                _ => bail!("`{name}`: expected a guid string or an object"),
            };
            let guid = Guid::parse(guid).with_context(|| format!("`{name}`"))?;
            entries.insert(name, AssetRef { guid, file_id });
        }
        Ok(RefMap { entries })
    }

    /// Read a JSON map file.
    pub async fn from_file(path: &std::path::Path, default_file_id: i64) -> Result<RefMap> {
        let text = tokio::fs::read_to_string(path)
            .await
            .with_context(|| format!("reading {}", path.display()))?;
        RefMap::from_json(&text, default_file_id).with_context(|| path.display().to_string())
    }

    /// The entry for `name`.
    pub fn get(&self, name: &str) -> Option<&AssetRef> {
        self.entries.get(name)
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the map has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Add every entry of `other`, replacing entries of the same name.
    pub fn extend(&mut self, other: RefMap) {
        self.entries.extend(other.entries);
    }

    /// The shader table shipped with this crate: names measured from Unity and from the
    /// shader packages the bundles use.
    pub fn bundled_shaders() -> Result<RefMap> {
        RefMap::from_json(include_str!("../data/shader-map.json"), ShaderFileId)
    }

    /// The script table shipped with this crate: VRChat SDK classes measured in Unity.
    pub fn bundled_scripts() -> Result<RefMap> {
        RefMap::from_json(include_str!("../data/script-map.json"), ScriptFileId)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn parses_both_spellings() {
        let m = RefMap::from_json(
            &format!(r#"{{"A": "{G}", "B": {{"guid": "{G}", "fileID": 5}}}}"#),
            4_800_000,
        )
        .unwrap();
        assert_eq!(m.get("A").unwrap().file_id, 4_800_000);
        assert_eq!(m.get("B").unwrap().file_id, 5);
        assert!(m.get("C").is_none());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(RefMap::from_json("[]", 1).is_err());
        assert!(RefMap::from_json(r#"{"A": "nope"}"#, 1).is_err());
        assert!(RefMap::from_json(r#"{"A": 3}"#, 1).is_err());
    }
}
