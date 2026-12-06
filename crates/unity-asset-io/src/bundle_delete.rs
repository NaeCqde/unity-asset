//! Deleting objects from a bundle.
//!
//! A deleted object's body is dropped and its row leaves the object table, so every reference to
//! it has to go first: [`Bundle::delete_objects`] walks every parsed object, nulls the `PPtr`
//! fields that point at a deleted object, and only then removes the rows. Resources (`.resS`)
//! are left as they are — their bytes are shared by offsets, and trimming them is a separate job.

use crate::bundle::Bundle;
use crate::value::Val;
use anyhow::Result;

/// One object to delete: the file index (into [`Bundle::files`]) and the path id.
pub type Target = (usize, i64);

impl Bundle {
    /// Delete objects and null every reference to them.
    ///
    /// Returns the number of objects that went. A `PPtr` that names a deleted object becomes the
    /// null reference (`m_FileID = 0`, `m_PathID = 0`), which is what Unity writes for "no
    /// object". Objects that were not deleted keep their bytes: the reference fix-ups rewrite only
    /// the objects that held one.
    pub fn delete_objects(&mut self, targets: &[Target]) -> Result<usize> {
        if targets.is_empty() {
            return Ok(0);
        }
        let files = self.files().len();
        let mut replaced = Vec::new();
        for file in 0..files {
            let Some(serialized) = self.files().get(file) else {
                continue;
            };
            for object in serialized.objects() {
                let path_id = object.path_id;
                let value = match serialized.read_object(object) {
                    Ok(value) => value,
                    // An object the type tree cannot read cannot hold a reference we can see.
                    Err(_) => continue,
                };
                let mut value = value;
                if null_references(&mut value, targets) {
                    replaced.push((file, path_id, value));
                }
            }
        }
        for (file, path_id, value) in replaced {
            let Some(serialized) = self.file_mut(file) else {
                continue;
            };
            let Some(mut object) = serialized.object_mut(path_id) else {
                continue;
            };
            object.set_val(&value)?;
        }
        Ok(remove_rows(self, targets))
    }
}

/// Null every `PPtr` inside `value` that names one of `targets`. Returns whether it changed one.
fn null_references(value: &mut Val, targets: &[Target]) -> bool {
    match value {
        Val::Obj(fields) => {
            let is_target = reference_of(fields).is_some_and(|r| targets.contains(&r));
            if is_target {
                for (name, field) in fields.iter_mut() {
                    match name.as_str() {
                        "m_FileID" => *field = Val::Int(0),
                        "m_PathID" => *field = Val::Int(0),
                        _ => {}
                    }
                }
                return true;
            }
            let mut changed = false;
            for (_, field) in fields.iter_mut() {
                changed |= null_references(field, targets);
            }
            changed
        }
        Val::Arr(items) => {
            let mut changed = false;
            for item in items.iter_mut() {
                changed |= null_references(item, targets);
            }
            changed
        }
        _ => false,
    }
}

/// The `(file, path_id)` of a `PPtr`, when `fields` is one.
fn reference_of(fields: &[(String, Val)]) -> Option<(usize, i64)> {
    let mut file = None;
    let mut path_id = None;
    for (name, value) in fields {
        match name.as_str() {
            "m_FileID" => file = as_int(value),
            "m_PathID" => path_id = as_int(value),
            _ => {}
        }
    }
    let (file, path_id) = (file?, path_id?);
    let file = usize::try_from(file).ok()?;
    Some((file, path_id))
}

/// The integer a `Val` holds, if it holds one.
fn as_int(value: &Val) -> Option<i64> {
    match value {
        Val::Int(v) => Some(*v),
        Val::UInt(v) => i64::try_from(*v).ok(),
        _ => None,
    }
}

