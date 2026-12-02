# Plan: `.unity` / project files as the primary input, VRChat code split out

Recorded 2026-12-03 from the user's instructions:

> unity-rs の基本の入力は .unity などにしてほしい。vrchat 関連はライブラリを分けてください。

Decisions taken with the user:

* The core workspace keeps generic Unity handling: project text assets, `.unitypackage`, and bundle reading.
* `unity-export` (bundle → `.unitypackage`) and the avatar rig resolution (`unity-model/src/rig.rs`,
  the `unity avatar` CLI command) move to a **separate repository** `/Volumes/D/work/vrchat-rs`.
* `unity-model/src/classes/avatar.rs` is Unity's own `Avatar` class and stays in core.
* `unity-package` stays in core: it is a generic archive format with no VRChat knowledge.

## Part 1 — text assets are first class

Today every CLI command takes a bundle (`unity scene <bundle>`). After this change the input is
whichever the path points at:

```
unity scene   Assets/World/MyWorld.unity
unity prefab  Assets/Avatar/Avatar.prefab
unity yaml    Assets/Avatar/Avatar.mat --json
unity scene   some/bundle.vrca          # still works
```

Extension → reader:

| extension | reader |
|---|---|
| `.unity` `.prefab` `.asset` `.mat` `.anim` `.controller` `.mask` `.overrideController` | new `unity-asset` crate (Unity text YAML) |
| `.unity3d` `.bundle` `.vrca` `.bytes` | `unity-io` (UnityFS) |

### New crate `unity-asset`

* `Asset::read(path) -> Asset` / `Asset::write(path)`; `Asset` holds ordered
  `Vec<AssetDocument>` where `AssetDocument { class_id, file_id, type_name, val: Val }`.
* Parsing reuses `unity-yaml::document::parse` (already returns `UnityDocument { class_id,
  file_id, ty, body }`) and `unity-yaml-bridge::node_to_val` for the body. Writing uses
  `object_document` + `write_asset`, so `text → Val → text` is already the identity
  (`unity-yaml-bridge` guarantees `Val → Node → text → Node → Val`).
* Per-asset YAML dialect details live here: the `%YAML 1.1` / `%TAG !u!` header, `--- !u!21 &1`
  document markers, `stripped` stubs, and the file ordering Unity writes.
* Type information: a text asset carries no type tree, so `node_to_val`'s spelling inference is
  used, with `read_asset_like` available when a template `Val` (from a bundle or from
  `unity-model`) exists. Any loss must be reported, not silently accepted.

### Scene from text

`unity-model::scene::Scene` is built from a `Resolver` over SerializedFiles. Add a constructor
that takes the ordered `Vec<Val>` of a text scene (the same shape `unity-asset` produces), so
`Scene` logic (hierarchy, world TRS, components, path hashes) works unchanged for `.unity`.

### CLI

Detect by extension in one place (`unity-cli/src/input.rs`): return an enum
`Input::Bundle(Bundle) | Input::Asset(Asset)` plus a small adapter that exposes the object
iteration both readers need. Every existing command keeps its flags and output format.

## Part 2 — split the avatar/VRChat pipeline out

Move to `/Volumes/D/work/vrchat-rs` (own git repo, depends on `unity-rs` by path or by version):

* `crates/unity-export` → `vrchat-rs/crates/unity-export`
* `unity-model/src/rig.rs` (humanoid + skeleton resolution) → `vrchat-rs/crates/unity-rig`
* `unity-cli/src/cmd/avatar.rs` → the vrchat CLI

Core keeps `unity-model::classes::avatar::Avatar`, `unity-package`, `unity-io`, `unity-yaml*`,
`unity-codec` (DXBC parser + `Val`↔mesh view only), `unity-retarget`.

`unity-cli` must not reference `unity-export` after the split; the export command moves to the
vrchat CLI.

## Order of work

1. Wait for the `unity-retarget` implementation to land (it edits `Cargo.toml` and `unity-cli`).
2. `unity-asset` + extension detection + scene-from-text (core).
3. Cut `unity-export`, `rig`, `avatar` CLI into `/Volumes/D/work/vrchat-rs`; keep core green.
4. Remove the product-specific modules from `unity-codec` (see the notes
   `notes.md`): keep only `dxbc/` and `mesh.rs`.
