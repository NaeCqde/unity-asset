//! Decides the asset set: which bundle objects become which package asset, with GUIDs,
//! pathnames and the table every `PPtr` is rewritten with.

use crate::names::{derive_guid, PathAllocator};
use crate::prefab::{self, GAME_OBJECT, RECT_TRANSFORM, TRANSFORM};
use crate::report::Rejected;
use crate::texture;
use std::collections::{BTreeMap, BTreeSet};
use unity_io::class_ids::class_name;
use unity_io::Val;
use unity_model::{Object, Resolver};
use unity_package::{Guid, TextureImport};

/// What an asset holds.
pub enum Kind {
    /// A `.prefab`: many documents, ids are the bundle path ids.
    Prefab,
    /// A single-object YAML asset whose main object has this local file id.
    Native {
        /// `mainObjectFileID` of the meta and `&id` of the document.
        main_id: i64,
    },
    /// A `.png` with its importer settings.
    Texture {
        /// The PNG file.
        png: Vec<u8>,
        /// The importer settings.
        import: Box<TextureImport>,
    },
}

/// One planned asset.
pub struct Item {
    /// What it holds.
    pub kind: Kind,
    /// Display class (`Prefab`, `Material`, ...), also the pathname folder.
    pub class: String,
    /// Class id of the main object (`1` for prefabs).
    pub class_id: i32,
    /// File extension without the dot.
    pub ext: &'static str,
    /// GUID.
    pub guid: Guid,
    /// `Assets/...` pathname.
    pub pathname: String,
    /// Bundle objects stored in it, in document order.
    pub members: Vec<(usize, i64)>,
    /// Remark about reduced fidelity.
    pub note: Option<&'static str>,
}

/// Where a bundle object ended up.
#[derive(Clone, Copy, Debug)]
pub struct Owner {
    /// Index into [`Plan::items`].
    pub item: usize,
    /// Local file id inside the asset.
    pub local_id: i64,
    /// `type:` of a reference from outside: 2 asset, 3 imported file.
    pub kind: i64,
}

/// The whole plan.
#[derive(Default)]
pub struct Plan {
    /// Assets in a stable order: prefabs first, then the rest in object-table order.
    pub items: Vec<Item>,
    /// `(file, path id)` → owner.
    pub owner: BTreeMap<(usize, i64), Owner>,
    /// Objects that are not exported.
    pub rejected: BTreeMap<(usize, i64), Rejected>,
    /// Folder pathnames to create, sorted.
    pub folders: BTreeSet<String>,
}

struct Native {
    ext: &'static str,
    main_id: i64,
    note: Option<&'static str>,
}

const RUNTIME: &str = "bundle (runtime) form: Unity's editor-only fields are absent";

fn native(class_id: i32) -> Option<Native> {
    let (ext, main_id, note) = match class_id {
        21 => ("mat", 2_100_000, None),
        43 => ("asset", 4_300_000, None),
        74 => (
            "anim",
            7_400_000,
            Some(
                "clip data is in the streamed runtime form (m_Clip); editor curve lists are empty",
            ),
        ),
        90 => ("asset", 9_000_000, None),
        91 => ("controller", 9_100_000, Some(RUNTIME)),
        319 => ("mask", 31_900_000, None),
        _ => return None,
    };
    Some(Native { ext, main_id, note })
}

fn skip_reason(class_id: i32) -> Option<&'static str> {
    Some(match class_id {
        48 => "compiled shader: not representable as .shader; referenced through --shader-map",
        115 => "MonoScript: scripts are referenced through --script-map, not exported",
        83 => "AudioClip: streamed audio is not converted to a Unity asset",
        142 => "AssetBundle manifest: no Unity asset counterpart",
        _ => return None,
    })
}

impl Plan {
    fn reject(&mut self, o: &Object<'_>, reason: impl Into<String>) {
        self.rejected.insert(
            (o.file_index, o.path_id()),
            Rejected {
                class_id: o.class_id(),
                class: o.class_name(),
                path_id: o.path_id(),
                name: o.name().unwrap_or_default(),
                reason: reason.into(),
            },
        );
    }

    /// Plan the export of every object of the bundle.
    pub fn build(resolver: &Resolver<'_>, bundle_name: &str) -> Plan {
        let mut plan = Plan::default();
        let mut names = PathAllocator::default();
        let base = format!("Assets/{}", crate::names::sanitize(bundle_name));
        let mut seen = BTreeSet::new();
        // 1. prefabs from the roots
        for (fi, file) in resolver.bundle().files().iter().enumerate() {
            for e in file.objects() {
                let Some(root) = resolver.find(fi, e.path_id) else {
                    continue;
                };
                if prefab::is_root(&root) {
                    plan.add_prefab(resolver, root, &mut seen, &mut names, &base, bundle_name);
                }
            }
        }
        // 2. everything else in table order
        for (fi, file) in resolver.bundle().files().iter().enumerate() {
            for e in file.objects() {
                let Some(o) = resolver.find(fi, e.path_id) else {
                    continue;
                };
                if plan.owner.contains_key(&(fi, e.path_id))
                    || plan.rejected.contains_key(&(fi, e.path_id))
                {
                    continue;
                }
                plan.add_other(resolver, &o, &mut names, &base, bundle_name);
            }
        }
        plan.folders.extend(
            plan.items
                .iter()
                .filter_map(|i| i.pathname.rsplit_once('/').map(|p| p.0.to_owned())),
        );
        plan.folders.insert(base);
        plan
    }

