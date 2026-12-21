// Hits on armor stands.

use super::*;
use crate::drop_rules::set_mob_griefing;
use crate::entity::{entity_rng, spawned};

fn stand() -> Entity<()> {
    let mut e = spawned(new_stand(1, Vec3::new(0.5, 0.0, 0.5), entity_rng()));
    // A first hit only shakes a stand.
    e.thing_mut().expect("a stand").age = 100;
    e
}

fn hit(e: &mut Entity<()>, src: &DamageSource) -> (bool, usize) {
    let mut fx = Vec::new();
    let landed = e.hurt_stand(src, &mut fx);
    let items = fx.iter().filter(|f| matches!(f, Effect::Spawn(_)));
    (landed, items.count())
}

fn punch() -> DamageSource {
    DamageSource::player_attack(7, Vec3::ZERO)
}

#[test]
fn two_quick_hits_drop_the_stand() {
    let mut e = stand();
    assert_eq!(hit(&mut e, &punch()), (true, 0));
    assert!(!e.removed);
    assert_eq!(hit(&mut e, &punch()), (true, 1));
    assert!(e.removed);
}

#[test]
fn creative_players_break_a_stand_at_once_without_drops() {
    let mut e = stand();
    let mut src = punch();
    src.creative = true;
    assert_eq!(hit(&mut e, &src), (true, 0));
    assert!(e.removed);
}

#[test]
fn players_who_may_not_build_leave_stands_alone() {
    let mut e = stand();
    let mut src = punch();
    src.note.bound = true;
    for _ in 0..3 {
        assert_eq!(hit(&mut e, &src), (false, 0));
    }
    assert!(!e.removed);
}

#[test]
fn mobs_only_break_stands_while_they_may_grief() {
    let blast = DamageSource::named("mob_attack").caused_by(9, Vec3::ZERO, false);
    let mut blast_up = blast;
    blast_up.kind = DamageSource::kind_of("minecraft:explosion");
    let mut e = stand();
    set_mob_griefing(false);
    hit(&mut e, &blast_up);
    assert!(!e.removed);
    set_mob_griefing(true);
    hit(&mut e, &blast_up);
    assert!(e.removed);
}
