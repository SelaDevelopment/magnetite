// Plugin events of arrows in bodies and of maces, spears and spinning tridents.

use super::tests::{health, hit, mob, player, ready, world};
use super::weapon::lunging;
use crate::game::test_server::TestServer;
use magnetite_data::entity_data::living_entity::DATA_ARROW_COUNT_ID;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::item_info::enchantment_level;
use magnetite_entity::plugin_hooks::{Answer, CANCELLED, fake, ids};
use magnetite_entity::{Aabb, Vec3};
use magnetite_protocol::types::{ItemStack, MetaValue};

fn start() {
    fake::listen();
    fake::fired();
    fake::clear_answers();
}

// The payloads of one event. Reads past one entity and returns its id first.
fn heard(kind: u16) -> Vec<(i32, Answer)> {
    let fired = fake::fired().into_iter().filter(|f| f.0 == kind);
    fired
        .map(|f| {
            let mut r = fake::read(&f.1);
            let id = skip(&mut r);
            (id, r)
        })
        .collect()
}

fn skip(r: &mut Answer) -> i32 {
    let id = r.int().expect("an id");
    assert!(r.str().is_some());
    (0..3).for_each(|_| assert!(r.double().is_some()));
    id
}

fn arrows(s: &mut TestServer, id: i32) -> i32 {
    let e = s.game.entities.get(id).expect("entity");
    match e.meta.get(DATA_ARROW_COUNT_ID.index) {
        Some(MetaValue::Int(n)) => *n,
        _ => 0,
    }
}

#[test]
fn what_hangs_on_a_block_breaks_before_the_attack() {
    let (mut s, ids_, y) = world("hook-hanging", 1);
    let cushion = Vec3::new(8.5, y, 8.5);
    s.game
        .run_console_capture(&format!("summon cushion 8.5 {y} 8.5"));
    s.tick();
    let target = s
        .game
        .ids_in(&Aabb::new(cushion, cushion + Vec3::new(1.0, 1.0, 1.0)));
    let target = target
        .into_iter()
        .find(|&t| t != ids_[0])
        .expect("a cushion");
    let near = Vec3::new(7.5, y, 8.5);
    ready(&mut s, ids_[0], near, ItemStack::empty());
    start();
    assert!(hit(&mut s, ids_[0], target).0);
    let mut asked = Vec::new();
    for (kind, payload) in fake::fired() {
        if kind == ids::PRE_ATTACK {
            let mut r = fake::read(&payload);
            assert_eq!(r.int(), Some(ids_[0]));
            assert_eq!(skip(&mut r), target);
            asked.push(r.int());
        }
        assert_ne!(kind, ids::COOLDOWN_RESET, "the strength stays");
    }
    assert_eq!(asked, [Some(0)], "nothing is left to attack");
    s.tick();
    assert!(s.game.entities.get(target).is_none_or(|e| e.removed));
}

#[test]
fn plugins_hear_of_arrows_in_a_body() {
    let (mut s, ids_, y) = world("hook-arrows", 1);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let slot = DATA_ARROW_COUNT_ID.index;
    start();
    super::strike::stick(&mut s.game, cow, slot);
    let mut all = heard(ids::BODY_ARROWS);
    assert_eq!(all.len(), 1);
    let (id, r) = &mut all[0];
    assert_eq!(
        (*id, r.int(), r.int(), r.int()),
        (cow, Some(0), Some(1), Some(0))
    );
    fake::answer(ids::BODY_ARROWS, vec![CANCELLED]);
    super::strike::stick(&mut s.game, cow, slot);
    assert_eq!(arrows(&mut s, cow), 1);
    fake::clear_answers();
    // A player who starts over has no arrows left.
    let pid = ids_[0];
    super::strike::stick(&mut s.game, pid, slot);
    assert_eq!(arrows(&mut s, pid), 1);
    s.game
        .run_console_capture("gamerule immediate_respawn false");
    s.game.run_console_capture("gamemode survival p0");
    s.game.run_console_capture("kill p0");
    fake::fired();
    crate::survival::respawn_player(&mut s.game, pid);
    assert_eq!(arrows(&mut s, pid), 0);
    let mut all = heard(ids::BODY_ARROWS);
    let (id, r) = &mut all[0];
    assert_eq!(
        (*id, r.int(), r.int(), r.int()),
        (pid, Some(0), Some(0), Some(1))
    );
}

