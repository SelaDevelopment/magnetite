use super::*;
use crate::mob::new_mob;
use crate::{Rng, spawned};

fn mob(name: &str) -> Entity<()> {
    let kind = entities::by_name(name).expect("type");
    spawned(new_mob(1, kind, Vec3::ZERO, Rng::new(3)).expect("a mob"))
}

fn player() -> Entity<()> {
    let body = Body::Player(());
    Entity::new(crate::player_type(), 2, Vec3::ZERO, Rng::new(2), body)
}

#[test]
fn babies_have_their_own_boxes() {
    for (name, want) in [
        ("minecraft:cow", (0.45, 0.7, 0.69)),
        ("minecraft:zombie", (0.49, 0.98, 0.775)),
        ("minecraft:sheep", (0.45, 0.65, 0.65625)),
    ] {
        let mut e = mob(name);
        assert_eq!(e.size(), Size::of(e.kind), "{name}");
        e.apply_age(-24_000);
        let s = e.size();
        assert_eq!((s.width, s.height, s.eye), want, "{name}");
        assert!((e.bbox().max.y - f64::from(want.1)).abs() < 1.0e-6);
    }
}

#[test]
fn a_player_is_lower_in_some_poses() {
    let mut p = player();
    assert_eq!(p.size(), Size::new(0.6, 1.8, 1.62));
    let mut pose = |id| {
        p.meta.set(entity::DATA_POSE.index, MetaValue::Pose(id));
        p.size()
    };
    assert_eq!(pose(pose::CROUCHING), Size::new(0.6, 1.5, 1.27));
    assert_eq!(pose(pose::SWIMMING), Size::new(0.6, 0.6, 0.4));
    assert_eq!(pose(pose::SLEEPING), ASLEEP);
}

#[test]
fn scale_grows_all_but_sleepers() {
    let mut p = player();
    p.scale = 2.0;
    assert_eq!(p.size(), Size::new(1.2, 3.6, 3.24));
    assert_eq!(p.size_in(pose::SLEEPING), ASLEEP);
    let mut cow = mob("minecraft:cow");
    cow.scale = 0.5;
    assert_eq!(cow.size(), Size::of(cow.kind).scale(0.5));
}

#[test]
fn a_medium_salmon_is_the_usual_size() {
    let mut e = mob("minecraft:salmon");
    e.meta.set(salmon::DATA_TYPE.index, MetaValue::Int(2));
    assert_eq!(e.size(), Size::of(e.kind).scale(1.5));
    e.meta.set(salmon::DATA_TYPE.index, MetaValue::Int(1));
    assert_eq!(e.size(), Size::of(e.kind));
}

#[test]
fn riders_of_a_baby_sit_lower() {
    let mut pig = mob("minecraft:pig");
    assert!((pig.seat(0).y - 0.86875).abs() < 1.0e-6);
    pig.apply_age(-24_000);
    assert!((pig.seat(0).y - 0.5).abs() < 1.0e-6);
    let mut rider = mob("minecraft:zombie");
    let low = pig.rider_position(&rider, 0).y;
    assert!((low - (0.5 - 0.7)).abs() < 1.0e-6, "{low}");
    rider.apply_age(-1);
    let high = pig.rider_position(&rider, 0).y;
    assert!((high - (0.5 - 0.1875)).abs() < 1.0e-6, "{high}");
}

#[test]
fn the_closest_free_point_wins() {
    let range = [[-1.0, 0.0, -1.0], [1.0, 1.0, 1.0]];
    let center = Vec3::new(0.0, 0.5, 0.0);
    assert_eq!(closest_outside(center, range, &[]), Some(center));
    let wall = Aabb::new(Vec3::new(-2.0, -1.0, -2.0), Vec3::new(0.25, 2.0, 2.0));
    let p = closest_outside(center, range, &[wall]).expect("free side");
    assert_eq!(p, Vec3::new(0.25, 0.5, 0.0));
    let all = Aabb::new(Vec3::new(-2.0, -1.0, -2.0), Vec3::new(2.0, 2.0, 2.0));
    assert_eq!(closest_outside(center, range, &[all]), None);
}
