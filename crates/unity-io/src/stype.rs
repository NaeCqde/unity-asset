//! The type table of a SerializedFile: one [`SerializedType`] per distinct object type.

use crate::reader::Reader;
use crate::typetree::TypeTree;
use crate::writer::Writer;
use anyhow::{bail, Context, Result};

/// One entry of the SerializedFile type table.
#[derive(Clone, Debug)]
pub struct SerializedType {
    /// Unity class id (`114` is `MonoBehaviour`, and there is one entry per script type).
    pub class_id: i32,
    /// `true` when Unity stripped the type's code.
    pub is_stripped: bool,
    /// Index into the file's script table for `MonoBehaviour` types, or -1.
    pub script_type_index: i16,
    /// `m_ScriptID` of a script type (`MonoBehaviour` and managed-reference types).
    pub script_id: Option<[u8; 16]>,
    /// Hash of the type's layout (`m_OldTypeHash`).
    pub old_type_hash: [u8; 16],
    /// The type tree, when the file was built with type trees and this entry has one.
    pub tree: Option<TypeTree>,
    /// The type tree exactly as stored (the blob, from its first byte to its last). The
    /// writer emits these bytes verbatim; it never regenerates a tree from [`Self::tree`].
    pub tree_bytes: Vec<u8>,
    /// Content hash stored before the tree blob (SerializedFile version 23+), else zeros.
    pub tree_hash: [u8; 16],
    /// Class ids this type depends on (version 21+, non-reference types only).
    pub type_dependencies: Vec<i32>,
    /// Managed class name (reference types only).
    pub class_name: String,
    /// Managed namespace (reference types only).
    pub namespace: String,
    /// Managed assembly (reference types only).
    pub assembly: String,
}

/// Read one type-table entry; `is_ref_type` selects the managed-reference layout.
pub(crate) fn parse_type(
    r: &mut Reader,
    version: i32,
    enable_type_tree: bool,
    is_ref_type: bool,
) -> Result<SerializedType> {
    let class_id = r.i32()?;
    let is_stripped = if version >= 16 { r.bool()? } else { false };
    let script_type_index = if version >= 17 { r.i16()? } else { -1 };
    let script_id = if (is_ref_type && script_type_index >= 0) || class_id == 114 {
        let mut h = [0u8; 16];
        h.copy_from_slice(r.take(16)?);
        Some(h)
    } else {
        None
    };
    let mut old_type_hash = [0u8; 16];
    old_type_hash.copy_from_slice(r.take(16)?);
    let mut tree = None;
    let mut tree_bytes = Vec::new();
    let mut tree_hash = [0u8; 16];
    if enable_type_tree {
        if version >= 23 {
            tree_hash.copy_from_slice(r.take(16)?);
            let serialized_size = r.i32()?;
            if serialized_size > 0 {
                let start = r.pos();
                tree = Some(TypeTree::parse_blob(r, version)?);
                tree_bytes = blob_bytes(r, start)?;
            }
        } else {
            let start = r.pos();
            tree = Some(TypeTree::parse_blob(r, version)?);
            tree_bytes = blob_bytes(r, start)?;
        }
    }
    let mut type_dependencies = Vec::new();
    let (mut class_name, mut namespace, mut assembly) =
        (String::new(), String::new(), String::new());
    if version >= 21 {
        if is_ref_type {
            class_name = r.cstr()?;
            namespace = r.cstr()?;
            assembly = r.cstr()?;
        } else {
            let n = r.count()?;
            for _ in 0..n {
                type_dependencies.push(r.i32()?);
            }
        }
    }
    Ok(SerializedType {
        class_id,
        is_stripped,
        script_type_index,
        script_id,
        old_type_hash,
        tree,
        tree_bytes,
        tree_hash,
        type_dependencies,
        class_name,
        namespace,
        assembly,
    })
}

fn blob_bytes(r: &Reader, start: usize) -> Result<Vec<u8>> {
    Ok(r.slice(start, r.pos())
        .context("type-tree blob outside the buffer")?
        .to_vec())
}

/// Write one type-table entry (the inverse of [`parse_type`]); the type tree is emitted
/// from [`SerializedType::tree_bytes`] as stored.
pub(crate) fn write_type(
    w: &mut Writer,
    t: &SerializedType,
    version: i32,
    enable_type_tree: bool,
    is_ref_type: bool,
) -> Result<()> {
    w.i32(t.class_id);
    if version >= 16 {
        w.bool(t.is_stripped);
    }
    if version >= 17 {
        w.i16(t.script_type_index);
    }
    if (is_ref_type && t.script_type_index >= 0) || t.class_id == 114 {
        w.bytes(&t.script_id.unwrap_or([0; 16]));
    }
    w.bytes(&t.old_type_hash);
    if enable_type_tree {
        if t.tree.is_some() && t.tree_bytes.is_empty() {
            bail!("type {} has a tree but no stored tree bytes", t.class_id);
        }
        if version >= 23 {
            w.bytes(&t.tree_hash);
            w.count(t.tree_bytes.len())?;
        }
        w.bytes(&t.tree_bytes);
    }
    if version >= 21 {
        if is_ref_type {
            w.cstr(&t.class_name);
            w.cstr(&t.namespace);
            w.cstr(&t.assembly);
        } else {
            w.count(t.type_dependencies.len())?;
            for d in &t.type_dependencies {
                w.i32(*d);
            }
        }
    }
    Ok(())
}