// A player falls with a mace on a fresh golem. Returns the damage.
fn smash(s: &mut TestServer, pid: i32, y: f64) -> f32 {
    let mace = enchanted_stack("mace", &[]);
    ready(s, pid, Vec3::new(0.5, y + 2.0, 0.5), mace);
    let p = player(s, pid);
    (p.on_ground, p.fall_distance) = (false, 10.0);
    let melee = &mut crate::survival::state(p).expect("state").melee;
    melee.ground_before = false;
    let golem = mob(s, "minecraft:iron_golem", Vec3::new(2.0, y, 0.5));
    let before = health(s, golem);
    hit(s, pid, golem);
    let lost = before - health(s, golem);
    s.game.entities.get_mut(golem).expect("golem").pos.x = 200.0;
    lost
}

#[test]
fn plugins_decide_whether_a_mace_smashes() {
    let (mut s, all, y) = world("hook-smash", 1);
    start();
    let full = smash(&mut s, all[0], y);
    let mut asked = heard(ids::SMASH);
    let (id, r) = asked.first_mut().expect("an event");
    assert_eq!(*id, all[0]);
    skip(r);
    assert!(r.item().is_some());
    assert_eq!(r.int(), Some(1));
    fake::answer_with(ids::SMASH, 0, |p| {
        p.int(0);
    });
    assert!(smash(&mut s, all[0], y) < full);
    fake::clear_answers();
}

#[test]
fn plugins_change_the_power_of_a_lunge() {
    let (mut s, all, _) = world("hook-lunge", 1);
    let spear = enchanted_stack("iron_spear", &[("lunge", 2)]);
    let mut power = || -> Option<i32> {
        let p = s.game.entities.get(all[0]).expect("player");
        lunging(p, &spear).map(|w| enchantment_level(&w, "lunge"))
    };
    start();
    assert_eq!(power(), Some(2));
    let mut asked = heard(ids::LUNGE);
    assert_eq!((asked.len(), asked[0].1.int()), (1, Some(2)));
    fake::answer_with(ids::LUNGE, 0, |p| {
        p.int(5);
    });
    assert_eq!(power(), Some(5));
    fake::answer(ids::LUNGE, vec![CANCELLED]);
    assert_eq!(power(), None);
    fake::clear_answers();
}

#[test]
fn plugins_stop_a_spinning_trident() {
    let (mut s, all, y) = world("hook-spin", 1);
    let pid = all[0];
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(0.9, y, 0.5));
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), ItemStack::empty());
    let until = s.game.tick + 20;
    let trident = enchanted_stack("trident", &[]);
    crate::vehicles::start_spin(player(&mut s, pid), until, trident, 0);
    let full = health(&mut s, cow);
    start();
    fake::answer(ids::SPIN, vec![CANCELLED]);
    crate::vehicles::spin_tick(&mut s.game);
    assert_eq!(health(&mut s, cow), full);
    let mut asked = heard(ids::SPIN);
    let (id, r) = &mut asked[0];
    assert_eq!((*id, skip(r)), (pid, cow));
    fake::clear_answers();
    crate::vehicles::spin_tick(&mut s.game);
    assert!(health(&mut s, cow) < full);
}

#[test]
fn a_spin_ends_at_a_wall() {
    let (mut s, all, y) = world("spin-wall", 1);
    let pid = all[0];
    let mut spins = |wall: bool| {
        ready(&mut s, pid, Vec3::new(0.5, y, 0.5), ItemStack::empty());
        let until = s.game.tick + 20;
        let trident = enchanted_stack("trident", &[]);
        let p = player(&mut s, pid);
        p.horizontal_collision = wall;
        crate::vehicles::start_spin(p, until, trident, 0);
        crate::vehicles::spin_tick(&mut s.game);
        matches!(player(&mut s, pid).meta.get(8), Some(MetaValue::Byte(b)) if b & 4 != 0)
    };
    assert!(spins(false));
    assert!(!spins(true));
}