    fn push(&mut self, item: Item, ids: &[(usize, i64, i64)], kind: i64) {
        let n = self.items.len();
        for &(f, p, local_id) in ids {
            self.owner.insert(
                (f, p),
                Owner {
                    item: n,
                    local_id,
                    kind,
                },
            );
        }
        self.items.push(item);
    }

    fn add_prefab(
        &mut self,
        resolver: &Resolver<'_>,
        root: Object<'_>,
        seen: &mut BTreeSet<(usize, i64)>,
        names: &mut PathAllocator,
        base: &str,
        bundle_name: &str,
    ) {
        if seen.contains(&(root.file_index, root.path_id())) {
            return;
        }
        let m = match prefab::collect(resolver, root, seen) {
            Ok(m) => m,
            Err(e) => return self.reject(&root, format!("prefab root unreadable: {e:#}")),
        };
        for (o, why) in &m.skipped {
            self.reject(o, why.clone());
        }
        let (readable, broken): (Vec<_>, Vec<_>) = m.objects.iter().partition(|o| o.read().is_ok());
        for o in broken {
            self.reject(o, "object does not parse with its type tree");
        }
        let members: Vec<(usize, i64)> = readable
            .iter()
            .map(|o| (o.file_index, o.path_id()))
            .collect();
        let ids: Vec<(usize, i64, i64)> = members.iter().map(|&(f, p)| (f, p, p)).collect();
        let item = Item {
            kind: Kind::Prefab,
            class: "Prefab".into(),
            class_id: GAME_OBJECT,
            ext: "prefab",
            guid: derive_guid(bundle_name, "Prefab", &root.path_id().to_string()),
            pathname: names.alloc(&format!("{base}/Prefab"), &m.name, root.path_id(), "prefab"),
            members,
            note: None,
        };
        self.push(item, &ids, 2);
    }

    fn add_other(
        &mut self,
        resolver: &Resolver<'_>,
        o: &Object<'_>,
        names: &mut PathAllocator,
        base: &str,
        bundle_name: &str,
    ) {
        let id = o.path_id();
        let class = o.class_name();
        let (kind, ext, class_id, note, local, ty) = if o.class_id() == 28 {
            match texture::build(resolver, o) {
                Ok(t) => (
                    Kind::Texture {
                        png: t.png,
                        import: Box::new(t.import),
                    },
                    "png",
                    28,
                    None,
                    2_800_000,
                    3,
                ),
                Err(e) => return self.reject(o, format!("texture not exported: {e:#}")),
            }
        } else if let Some(n) = native(o.class_id()) {
            (
                Kind::Native { main_id: n.main_id },
                n.ext,
                o.class_id(),
                n.note,
                n.main_id,
                2,
            )
        } else if o.class_id() == 114 && self.is_standalone_script(o) {
            (
                Kind::Native {
                    main_id: 11_400_000,
                },
                "asset",
                114,
                None,
                11_400_000,
                2,
            )
        } else {
            let why = match skip_reason(o.class_id()) {
                Some(w) => w.to_owned(),
                None if class_name(o.class_id()).is_none() => {
                    format!("unknown class id {}", o.class_id())
                }
                None if matches!(o.class_id(), GAME_OBJECT | TRANSFORM | RECT_TRANSFORM) => {
                    "not reachable from a root Transform".to_owned()
                }
                None => "component outside any exported prefab".to_owned(),
            };
            return self.reject(o, why);
        };
        let name = o.name().unwrap_or_default();
        let item = Item {
            kind,
            class: class.clone(),
            class_id,
            ext,
            guid: derive_guid(bundle_name, &class, &id.to_string()),
            pathname: names.alloc(&format!("{base}/{class}"), &name, id, ext),
            members: vec![(o.file_index, id)],
            note,
        };
        self.push(item, &[(o.file_index, id, local)], ty);
    }

    /// A MonoBehaviour without a GameObject is a ScriptableObject asset.
    fn is_standalone_script(&self, o: &Object<'_>) -> bool {
        o.read()
            .ok()
            .and_then(|v| v.get("m_GameObject").and_then(Val::pptr))
            .is_some_and(|(_, p)| p == 0)
    }
}
