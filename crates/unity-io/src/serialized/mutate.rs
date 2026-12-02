//! Header and type-table mutation of a [`SerializedFile`], the building blocks of version
//! retargeting. Object bodies are not touched here: decode them with the old type trees
//! first, swap the trees, then re-encode through [`super::ObjectMut::set_val`].

use super::SerializedFile;
use crate::reader::Reader;
use crate::typetree::TypeTree;
use anyhow::{bail, Result};

/// SerializedFile versions the writer lays out (header of 20 or 48 bytes, no blob magic).
const WRITABLE_VERSIONS: std::ops::RangeInclusive<i32> = 17..=22;

impl SerializedFile {
    /// Change the SerializedFile format version written into the header.
    ///
    /// Only the layout switches (header size, 32/64-bit object offsets) follow from this;
    /// the caller is responsible for the contents matching the new version.
    pub fn set_version(&mut self, version: i32) -> Result<()> {
        if !WRITABLE_VERSIONS.contains(&version) || !WRITABLE_VERSIONS.contains(&self.version) {
            bail!(
                "cannot change SerializedFile version {} to {version}: supported range is {}..={}",
                self.version,
                WRITABLE_VERSIONS.start(),
                WRITABLE_VERSIONS.end()
            );
        }
        // The declared metadata size trails the span it covers by eight bytes in every
        // format-7 file Unity 2019.4 wrote, and by nothing in format 8. A file whose
        // version changes takes the target version's convention.
        self.metadata_skew = if version >= 22 { 0 } else { 8 };
        self.version = version;
        Ok(())
    }

    /// Change the engine version string stored in the metadata (e.g. `2019.4.31f1`).
    pub fn set_unity_version(&mut self, unity_version: &str) {
        self.unity_version = unity_version.to_owned();
    }

    /// Replace the type tree and type hash of every non-script type with `class_id`.
    ///
    /// `blob` is a type-tree blob exactly as stored in a SerializedFile of the current
    /// version. Returns the number of types replaced (0 if the file has no such type).
    pub fn replace_type_tree(
        &mut self,
        class_id: i32,
        type_hash: [u8; 16],
        blob: &[u8],
    ) -> Result<usize> {
        if !self.enable_type_tree {
            bail!("the file has no type trees to replace");
        }
        let tree = TypeTree::parse_blob(&mut Reader::new(blob), self.version)?;
        let mut replaced = 0;
        for t in self
            .types
            .iter_mut()
            .filter(|t| t.class_id == class_id && t.script_id.is_none())
        {
            t.tree = Some(tree.clone());
            t.tree_bytes = blob.to_vec();
            t.old_type_hash = type_hash;
            replaced += 1;
        }
        Ok(replaced)
    }
}