/// Drop the rows of the deleted objects.
fn remove_rows(bundle: &mut Bundle, targets: &[Target]) -> usize {
    let mut removed = 0;
    for (file, _) in targets {
        let path_ids: Vec<i64> = targets
            .iter()
            .filter(|(index, _)| index == file)
            .map(|(_, path_id)| *path_id)
            .collect();
        if let Some(serialized) = bundle.file_mut(*file) {
            removed += serialized.remove(&path_ids);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `PPtr` that names `(file, path_id)`.
    fn pptr(file: i64, path_id: i64) -> Val {
        Val::Obj(vec![
            ("m_FileID".to_string(), Val::Int(file)),
            ("m_PathID".to_string(), Val::Int(path_id)),
        ])
    }

    fn field<'a>(value: &'a Val, name: &'a str) -> Option<&'a Val> {
        match value {
            Val::Obj(fields) => fields.iter().find(|(key, _)| key == name).map(|(_, v)| v),
            _ => None,
        }
    }

    #[test]
    fn a_reference_to_a_deleted_object_becomes_null() {
        let mut value = Val::Obj(vec![("m_Script".to_string(), pptr(1, 42))]);
        let changed = null_references(&mut value, &[(1, 42)]);

        assert!(changed);
        let reference = field(&value, "m_Script").expect("m_Script");
        assert_eq!(field(reference, "m_FileID"), Some(&Val::Int(0)));
        assert_eq!(field(reference, "m_PathID"), Some(&Val::Int(0)));
    }

    #[test]
    fn a_reference_to_another_object_is_left_alone() {
        let mut value = Val::Obj(vec![("m_Script".to_string(), pptr(1, 7))]);
        let changed = null_references(&mut value, &[(1, 42)]);

        assert!(!changed);
        let reference = field(&value, "m_Script").expect("m_Script");
        assert_eq!(field(reference, "m_FileID"), Some(&Val::Int(1)));
        assert_eq!(field(reference, "m_PathID"), Some(&Val::Int(7)));
    }

    /// The same path id in another file is a different object.
    #[test]
    fn the_file_index_is_part_of_the_name() {
        let mut value = Val::Obj(vec![("m_Script".to_string(), pptr(0, 42))]);
        let changed = null_references(&mut value, &[(1, 42)]);

        assert!(!changed);
        let reference = field(&value, "m_Script").expect("m_Script");
        assert_eq!(field(reference, "m_PathID"), Some(&Val::Int(42)));
    }

    #[test]
    fn references_inside_arrays_are_found() {
        let mut value = Val::Obj(vec![
            ("m_Name".to_string(), Val::Str("x".to_string())),
            (
                "m_Children".to_string(),
                Val::Arr(vec![pptr(2, 5), pptr(2, 9)]),
            ),
        ]);
        let changed = null_references(&mut value, &[(2, 9)]);

        assert!(changed);
        let Val::Arr(items) = field(&value, "m_Children").expect("m_Children") else {
            panic!("m_Children is not an array");
        };
        assert_eq!(field(&items[0], "m_PathID"), Some(&Val::Int(5)));
        assert_eq!(field(&items[1], "m_PathID"), Some(&Val::Int(0)));
    }

    #[test]
    fn an_unsigned_path_id_names_the_same_object() {
        let mut value = Val::Obj(vec![(
            "m_Script".to_string(),
            Val::Obj(vec![
                ("m_FileID".to_string(), Val::UInt(3)),
                ("m_PathID".to_string(), Val::UInt(11)),
            ]),
        )]);
        let changed = null_references(&mut value, &[(3, 11)]);

        assert!(changed);
    }

    #[test]
    fn an_object_without_both_ids_is_not_a_reference() {
        let fields = vec![("m_FileID".to_string(), Val::Int(1))];
        assert_eq!(reference_of(&fields), None);

        let fields = vec![
            ("m_FileID".to_string(), Val::Int(-1)),
            ("m_PathID".to_string(), Val::Int(4)),
        ];
        assert_eq!(reference_of(&fields), None);
    }
}
