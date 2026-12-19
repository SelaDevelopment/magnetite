// Game side checks of scooping a sulfur cube into a bucket.

use super::click;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_protocol::types::ItemStack;

fn stack(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM
        .id(name)
        .expect("vanilla item");
    ItemStack::new(id as i32, count)
}

fn hold(p: &mut GameEntity, s: ItemStack) {
    let sim = p.player_mut().expect("player");
    let slot = sim.inventory.selected;
    sim.inventory.slots[slot] = s;
}

fn held(p: &GameEntity) -> ItemStack {
    let sim = p.player().expect("player");
    sim.inventory.slots[sim.inventory.selected].clone()
}

fn count_of(p: &GameEntity, item: i32) -> i32 {
    let sim = p.player().expect("player");
    sim.inventory
        .slots
        .iter()
        .filter(|s| s.item == item)
        .map(|s| s.count)
        .sum()
}

#[test]
fn an_empty_bucket_scoops_up_an_adult_sulfur_cube() {
    let mut s = TestServer::new("sulfur-bucket");
    crate::cmd_host::bounds_tests::load_square(&mut s.game, 1);
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let baby = s
        .game
        .summon("minecraft:sulfur_cube", [3.5, y, 0.5])
        .expect("cube");
    let cube = s
        .game
        .summon("minecraft:sulfur_cube", [1.5, y, 0.5])
        .expect("cube");
    // Safe because the player and the cubes are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let e = unsafe { s.game.entities.get_unchecked(cube) }.expect("cube");
    let b = unsafe { s.game.entities.get_unchecked(baby) }.expect("cube");
    b.apply_age(-24000);
    let mut fx = Vec::new();
    hold(p, stack("bucket", 2));
    let h = held(p);
    assert_eq!(click(p, b, &h, true, &mut fx), None, "babies stay out");
    assert!(!b.removed);
    assert_eq!(click(p, e, &h, true, &mut fx), Some(true));
    assert!(e.removed, "the cube went into the bucket");
    assert_eq!(held(p).count, 1, "one empty bucket left in hand");
    let full = stack("sulfur_cube_bucket", 1).item;
    assert_eq!(count_of(p, full), 1, "the filled one went to the inventory");
    let filled = p
        .player()
        .and_then(|sim| sim.inventory.slots.iter().find(|s| s.item == full).cloned())
        .expect("filled bucket");
    let data = magnetite_entity::mob::sulfur_bucket::sulfur_bucket_spawn_data(&filled);
    assert!(
        data.contains_key("Health"),
        "the bucket keeps the cube health"
    );
}

#[test]
fn a_cube_with_blue_ice_freezes_the_water_around_it() {
    let (mut s, _, y) = crate::mob_world::tests::world("sulfur-cold");
    let mut run = |line: &str| s.game.run_console_capture(line);
    let floor = y - 1;
    run(&format!("fill 4 {floor} 4 8 {floor} 8 water"));
    run(&format!("setblock 6 {floor} 6 stone"));
    let body = "equipment:{body:{id:\"minecraft:blue_ice\"}}";
    run(&format!("summon sulfur_cube 6.5 {y} 6.5 {{{body}}}"));
    for _ in 0..3 {
        s.tick();
    }
    let name = |s: &TestServer, x: i32, z: i32| {
        magnetite_block::state::name(s.game.bs([x, floor, z])).to_owned()
    };
    assert_eq!(name(&s, 7, 6), "minecraft:frosted_ice");
    assert_eq!(name(&s, 6, 6), "minecraft:stone");
}

#[test]
fn burning_arrows_light_explosive_cubes() {
    use magnetite_entity::{DamageSource, Effect, GameOp, Vec3};
    let (mut s, _, y) = crate::mob_world::tests::world("sulfur-arrow");
    let at = [6.5, f64::from(y), 6.5];
    let cube = s.game.summon("minecraft:sulfur_cube", at).expect("cube");
    let e = s.game.entities.get_mut(cube).expect("cube");
    e.set_equipment(magnetite_entity::mob::equip::BODY, stack("tnt", 1));
    assert!(e.sulfur_swallow(&stack("tnt", 1), &mut Vec::new()) || e.sulfur_full());
    for burning in [false, true] {
        let mut src = DamageSource::projectile("minecraft:arrow", None, false, Vec3::ZERO);
        src.note.burning = burning;
        let mut fx = Vec::new();
        e.hurt(&src, 1.0, 100, &mut fx);
        let lit = |f: &Effect| {
            matches!(
                f,
                Effect::Game(GameOp::PrimeSulfur {
                    imminent: false,
                    powered_only: false,
                    ..
                })
            )
        };
        assert_eq!(fx.iter().any(lit), burning);
    }
}

#[test]
fn a_bite_takes_a_tenth_of_the_time_to_grow() {
    let (mut s, _, y) = crate::mob_world::tests::world("sulfur-bite");
    let at = [6.5, f64::from(y), 6.5];
    let cube = s.game.summon("minecraft:sulfur_cube", at).expect("cube");
    let e = s.game.entities.get_mut(cube).expect("cube");
    e.apply_age(-24000);
    assert!(e.sulfur_feed(&mut Vec::new()));
    assert_eq!(e.mob().expect("a mob").x.age, -21600);
}
