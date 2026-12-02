//! Bidirectional Unity version retargeting (2019.4 <-> 2022.3) of asset bundles.
//!
//! The crate sits between `unity-io` (which reads and writes the container, the
//! SerializedFile headers, the type trees and the object bodies) and `unity-cli`:
//!
//! * [`rules`] — the measured rule table, one file per class id, written once in the
//!   2019 → 2022 direction and applied in either direction ([`rule`], [`lit`]).
//! * [`trees`] — the type trees each editor wrote, embedded so a converted object is
//!   encoded with the target version's layout.
//! * [`convert`] — applies rules to one object's [`unity_io::Val`] tree.
//! * [`rebuild`] — the best-effort re-encoding of the classes the table declares
//!   unconvertible (Shader): the target tree's shape with every field that survived.
//! * [`custom`] — conversions that are not a single field operation (material keywords,
//!   animation stream counts, RenderTexture depth formats, folded material ints).
//! * [`retarget`] — the whole file: values, type trees, SerializedFile header, UnityFS
//!   container, then [`retarget::write_output`], the only place a result is created.
//! * [`check`] — `retarget-check`: what does not match a target version, without converting.
//! * [`report`] — the drop report (markdown and JSON).
//!
//! The input file is read-only here: no module in this crate opens the source bundle for
//! writing, and [`retarget::guard`] refuses an output path that names the input.

pub mod check;
pub mod convert;
pub mod custom;
pub mod lit;
pub mod rebuild;
pub mod report;
pub mod retarget;
pub mod rule;
pub mod rules;
pub mod trees;
pub mod version;
