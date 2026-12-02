//! Editing objects of an opened bundle; [`Bundle::to_bytes`] then rebuilds the container.

use crate::bundle::{Bundle, BundleHeader};
use crate::bundle_write::WriteOptions;
use crate::serialized::SerializedFile;
use crate::value::Val;
use anyhow::{anyhow, Context, Result};
use std::path::Path;

/// What to put into the object.
#[derive(Clone, Debug)]
pub enum Change {
    /// A new field tree, serialized through the object's own type tree.
    Value(Val),
    /// A new raw body (an escape hatch for data the type tree cannot express).
    Bytes(Vec<u8>),
}

/// One object replacement: the SerializedFile (by index in [`Bundle::files`]), the path id
/// and the new content.
#[derive(Clone, Debug)]
pub struct Edit {
    /// Index into [`Bundle::files`].
    pub file: usize,
    /// The object's path id inside that file.
    pub path_id: i64,
    /// The new content.
    pub change: Change,
}

impl Edit {
    /// Replace an object with a new value.
    pub fn value(file: usize, path_id: i64, value: Val) -> Edit {
        Edit {
            file,
            path_id,
            change: Change::Value(value),
        }
    }

    /// Replace an object with raw bytes.
    pub fn bytes(file: usize, path_id: i64, body: Vec<u8>) -> Edit {
        Edit {
            file,
            path_id,
            change: Change::Bytes(body),
        }
    }
}

impl Bundle {
    /// Mutable access to the container header (UnityFS format version, engine strings,
    /// flags), for retargeting. The flags' low six bits are recomputed on write.
    pub fn header_mut(&mut self) -> &mut BundleHeader {
        &mut self.header
    }

    /// Mutable access to one SerializedFile, for surgical edits through
    /// [`SerializedFile::object_mut`].
    pub fn file_mut(&mut self, index: usize) -> Option<&mut SerializedFile> {
        self.files.get_mut(index)
    }

    /// Apply `edits` in memory. All edits are encoded first, so a failure leaves the
    /// bundle unchanged. Later edits of the same object win.
    pub fn edit(&mut self, edits: &[Edit]) -> Result<()> {
        let mut bodies = Vec::with_capacity(edits.len());
        for e in edits {
            let file = self
                .files
                .get(e.file)
                .ok_or_else(|| anyhow!("no SerializedFile with index {}", e.file))?;
            let obj = file
                .object(e.path_id)
                .ok_or_else(|| anyhow!("file {} has no object {}", e.file, e.path_id))?;
            let body = match &e.change {
                Change::Value(v) => file.encode_object(obj.entry(), v)?,
                Change::Bytes(b) => b.clone(),
            };
            bodies.push((e.file, e.path_id, body));
        }
        for (file, path_id, body) in bodies {
            let mut object = self
                .files
                .get_mut(file)
                .and_then(|f| f.object_mut(path_id))
                .ok_or_else(|| anyhow!("object {path_id} vanished"))?;
            object.replace_bytes(body)?;
        }
        Ok(())
    }

    /// Open the bundle at `path`, apply `edits` and write it back to the same path
    /// (through a temporary file next to it, so a failure never truncates the original).
    pub fn edit_path(path: impl AsRef<Path>, edits: &[Edit], options: &WriteOptions) -> Result<()> {
        let path = path.as_ref();
        let mut bundle = Bundle::open(path)?;
        bundle.edit(edits)?;
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".unity-rs-tmp");
        let tmp = std::path::PathBuf::from(tmp);
        bundle.write(&tmp, options)?;
        std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
    }
}
