//! `to_val` → `from_val` round trips on real objects of the sample bundles.

mod common;

use unity_model::classes::animation_clip::AnimationClip;
use unity_model::classes::animator::{Animator, AnimatorController};
use unity_model::classes::avatar::Avatar;
use unity_model::classes::game_object::GameObject;
use unity_model::classes::material::Material;
use unity_model::classes::mesh::Mesh;
use unity_model::classes::mono_behaviour::MonoBehaviour;
use unity_model::classes::renderer::{MeshFilter, Renderer};
use unity_model::classes::shader::Shader;
use unity_model::classes::texture::Texture2D;
use unity_model::classes::transform::Transform;
use unity_model::object::Class;
use unity_model::Resolver;

/// Round-trip every object of class `T` in `bundles`; returns how many were checked.
///
/// The original `Val` must equal `to_val(from_val(val))`, and a second round must be stable.
fn check<T: Class>(bundles: &[&str], limit: usize) -> usize {
    let mut n = 0;
    for name in bundles {
        let bundle = common::open(name);
        let resolver = Resolver::new(&bundle);
        let objects: Vec<_> = all_of::<T>(&resolver).into_iter().take(limit).collect();
        for o in objects {
            let val = o.read().expect("read");
            let typed = T::from_val(&val).expect("from_val");
            let back = typed.to_val();
            assert!(
                common::same(&val, &back),
                "{name}: {} #{} did not round-trip",
                std::any::type_name::<T>(),
                o.path_id()
            );
            let again = T::from_val(&back).expect("from_val again");
            // Compare as values: typed `PartialEq` would reject NaN floats.
            assert!(common::same(&back, &again.to_val()));
            n += 1;
        }
    }
    n
}

fn all_of<'a, T: Class>(resolver: &Resolver<'a>) -> Vec<unity_model::Object<'a>> {
    (0..=i32::from(i16::MAX))
        .filter(|&id| T::accepts(id))
        .flat_map(|id| resolver.of_class(id))
        .collect()
}

const BOTH: [&str; 2] = ["sample_a.bundle", "sample_b.bundle"];

#[test]
fn game_object_round_trips() {
    assert!(check::<GameObject>(&BOTH, usize::MAX) > 1000);
}

#[test]
fn transform_round_trips() {
    assert!(check::<Transform>(&BOTH, usize::MAX) > 1000);
}

#[test]
fn mesh_round_trips() {
    assert!(check::<Mesh>(&BOTH, usize::MAX) > 10);
}

#[test]
fn texture_round_trips() {
    assert!(check::<Texture2D>(&BOTH, usize::MAX) > 300);
}

#[test]
fn material_round_trips() {
    assert!(check::<Material>(&BOTH, usize::MAX) > 5);
}

#[test]
fn shader_round_trips() {
    assert!(check::<Shader>(&BOTH, usize::MAX) > 0);
}

#[test]
fn animation_clip_round_trips() {
    check::<AnimationClip>(&BOTH, usize::MAX);
}

#[test]
fn avatar_round_trips() {
    assert!(check::<Avatar>(&BOTH, usize::MAX) >= 1);
}

#[test]
fn renderer_and_filter_round_trip() {
    assert!(check::<Renderer>(&BOTH, usize::MAX) > 5);
    check::<MeshFilter>(&BOTH, usize::MAX);
}

#[test]
fn animator_round_trips() {
    assert!(check::<Animator>(&BOTH, usize::MAX) >= 1);
    check::<AnimatorController>(&BOTH, usize::MAX);
}

#[test]
fn mono_behaviour_round_trips() {
    assert!(check::<MonoBehaviour>(&BOTH, usize::MAX) > 0);
}
