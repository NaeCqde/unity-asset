//! Export a UnityFS bundle as a `.unitypackage`.
//!
//! [`export`] plans the asset set ([`plan`]), then writes each asset:
//!
//! * one `.prefab` per root Transform: a document per GameObject and component, ids = the
//!   bundle path ids, intra-prefab references bare `{fileID: n}`;
//! * `.mat`, `.anim`, `.asset` (Mesh, Avatar, ScriptableObject), `.controller`, `.mask`:
//!   one document with Unity's fixed main object id (`2100000`, `7400000`, `4300000`, ...);
//! * `.png` per Texture2D (8-bit RGBA through `unity-textures`) with a `TextureImporter`;
//! * `.ogg`/`.wav`/`.mp3`/`.aac` per AudioClip (the container its streamed data has, byte
//!   for byte) with an `AudioImporter`; `.fsb` is written too but Unity cannot import it;
//! * `.renderTexture` per RenderTexture, with a `NativeFormatImporter`;
//! * `<name>_<face>.png` (six, `+X -X +Y -Y +Z -Z`) plus `<name>.json` per Cubemap: Unity
//!   cannot import a Cubemap from images, so only the pixels and the face order survive;
//! * `Assets/<bundle>` and `Assets/<bundle>/<Class>` folder assets.
//!
//! Every `PPtr` becomes `{fileID, guid, type}` towards the asset the target landed in
//! ([`link`]); what cannot be wired is reported in the [`Report`], never dropped silently.
//! Pathnames are `Assets/<bundle name>/<Class>/<name or path id>.<ext>`; GUIDs are
//! `sha256(bundle name, class, path id)` shaped like v4 GUIDs; both are deterministic.

pub mod audio;
pub mod convert;
pub mod cubemap;
pub mod link;
pub mod maps;
pub mod names;
pub mod plan;
pub mod prefab;
pub mod report;
pub mod shape;
pub mod texture;

use anyhow::{Context, Result};
pub use maps::{AssetRef, RefMap};
use plan::{Item, Kind, Plan};
pub use report::Report;
use unity_io::Bundle;
use unity_model::Resolver;
use unity_package::{AssetEntry, Meta, Package};

/// Settings of one export.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Compiled shader name → the `.shader` asset to reference.
    pub shaders: RefMap,
    /// Script identity (`Assembly:Namespace.Class`, `Namespace.Class` or `Class`) → `.cs` asset.
    pub scripts: RefMap,
}

/// The package and the manifest.
pub struct Exported {
    /// The assets, ready to [`Package::write`].
    pub package: Package,
    /// What was written, rejected and left unwired.
    pub report: Report,
}

/// Export `bundle`; `bundle_name` names the `Assets/<bundle name>` folder and seeds the GUIDs.
pub fn export(bundle: &Bundle, bundle_name: &str, opts: &Options) -> Result<Exported> {
    let resolver = Resolver::new(bundle);
    let plan = Plan::build(&resolver, bundle_name);
    let mut linker = link::Linker::new(&resolver, &plan, &opts.shaders, &opts.scripts);
    let mut package = Package::new();
    let mut report = Report {
        bundle_name: bundle_name.to_owned(),
        ..Report::default()
    };

    for folder in &plan.folders {
        let guid = names::derive_guid(bundle_name, "Folder", folder);
        package.add_folder(guid, folder)?;
        report.assets.push(report::AssetInfo {
            guid,
            pathname: folder.clone(),
            class: "Folder".into(),
            bytes: 0,
            objects: 0,
            note: None,
        });
    }
    for (index, item) in plan.items.iter().enumerate() {
        let (bytes, meta) = asset_bytes(&resolver, &mut linker, index, item)
            .with_context(|| item.pathname.clone())?;
        report.assets.push(report::AssetInfo {
            guid: item.guid,
            pathname: item.pathname.clone(),
            class: item.class.clone(),
            bytes: bytes.len(),
            objects: item.members.len(),
            note: item.note.map(str::to_owned),
        });
        package.add_asset(
            item.guid,
            AssetEntry {
                asset_bytes: Some(bytes),
                meta,
                pathname: item.pathname.clone(),
                preview: None,
            },
        )?;
    }
    count_classes(&resolver, &plan, &mut report);
    linker.finish(&mut report);
    report.rejected = plan.rejected.values().cloned().collect();
    Ok(Exported { package, report })
}

fn asset_bytes(
    resolver: &Resolver<'_>,
    linker: &mut link::Linker<'_, '_>,
    index: usize,
    item: &Item,
) -> Result<(Vec<u8>, Meta)> {
    match &item.kind {
        Kind::Texture { png, import } => Ok((png.clone(), Meta::texture(&item.guid, import))),
        Kind::Bytes { bytes, meta } => Ok((bytes.clone(), meta.as_ref().clone())),
        Kind::Prefab | Kind::Native { .. } => {
            let mut docs = Vec::new();
            for &(file, path) in &item.members {
                let obj = resolver
                    .find(file, path)
                    .with_context(|| format!("object {path} vanished"))?;
                let local = match item.kind {
                    Kind::Native { main_id } => main_id,
                    _ => path,
                };
                docs.push(convert::document(linker, index, &obj, local)?);
            }
            let meta = match item.kind {
                Kind::Native { main_id } => Meta::native(&item.guid, main_id),
                _ => Meta::prefab(&item.guid),
            };
            Ok((unity_yaml::to_string(&docs).into_bytes(), meta))
        }
    }
}

fn count_classes(resolver: &Resolver<'_>, plan: &Plan, report: &mut Report) {
    for (fi, file) in resolver.bundle().files().iter().enumerate() {
        for e in file.objects() {
            let c = report
                .classes
                .entry(file.class_name(e.class_id))
                .or_default();
            c.class_id = e.class_id;
            c.total += 1;
            match plan.owner.get(&(fi, e.path_id)) {
                Some(ow) if matches!(plan.items[ow.item].kind, Kind::Prefab) => c.in_prefab += 1,
                Some(_) => c.as_asset += 1,
                None => c.rejected += 1,
            }
        }
    }
}
