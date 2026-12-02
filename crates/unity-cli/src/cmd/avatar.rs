//! `unity avatar`: humanoid bone → rig node resolution and skeleton table.

use crate::output::print_json;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;
use unity_io::Bundle;
use unity_model::classes::avatar::Avatar;
use unity_model::classes::ids;
use unity_model::rig::{resolve_humanoid, resolve_skeleton};
use unity_model::scene::Scene;
use unity_model::Resolver;

/// The scene node of the Animator that uses the avatar, when there is one.
fn animator_root(resolver: &Resolver<'_>, scene: &Scene, path_id: i64) -> Option<usize> {
    scene.nodes.iter().find_map(|n| {
        let a = scene.animator(resolver, n.index).ok()??;
        let target = resolver.resolve(n.file_index, a.avatar).ok()?;
        (target.path_id() == path_id).then_some(n.index)
    })
}

fn avatar_json(resolver: &Resolver<'_>, scene: &Scene, a: &Avatar, path_id: i64) -> Value {
    let root = animator_root(resolver, scene, path_id);
    let humanoid = resolve_humanoid(a, scene, root);
    let skeleton = resolve_skeleton(a, scene, root);
    let path_of = |n: Option<usize>| n.map(|i| scene.nodes[i].path.clone());
    let bones: Vec<Value> = humanoid
        .iter()
        .map(|b| {
            json!({
                "humanName": b.human_name,
                "boneName": b.bone_name,
                "node": path_of(b.node),
            })
        })
        .collect();
    let resolved = humanoid.iter().filter(|b| b.node.is_some()).count();
    let skel_resolved = skeleton.iter().filter(|s| s.node.is_some()).count();
    json!({
        "name": a.name,
        "pathId": path_id,
        "animatorRoot": path_of(root),
        "humanBoneCount": humanoid.len(),
        "resolvedHumanBones": resolved,
        "humanBones": bones,
        "skeletonNodeCount": a.skeleton_node_count(),
        "skeletonBoneCount": a.human_description.skeleton.len(),
        "tosCount": a.tos.len(),
        "tosResolved": skel_resolved,
        "rootMotionBoneIndex": a.avatar.root_motion_bone_index,
        "skeleton": skeleton.iter().map(|s| json!({
            "hash": s.hash, "path": s.path, "node": path_of(s.node),
        })).collect::<Vec<_>>(),
    })
}

/// Run `unity avatar`.
pub fn run(path: &Path, json: bool) -> Result<()> {
    let bundle = Bundle::open(path)?;
    let resolver = Resolver::new(&bundle);
    let scene = Scene::build(&resolver)?;
    let mut entries = Vec::new();
    for o in resolver.of_class(ids::AVATAR) {
        let a: Avatar = o.typed()?;
        entries.push(avatar_json(&resolver, &scene, &a, o.path_id()));
    }
    if json {
        return print_json(&json!({ "avatarCount": entries.len(), "avatars": entries }));
    }
    for e in &entries {
        println!(
            "{}  humanoid bones {}/{} resolved, skeleton nodes {}, TOS {}/{} resolved",
            e["name"].as_str().unwrap_or(""),
            e["resolvedHumanBones"],
            e["humanBoneCount"],
            e["skeletonNodeCount"],
            e["tosResolved"],
            e["tosCount"],
        );
        for b in e["humanBones"].as_array().into_iter().flatten() {
            println!(
                "  {:<24} {:<28} -> {}",
                b["humanName"].as_str().unwrap_or(""),
                b["boneName"].as_str().unwrap_or(""),
                b["node"].as_str().unwrap_or("<unresolved>")
            );
        }
    }
    println!("# {} avatars", entries.len());
    Ok(())
}
