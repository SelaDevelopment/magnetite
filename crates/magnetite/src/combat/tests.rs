// In process checks of melee combat and enchantment effects with vanilla numbers.

use super::{Arena, player_attack};
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{Aabb, Effect, GameOp, Vec3};
use magnetite_protocol::types::{ComponentValue, ItemStack};

// A flat world with players at spawn.
pub(super) fn world(name: &str, players: usize) -> (TestServer, Vec<i32>, f64) {
    let mut s = TestServer::new(&format!("combat-{name}"));
    s.join(0, players, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    let mut ids: Vec<i32> = s.game.views.keys().copied().collect();
    ids.sort_unstable();
    let y = s.game.spawn[1].floor();
    (s, ids, y)
}

pub(super) fn player(s: &mut TestServer, id: i32) -> &mut GameEntity {
    s.game.entities.get_mut(id).expect("player")
}

// Puts a player at a spot facing along x.
pub(super) fn ready(s: &mut TestServer, id: i32, at: Vec3, held: ItemStack) {
    let p = player(s, id);
    p.pos = at;
    p.yaw = -90.0;
    p.head_yaw = -90.0;
    p.pitch = 0.0;
    p.on_ground = true;
    p.fall_distance = 0.0;
    let sel = p.player().expect("player").inventory.selected;
    crate::mobs::set_slot(p, sel, held);
    crate::survival::equip::sync(p);
    let st = crate::survival::state(p).expect("state");
    st.melee.ticker = 100;
    st.melee.ground_before = true;
    st.melee.known_movement = Vec3::ZERO;
}

// A mob without gear at a spot.
pub(super) fn mob(s: &mut TestServer, kind: &str, at: Vec3) -> i32 {
    let id = s.game.summon(kind, at.to_array()).expect("mob");
    let e = s.game.entities.get_mut(id).expect("mob");
    for i in 0..6 {
        e.set_equipment(i, ItemStack::empty());
    }
    e.pos = at;
    e.vel = Vec3::ZERO;
    e.on_ground = true;
    id
}

pub(super) fn health(s: &mut TestServer, id: i32) -> f32 {
    let e = s.game.entities.get_mut(id).expect("entity");
    match e.player() {
        Some(p) => p.survival.health,
        None => e.mob().map_or(0.0, |m| m.health),
    }
}

// A player hits a target with the whole world as the arena.
pub(super) fn hit(s: &mut TestServer, id: i32, target: i32) -> (bool, Vec<Effect>) {
    let mut fx = Vec::new();
    let landed = {
        let game = &s.game;
        let near = |area: &Aabb| game.ids_in(area);
        let ours = |_: i32| true;
        let reader = crate::explosion::Reader(&game.chunks);
        let arena = Arena {
            entities: &game.entities,
            tick: game.tick,
            blocks: &reader,
            near: &near,
            ours: &ours,
            teams: Some(&game.world.cmd.scoreboard),
            dragons: &game.dragons,
            shielded: &|who, at| game.spawn_protected(who, at),
        };
        // Safe because the test runs alone and the attack never borrows the attacker twice.
        let p = unsafe { game.entities.get_unchecked(id) }.expect("attacker");
        player_attack(&arena, p, target, None, &mut fx)
    };
    let kept: Vec<Effect> = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Tracking { id, packet } => Some(Effect::Tracking {
                id: *id,
                packet: packet.clone(),
            }),
            Effect::Sound { pos, packet } => Some(Effect::Sound {
                pos: *pos,
                packet: packet.clone(),
            }),
            _ => None,
        })
        .collect();
    s.game.apply_effects(fx);
    (landed, kept)
}

pub(super) fn sounds(fx: &[Effect]) -> Vec<i32> {
    use magnetite_protocol::Decode;
    fx.iter()
        .filter_map(|f| match f {
            Effect::Sound { packet, .. } => {
                let mut r = packet.as_slice();
                let id = magnetite_protocol::read_varint(&mut r).ok()?;
                (id == <magnetite_protocol::packets::play::Sound as magnetite_protocol::Packet>::ID)
                    .then_some(())?;
                let s = magnetite_protocol::packets::play::Sound::decode(&mut r).ok()?;
                match s.sound {
                    magnetite_protocol::types::Holder::Reference(i) => Some(i),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

pub(super) fn has_sound(fx: &[Effect], name: &str) -> bool {
    let want = magnetite_entity::sound_id(name).expect("sound");
    sounds(fx).contains(&want)
}

// Damage after the two points of zombie armor.
pub(super) fn after_zombie_armor(damage: f32) -> f32 {
    let real = (2.0f32 - damage / 2.0).clamp(2.0 * 0.2, 20.0);
    damage * (1.0 - real / 25.0)
}

// Asserts the health left after a hit.
pub(super) fn assert_lost(s: &mut TestServer, id: i32, before: f32, damage: f32) {
    assert_eq!(health(s, id), before - damage, "health of {id}");
}

// Ticks the game past the five ticks a raised shield needs.
pub(super) fn settle(s: &mut TestServer) {
    for _ in 0..10 {
        s.tick();
    }
    s.drain();
}

#[test]
fn diamond_sword_with_sharpness_five_on_a_zombie() {
    let (mut s, ids, y) = world("sharpness", 1);
    let pid = ids[0];
    let sword = enchanted_stack("diamond_sword", &[("sharpness", 5)]);
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), sword);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let before = health(&mut s, z);
    let (landed, fx) = hit(&mut s, pid, z);
    assert!(landed);
    // Seven for the sword and three for sharpness.
    assert_lost(&mut s, z, before, after_zombie_armor(7.0 + 3.0));
    // A full strength sword hit on the ground sweeps.
    assert!(has_sound(&fx, "minecraft:entity.player.attack.sweep"));
    assert!(!has_sound(&fx, "minecraft:entity.player.attack.strong"));
    // The magic sparks of an enchanted hit go to the attacker and its trackers.
    let animate = fx.iter().any(|f| match f {
        Effect::Tracking { id, packet } => *id == pid && packet.last() == Some(&2),
        _ => false,
    });
    assert!(animate, "magic critical sparks");
    // The sword wore by one point.
    let held = crate::combat::main_hand(player(&mut s, pid));
    assert_eq!(magnetite_entity::item_info::damage(&held), 1);
}

#[test]
fn fighters_remember_whom_they_hit() {
    let (mut s, ids, y) = world("victims", 1);
    let at = Vec3::new(0.5, y, 0.5);
    ready(&mut s, ids[0], at, ItemStack::empty());
    let z = mob(&mut s, "minecraft:zombie", at + Vec3::new(1.5, 0.0, 0.0));
    let (landed, _) = hit(&mut s, ids[0], z);
    assert!(landed);
    let seen = |s: &mut TestServer| player(s, ids[0]).player().unwrap().survival.last_victim;
    assert_eq!(seen(&mut s).map(|v| v.0), Some(z));
    let cow = mob(&mut s, "minecraft:cow", at + Vec3::new(1.5, 0.0, 0.0));
    super::mob_melee(&mut s.game, z, cow, 2.0);
    let m = s.game.entities.get(z).unwrap().mob().unwrap();
    assert_eq!(m.last_victim.map(|v| v.0), Some(cow));
}

#[test]
fn a_falling_hit_is_a_critical_one() {
    let (mut s, ids, y) = world("crit", 1);
    let pid = ids[0];
    ready(
        &mut s,
        pid,
        Vec3::new(0.5, y + 1.0, 0.5),
        enchanted_stack("diamond_sword", &[]),
    );
    let p = player(&mut s, pid);
    p.on_ground = false;
    p.fall_distance = 1.0;
    crate::survival::state(p)
        .expect("state")
        .melee
        .ground_before = false;
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let before = health(&mut s, z);
    let (_, fx) = hit(&mut s, pid, z);
    assert_lost(&mut s, z, before, after_zombie_armor(7.0 * 1.5));
    assert!(has_sound(&fx, "minecraft:entity.player.attack.crit"));
    assert!(!has_sound(&fx, "minecraft:entity.player.attack.strong"));
    // A sprinting fall is no critical hit.
    let p = player(&mut s, pid);
    p.fall_distance = 1.0;
    if let Some(sim) = p.player_mut() {
        sim.sprinting = true;
    }
    crate::survival::state(p).expect("state").melee.ticker = 100;
    let z2 = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 3.5));
    let before = health(&mut s, z2);
    let (_, fx) = hit(&mut s, pid, z2);
    assert_lost(&mut s, z2, before, after_zombie_armor(7.0));
    assert!(has_sound(&fx, "minecraft:entity.player.attack.knockback"));
}

#[test]
fn a_half_charged_hit_is_weaker() {
    let (mut s, ids, y) = world("charge", 1);
    let pid = ids[0];
    ready(
        &mut s,
        pid,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("diamond_sword", &[]),
    );
    let p = player(&mut s, pid);
    // A diamond sword swings at one point six per second.
    let delay = crate::combat::strength_delay(p);
    assert_eq!(delay, (1.0 / (4.0f64 - 2.4000000953674316) * 20.0) as f32);
    crate::survival::state(p).expect("state").melee.ticker = 6;
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let before = health(&mut s, z);
    let (_, fx) = hit(&mut s, pid, z);
    let scale = (6.0f32 + 0.5) / delay;
    let damage = 7.0 * (0.2 + scale * scale * 0.8);
    assert_lost(&mut s, z, before, after_zombie_armor(damage));
    assert!(has_sound(&fx, "minecraft:entity.player.attack.weak"));
    // The swing reset the strength.
    let p = player(&mut s, pid);
    assert_eq!(crate::survival::state(p).expect("state").melee.ticker, 0);
}

#[test]
fn sweeping_edge_spreads_the_hit() {
    let (mut s, ids, y) = world("sweep", 1);
    let pid = ids[0];
    let sword = enchanted_stack("diamond_sword", &[("sweeping_edge", 3)]);
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), sword);
    let target = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let side = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 1.6));
    let far = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 4.5));
    let hp = |s: &mut TestServer| (health(s, target), health(s, side), health(s, far));
    let (t0, s0, f0) = hp(&mut s);
    let (_, fx) = hit(&mut s, pid, target);
    let (t1, s1, f1) = hp(&mut s);
    assert_eq!(t1, t0 - after_zombie_armor(7.0));
    // One plus three quarters of the base damage.
    assert_eq!(s1, s0 - after_zombie_armor(1.0 + 0.75 * 7.0));
    assert_eq!(f0, f1, "out of the sweep box");
    assert!(has_sound(&fx, "minecraft:entity.player.attack.sweep"));
    let pushed = s.game.entities.get_mut(side).expect("zombie").vel;
    assert!(pushed.x > 0.0, "{pushed:?}");
}

#[test]
fn a_sweep_spares_players_the_attacker_may_not_harm() {
    let (mut s, ids, y) = world("sweep-pvp", 2);
    let (pid, side) = (ids[0], ids[1]);
    let sword = enchanted_stack("diamond_sword", &[("sweeping_edge", 3)]);
    let mut swept = |pvp: bool| {
        let rule = magnetite_command::rules::id::PVP;
        s.game
            .set_rule(rule, magnetite_command::rules::Value::Bool(pvp));
        s.tick();
        ready(&mut s, pid, Vec3::new(0.5, y, 0.5), sword.clone());
        ready(&mut s, side, Vec3::new(2.0, y, 1.6), ItemStack::empty());
        let target = mob(&mut s, "minecraft:cow", Vec3::new(2.0, y, 0.5));
        let before = health(&mut s, side);
        hit(&mut s, pid, target);
        s.tick();
        before - health(&mut s, side)
    };
    assert_eq!(swept(false), 0.0);
    assert!(swept(true) > 0.0);
}

#[test]
fn a_plain_sword_sweeps_for_one() {
    let (mut s, ids, y) = world("sweep-plain", 1);
    let pid = ids[0];
    ready(
        &mut s,
        pid,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("iron_sword", &[]),
    );
    let target = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let side = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 1.6));
    let before = health(&mut s, side);
    hit(&mut s, pid, target);
    assert_lost(&mut s, side, before, after_zombie_armor(1.0));
    // An axe never sweeps.
    ready(
        &mut s,
        pid,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("iron_axe", &[]),
    );
    let before = health(&mut s, side);
    let (_, fx) = hit(&mut s, pid, target);
    assert_eq!(before, health(&mut s, side));
    assert!(has_sound(&fx, "minecraft:entity.player.attack.strong"));
}

#[test]
fn knockback_two_adds_a_full_block_of_push() {
    let (mut s, ids, y) = world("knockback", 1);
    let pid = ids[0];
    let sword = enchanted_stack("wooden_sword", &[("knockback", 2)]);
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), sword);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(2.5, y, 0.5));
    hit(&mut s, pid, cow);
    // The hurt knockback gives four tenths.
    let v = s.game.entities.get_mut(cow).expect("cow").vel;
    assert!((v.x - 1.2).abs() < 1.0e-6, "{v:?}");
    assert!((v.y - 0.4).abs() < 1.0e-6, "{v:?}");
}

#[test]
fn fire_aspect_sets_the_target_alight() {
    let (mut s, ids, y) = world("fire", 1);
    let pid = ids[0];
    let sword = enchanted_stack("iron_sword", &[("fire_aspect", 2)]);
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), sword);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(2.5, y, 0.5));
    hit(&mut s, pid, cow);
    let fire = s
        .game
        .entities
        .get_mut(cow)
        .and_then(|e| e.mob().map(|m| m.x.fire_ticks))
        .expect("cow");
    assert_eq!(fire, 160, "eight seconds for fire aspect two");
}

#[test]
fn a_mace_smash_from_ten_blocks() {
    let (mut s, ids, y) = world("mace", 1);
    let pid = ids[0];
    let mace = enchanted_stack("mace", &[]);
    ready(&mut s, pid, Vec3::new(0.5, y + 2.0, 0.5), mace);
    let p = player(&mut s, pid);
    // A mace swings at six tenths per second.
    assert_eq!(
        crate::combat::strength_delay(p),
        (1.0 / (4.0f64 - 3.4000000953674316) * 20.0) as f32
    );
    p.on_ground = false;
    p.fall_distance = 10.0;
    crate::survival::state(p)
        .expect("state")
        .melee
        .ground_before = false;
    let golem = mob(&mut s, "minecraft:iron_golem", Vec3::new(2.0, y, 0.5));
    let near = mob(&mut s, "minecraft:cow", Vec3::new(4.0, y, 0.5));
    let before = health(&mut s, golem);
    let (_, fx) = hit(&mut s, pid, golem);
    // Six base.
    assert_eq!(before - health(&mut s, golem), (6.0 + 24.0) * 1.5);
    assert!(has_sound(&fx, "minecraft:item.mace.smash_ground_heavy"));
    let p = player(&mut s, pid);
    assert_eq!(p.fall_distance, 0.0, "the smash resets the fall");
    assert_eq!(p.vel.y, 0.009999999776482582);
    let st = crate::survival::state(p).expect("state");
    assert!(st.impulse_at.is_some() && st.impulse_grace == 40);
    // The cow two blocks away is thrown.
    let v = s.game.entities.get_mut(near).expect("cow").vel;
    let power = (3.5 - 2.0) * 0.699999988079071 * 2.0;
    assert!((v.x - power).abs() < 1.0e-9, "{v:?}");
    assert!((v.y - 0.699999988079071).abs() < 1.0e-9, "{v:?}");
}

#[test]
fn density_adds_damage_per_fallen_block() {
    let (mut s, ids, y) = world("density", 1);
    let pid = ids[0];
    let mace = enchanted_stack("mace", &[("density", 5)]);
    ready(&mut s, pid, Vec3::new(0.5, y + 2.0, 0.5), mace);
    let p = player(&mut s, pid);
    p.on_ground = false;
    p.fall_distance = 10.0;
    crate::survival::state(p)
        .expect("state")
        .melee
        .ground_before = false;
    let golem = mob(&mut s, "minecraft:iron_golem", Vec3::new(2.0, y, 0.5));
    let before = health(&mut s, golem);
    hit(&mut s, pid, golem);
    let bonus = (24.0f64 + f64::from(0.5f32 + 0.5 * 4.0) * 10.0) as f32;
    assert_eq!(before - health(&mut s, golem), (6.0 + bonus) * 1.5);
}

#[test]
fn players_share_the_path_and_axes_disable_shields() {
    let (mut s, ids, y) = world("pvp", 2);
    settle(&mut s);
    let (a, b) = (ids[0], ids[1]);
    let sword = enchanted_stack("diamond_sword", &[("sharpness", 5)]);
    ready(&mut s, a, Vec3::new(0.5, y, 0.5), sword);
    ready(
        &mut s,
        b,
        Vec3::new(2.5, y, 0.5),
        enchanted_stack("shield", &[]),
    );
    let before = health(&mut s, b);
    hit(&mut s, a, b);
    assert_eq!(
        before - health(&mut s, b),
        10.0,
        "seven and three, no armor"
    );
    // The second player raises the shield toward the first one.
    let tick = s.game.tick;
    let p = player(&mut s, b);
    p.yaw = 90.0;
    crate::survival::state(p).expect("state").invul = 0;
    crate::interact::raise_shield(p, tick.saturating_sub(10));
    ready(
        &mut s,
        a,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("diamond_axe", &[]),
    );
    let before = health(&mut s, b);
    let (landed, fx) = hit(&mut s, a, b);
    assert!(!landed);
    assert_eq!(before, health(&mut s, b), "the shield took the hit");
    assert!(has_sound(&fx, "minecraft:entity.player.attack.nodamage"));
    assert!(has_sound(&fx, "minecraft:item.shield.break"));
    let tick = s.game.tick;
    assert!(!crate::interact::is_blocking(player(&mut s, b), tick));
}

#[test]
fn a_sword_does_not_disable_a_shield() {
    let (mut s, ids, y) = world("shield-sword", 2);
    settle(&mut s);
    let (a, b) = (ids[0], ids[1]);
    ready(
        &mut s,
        a,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("diamond_sword", &[]),
    );
    ready(
        &mut s,
        b,
        Vec3::new(2.5, y, 0.5),
        enchanted_stack("shield", &[]),
    );
    let tick = s.game.tick;
    let p = player(&mut s, b);
    p.yaw = 90.0;
    crate::interact::raise_shield(p, tick.saturating_sub(10));
    hit(&mut s, a, b);
    assert!(crate::interact::is_blocking(player(&mut s, b), tick));
}

#[test]
fn a_raised_shield_counts_hits_from_every_side() {
    use crate::stats::Kind;
    let (mut s, ids, y) = world("shield-back", 2);
    settle(&mut s);
    let (a, b) = (ids[0], ids[1]);
    let sword = enchanted_stack("diamond_sword", &[]);
    let shield = enchanted_stack("shield", &[]);
    let item = shield.item;
    ready(&mut s, a, Vec3::new(0.5, y, 0.5), sword);
    ready(&mut s, b, Vec3::new(2.5, y, 0.5), shield);
    let used = |s: &mut TestServer| {
        let p = player(s, b).player().expect("a player");
        p.stats.get(Kind::Used, item)
    };
    for (yaw, hurt) in [(90.0, false), (-90.0, true)] {
        let tick = s.game.tick;
        let p = player(&mut s, b);
        p.yaw = yaw;
        crate::survival::state(p).expect("state").invul = 0;
        crate::interact::raise_shield(p, tick.saturating_sub(10));
        let (count, before) = (used(&mut s), health(&mut s, b));
        hit(&mut s, a, b);
        assert_eq!(used(&mut s), count + 1, "turned to {yaw}");
        assert_eq!(health(&mut s, b) < before, hurt, "turned to {yaw}");
    }
}

#[test]
fn a_hit_a_shield_only_halves_pushes_its_holder() {
    let (mut s, names, y) = world("shield-half", 2);
    settle(&mut s);
    let (a, b) = (names[0], names[1]);
    let mut pushes = Vec::new();
    for factor in [0.5, 1.0] {
        let mut shield = enchanted_stack("shield", &[]);
        let Some(ComponentValue::BlocksAttacks(rules)) =
            magnetite_entity::item_info::component(&shield, "blocks_attacks")
        else {
            panic!("no rules")
        };
        let mut rules = rules.clone();
        rules.damage_reductions[0].factor = factor;
        let rules = ComponentValue::BlocksAttacks(rules);
        magnetite_inventory::stack::set_component(&mut shield, "blocks_attacks", rules);
        let tick = s.game.tick;
        crate::interact::raise_shield(player(&mut s, b), tick.saturating_sub(10));
        ready(&mut s, b, Vec3::new(2.5, y, 0.5), shield);
        let sword = enchanted_stack("diamond_sword", &[]);
        ready(&mut s, a, Vec3::new(0.5, y, 0.5), sword);
        let p = player(&mut s, b);
        p.yaw = 90.0;
        crate::survival::state(p).expect("state").invul = 0;
        fake::listen();
        fake::fired();
        hit(&mut s, a, b);
        let told = fake::fired();
        pushes.push(
            told.iter()
                .filter(|(id, p)| {
                    *id == ids::KNOCKBACK && String::from_utf8_lossy(p).contains("SHIELD_BLOCK")
                })
                .count(),
        );
    }
    assert_eq!(pushes, [1, 0]);
}

#[test]
fn breach_strips_armor_from_the_hit() {
    let (mut s, ids, y) = world("breach", 2);
    let (a, b) = (ids[0], ids[1]);
    ready(
        &mut s,
        b,
        Vec3::new(2.5, y, 0.5),
        enchanted_stack("stick", &[]),
    );
    let plate = enchanted_stack("diamond_chestplate", &[]);
    crate::mobs::set_slot(player(&mut s, b), 38, plate);
    crate::survival::equip::sync(player(&mut s, b));
    ready(
        &mut s,
        a,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("diamond_sword", &[]),
    );
    let before = health(&mut s, b);
    hit(&mut s, a, b);
    // Eight armor and two toughness keep a fifth and a bit of seven damage.
    let real = (8.0f32 - 7.0 / (2.0 + 2.0 / 4.0)).clamp(8.0 * 0.2, 20.0);
    assert_lost(&mut s, b, before, 7.0 * (1.0 - real / 25.0));
    // Breach four takes away sixty percent of the armor share.
    let p = player(&mut s, b);
    crate::survival::state(p).expect("state").invul = 0;
    ready(
        &mut s,
        a,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("diamond_sword", &[("breach", 4)]),
    );
    let before = health(&mut s, b);
    hit(&mut s, a, b);
    assert_eq!(before - health(&mut s, b), 7.0);
}

#[test]
fn a_zombie_swings_its_enchanted_sword() {
    let (mut s, _, y) = world("mob-melee", 1);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(0.5, y, 0.5));
    let sword = enchanted_stack("diamond_sword", &[("sharpness", 5), ("fire_aspect", 1)]);
    s.game
        .entities
        .get_mut(z)
        .expect("zombie")
        .set_equipment(0, sword);
    let golem = mob(&mut s, "minecraft:iron_golem", Vec3::new(2.0, y, 0.5));
    let before = health(&mut s, golem);
    // Three for the zombie and six for the sword.
    crate::combat::mob_melee(&mut s.game, z, golem, 9.0);
    assert_eq!(
        before - health(&mut s, golem),
        12.0,
        "sharpness five adds three"
    );
    let fire = s
        .game
        .entities
        .get_mut(golem)
        .and_then(|e| e.mob().map(|m| m.x.fire_ticks))
        .expect("golem");
    assert_eq!(fire, 80, "four seconds for fire aspect one");
}

#[test]
fn attack_strength_follows_ticks_swings_and_item_changes() {
    let (mut s, ids, _) = world("ticker", 1);
    let pid = ids[0];
    let p = player(&mut s, pid);
    let sel = p.player().expect("player").inventory.selected;
    crate::mobs::set_slot(p, sel, enchanted_stack("diamond_sword", &[]));
    s.tick();
    let t = |s: &mut TestServer| {
        crate::survival::state(player(s, pid))
            .expect("state")
            .melee
            .ticker
    };
    // The new sword reset the ticker.
    assert_eq!(t(&mut s), 0);
    for _ in 0..5 {
        s.tick();
    }
    assert_eq!(t(&mut s), 5);
    // Damage on the same item keeps the charge.
    let p = player(&mut s, pid);
    let mut worn = enchanted_stack("diamond_sword", &[]);
    magnetite_entity::enchant_fx::set_damage(&mut worn, 3);
    crate::mobs::set_slot(p, sel, worn);
    s.tick();
    assert_eq!(t(&mut s), 6);
    let p = player(&mut s, pid);
    crate::mobs::set_slot(p, sel, enchanted_stack("iron_axe", &[]));
    s.tick();
    assert_eq!(t(&mut s), 0);
    crate::combat::reset_strength(player(&mut s, pid));
    assert_eq!(t(&mut s), 0);
}

#[test]
fn worn_enchantments_set_movement_attributes() {
    let (mut s, ids, _) = world("worn", 1);
    let pid = ids[0];
    let p = player(&mut s, pid);
    crate::mobs::set_slot(
        p,
        36,
        enchanted_stack("diamond_boots", &[("depth_strider", 3)]),
    );
    crate::mobs::set_slot(
        p,
        37,
        enchanted_stack("diamond_leggings", &[("swift_sneak", 3)]),
    );
    crate::survival::equip::sync(p);
    let st = crate::survival::state(p).expect("state");
    let water = st.attrs.value("water_movement_efficiency");
    assert_eq!(water, f64::from(0.33333334f32 + 0.33333334f32 * 2.0));
    let sneak = st.attrs.value("sneaking_speed");
    assert_eq!(sneak, 0.3 + f64::from(0.15f32 + 0.15f32 * 2.0));
    // Taking the boots off takes the bonus away.
    crate::mobs::set_slot(p, 36, ItemStack::empty());
    crate::survival::equip::sync(p);
    let st = crate::survival::state(p).expect("state");
    assert_eq!(st.attrs.value("water_movement_efficiency"), 0.0);
}

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

fn fill(s: &mut TestServer, from: [i32; 3], to: [i32; 3], block: u32) {
    s.game.with_level(|l| {
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    magnetite_block::set_block(l, [x, y, z], block, 2);
                }
            }
        }
    });
}

// Runs the combat tick of a player against the world blocks and applies what it asked for.
fn combat_tick(s: &mut TestServer, id: i32) {
    let mut fx = Vec::new();
    {
        let reader = crate::explosion::Reader(&s.game.chunks);
        // Safe because the test runs alone.
        let p = unsafe { s.game.entities.get_unchecked(id) }.expect("player");
        crate::combat::player_tick(p, &reader, &mut fx);
    }
    s.game.apply_effects(fx);
}

#[test]
fn soul_speed_runs_over_soul_sand() {
    let (mut s, ids, y) = world("soul", 1);
    let pid = ids[0];
    let floor = y as i32 - 1;
    fill(
        &mut s,
        [-2, floor, -2],
        [2, floor, 2],
        state("minecraft:soul_sand"),
    );
    fill(
        &mut s,
        [5, floor, -2],
        [8, floor, 2],
        state("minecraft:stone"),
    );
    let p = player(&mut s, pid);
    let base = crate::survival::state(p)
        .expect("state")
        .attrs
        .value("movement_speed");
    crate::mobs::set_slot(
        p,
        36,
        enchanted_stack("diamond_boots", &[("soul_speed", 3)]),
    );
    crate::survival::equip::sync(p);
    p.pos = Vec3::new(0.5, y, 0.5);
    p.on_ground = true;
    combat_tick(&mut s, pid);
    let p = player(&mut s, pid);
    let speed = crate::survival::state(p)
        .expect("state")
        .attrs
        .value("movement_speed");
    let bonus = f64::from(0.0405f32 + 0.0105f32 * 2.0);
    assert!((speed - (base + bonus)).abs() < 1.0e-9, "{speed}");
    let st = crate::survival::state(p).expect("state");
    assert_eq!(st.attrs.value("movement_efficiency"), 1.0);
    // Walking on to stone takes the bonus away.
    p.pos = Vec3::new(6.5, y, 0.5);
    combat_tick(&mut s, pid);
    let p = player(&mut s, pid);
    let speed = crate::survival::state(p)
        .expect("state")
        .attrs
        .value("movement_speed");
    assert!((speed - base).abs() < 1.0e-9, "{speed}");
}

#[test]
fn frost_walker_freezes_a_disk_of_water() {
    let (mut s, ids, y) = world("frost", 1);
    let pid = ids[0];
    let surface = y as i32 - 1;
    fill(
        &mut s,
        [-8, surface, -8],
        [8, surface, 8],
        state("minecraft:water"),
    );
    let p = player(&mut s, pid);
    crate::mobs::set_slot(
        p,
        36,
        enchanted_stack("diamond_boots", &[("frost_walker", 2)]),
    );
    crate::survival::equip::sync(p);
    p.pos = Vec3::new(0.5, y, 0.5);
    p.on_ground = true;
    combat_tick(&mut s, pid);
    use magnetite_entity::BlockView;
    let reader = crate::explosion::Reader(&s.game.chunks);
    let ice = |x: i32, z: i32| {
        magnetite_block::state::is(reader.block(x, surface, z), "minecraft:frosted_ice")
    };
    // Radius four for frost walker two.
    assert!(ice(0, 0) && ice(3, 0) && ice(0, -3) && ice(2, 2));
    assert!(!ice(4, 0) && !ice(3, 3), "outside the disk");
}

#[test]
fn spears_stab_instead_of_swinging() {
    assert!(crate::combat::pierces(&enchanted_stack(
        "diamond_spear",
        &[]
    )));
    assert!(!crate::combat::pierces(&enchanted_stack(
        "diamond_sword",
        &[]
    )));
}

pub(super) fn name_of(s: &mut TestServer, id: i32) -> String {
    player(s, id)
        .player()
        .expect("player")
        .link
        .profile
        .name
        .clone()
}

// A wolf tamed by a player.
pub(super) fn pet(s: &mut TestServer, owner: i32, at: Vec3) -> i32 {
    let w = mob(s, "minecraft:wolf", at);
    let uuid = player(s, owner).uuid;
    let e = s.game.entities.get_mut(w).expect("wolf");
    assert!(e.tame(owner));
    e.set_owner_uuid(uuid);
    w
}

#[test]
fn the_sweep_spares_teammates_and_pets() {
    let (mut s, ids, y) = world("sweep-allies", 1);
    let pid = ids[0];
    let sword = enchanted_stack("diamond_sword", &[]);
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), sword);
    let target = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let wolf = pet(&mut s, pid, Vec3::new(2.0, y, 1.6));
    let mate = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, -0.6));
    let plain = mob(&mut s, "minecraft:zombie", Vec3::new(3.0, y, 1.5));
    let me = name_of(&mut s, pid);
    let mate_uuid = s.game.entities.get_mut(mate).expect("zombie").uuid;
    let board = &mut s.game.world.cmd.scoreboard;
    board.add_team("red");
    board.join_team(&me, "red");
    board.join_team(&mate_uuid.to_string(), "red");
    let before: Vec<f32> = [wolf, mate, plain]
        .iter()
        .map(|&id| health(&mut s, id))
        .collect();
    let (_, fx) = hit(&mut s, pid, target);
    assert!(has_sound(&fx, "minecraft:entity.player.attack.sweep"));
    assert_eq!(health(&mut s, wolf), before[0], "the player's own wolf");
    assert_eq!(
        health(&mut s, mate),
        before[1],
        "a zombie on the player's team"
    );
    assert_lost(&mut s, plain, before[2], after_zombie_armor(1.0));
}

#[test]
fn teammates_without_friendly_fire_take_no_hit() {
    let (mut s, ids, y) = world("friendly-fire", 2);
    let (a, b) = (ids[0], ids[1]);
    let sword = enchanted_stack("diamond_sword", &[]);
    ready(&mut s, a, Vec3::new(0.5, y, 0.5), sword);
    player(&mut s, b).pos = Vec3::new(2.5, y, 0.5);
    let names = [name_of(&mut s, a), name_of(&mut s, b)];
    let board = &mut s.game.world.cmd.scoreboard;
    board.add_team("blue");
    board.modify_team("blue", |t| t.friendly_fire = false);
    for n in &names {
        board.join_team(n, "blue");
    }
    let before = health(&mut s, b);
    let (landed, fx) = hit(&mut s, a, b);
    assert!(!landed);
    assert_eq!(health(&mut s, b), before);
    assert!(has_sound(&fx, "minecraft:entity.player.attack.nodamage"));
    // With friendly fire on the hit lands.
    s.game
        .world
        .cmd
        .scoreboard
        .modify_team("blue", |t| t.friendly_fire = true);
    crate::survival::state(player(&mut s, a))
        .expect("state")
        .melee
        .ticker = 100;
    let (landed, _) = hit(&mut s, a, b);
    assert!(landed);
    assert_eq!(health(&mut s, b), before - 7.0);
}

#[test]
fn a_smash_spares_allies_and_the_victims_pets() {
    let (mut s, ids, y) = world("smash-allies", 2);
    let (a, b) = (ids[0], ids[1]);
    let mace = enchanted_stack("mace", &[]);
    ready(&mut s, a, Vec3::new(0.5, y + 2.0, 0.5), mace);
    let p = player(&mut s, a);
    p.on_ground = false;
    p.fall_distance = 3.0;
    crate::survival::state(p)
        .expect("state")
        .melee
        .ground_before = false;
    let victim = player(&mut s, b);
    victim.pos = Vec3::new(2.0, y, 0.5);
    victim.on_ground = true;
    let theirs = pet(&mut s, b, Vec3::new(4.0, y, 0.5));
    let mine = pet(&mut s, a, Vec3::new(2.0, y, 2.5));
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(2.0, y, -1.5));
    hit(&mut s, a, b);
    let vel = |s: &mut TestServer, id: i32| s.game.entities.get_mut(id).expect("mob").vel;
    assert_eq!(vel(&mut s, theirs), Vec3::ZERO, "the victim's wolf");
    assert_eq!(
        vel(&mut s, mine),
        Vec3::ZERO,
        "the attacker's wolf is an ally"
    );
    let v = vel(&mut s, cow);
    assert!(
        v.z < 0.0 && (v.y - 0.699999988079071).abs() < 1.0e-9,
        "{v:?}"
    );
}

// An explode effect of a data pack enchantment fired at a spot by a player.
fn blast(s: &mut TestServer, by: i32, at: Vec3, extra: serde_json::Value) {
    let mut effect = serde_json::json!({
        "type": "minecraft:explode",
        "radius": 3.0,
        "block_interaction": "none",
        "small_particle": {"type": "minecraft:explosion"},
        "large_particle": {"type": "minecraft:explosion_emitter"},
        "sound": "minecraft:entity.generic.explode"
    });
    for (k, v) in extra.as_object().expect("object") {
        effect[k] = v.clone();
    }
    let fired = magnetite_entity::enchant_fx::Fired {
        effect,
        level: 1,
        target: by,
        pos: at,
        owner: Some(by),
        slot: Some("mainhand"),
        item: 0,
    };
    crate::combat::apply_fired(&mut s.game, fired);
}

#[test]
fn an_explode_effect_with_a_damage_type_hurts_like_an_explosion() {
    let (mut s, ids, y) = world("explode", 1);
    let pid = ids[0];
    player(&mut s, pid).pos = Vec3::new(-20.5, y, 0.5);
    let at = Vec3::new(0.5, y + 1.0, 0.5);
    let golem = mob(&mut s, "minecraft:iron_golem", Vec3::new(2.5, y, 0.5));
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(0.5, y, 2.5));
    let (before, cow_hp) = (health(&mut s, golem), health(&mut s, cow));
    // Without a damage type it only pushes.
    blast(&mut s, pid, at, serde_json::json!({}));
    assert_eq!(health(&mut s, golem), before);
    assert_eq!(health(&mut s, cow), cow_hp);
    let v = s.game.entities.get_mut(cow).expect("cow").vel;
    assert!(v.z > 0.0, "{v:?}");
    // With one it deals the vanilla amount for the distance and exposure.
    let b = s.game.entities.get_mut(golem).expect("golem").bbox();
    let seen = crate::explosion::seen_percent(&crate::explosion::Reader(&s.game.chunks), at, &b);
    let gp = s.game.entities.get_mut(golem).expect("golem").pos;
    let dist = gp.distance_sqr(at).sqrt() / 6.0;
    let pow = (1.0 - dist) * f64::from(seen);
    let amount = ((pow * pow + pow) / 2.0 * 7.0 * 6.0 + 1.0) as f32;
    blast(
        &mut s,
        pid,
        at,
        serde_json::json!({"damage_type": "minecraft:explosion"}),
    );
    assert_lost(&mut s, golem, before, amount);
}

#[test]
fn an_explode_effect_breaks_blocks_unless_they_are_immune() {
    let (mut s, ids, y) = world("explode-blocks", 1);
    let pid = ids[0];
    player(&mut s, pid).pos = Vec3::new(-20.5, y, 0.5);
    let floor = y as i32;
    fill(
        &mut s,
        [-2, floor, -2],
        [2, floor, 2],
        state("minecraft:stone"),
    );
    let at = Vec3::new(0.5, y + 1.0, 0.5);
    let stone = |s: &mut TestServer| {
        use magnetite_entity::BlockView;
        let reader = crate::explosion::Reader(&s.game.chunks);
        (-2..=2)
            .flat_map(|x| (-2..=2).map(move |z| (x, z)))
            .filter(|&(x, z)| {
                magnetite_block::state::is(reader.block(x, floor, z), "minecraft:stone")
            })
            .count()
    };
    let immune =
        serde_json::json!({"block_interaction": "block", "immune_blocks": "minecraft:stone"});
    blast(&mut s, pid, at, immune);
    assert_eq!(stone(&mut s), 25, "immune stone stops the rays");
    blast(
        &mut s,
        pid,
        at,
        serde_json::json!({"block_interaction": "block"}),
    );
    assert!(stone(&mut s) < 25, "the blast broke stone");
}

#[test]
fn a_data_pack_enchantment_adds_its_damage_to_a_hit() {
    let def = serde_json::json!({
        "description": {"text": "Brutal"},
        "supported_items": "#minecraft:enchantable/sword",
        "weight": 1,
        "max_level": 2,
        "min_cost": {"base": 1, "per_level_above_first": 10},
        "max_cost": {"base": 21, "per_level_above_first": 10},
        "anvil_cost": 1,
        "slots": ["mainhand"],
        "effects": {"minecraft:damage": [{"effect": {"type": "minecraft:add", "value": 4.0}}]}
    });
    magnetite_data::network::add_pack_entry(
        "minecraft:enchantment",
        "combat_test:brutal",
        def,
        &[10, 0],
    )
    .expect("registry");
    let (mut s, ids, y) = world("pack-enchant", 1);
    let pid = ids[0];
    let sword = enchanted_stack("iron_axe", &[("combat_test:brutal", 1)]);
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), sword);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let before = health(&mut s, z);
    let (_, fx) = hit(&mut s, pid, z);
    // Nine for the iron axe and four from the pack enchantment.
    assert_lost(&mut s, z, before, after_zombie_armor(9.0 + 4.0));
    let sparks = fx.iter().any(|f| match f {
        Effect::Tracking { id, packet } => *id == pid && packet.last() == Some(&2),
        _ => false,
    });
    assert!(sparks);
}

// Runs the enchantment tick of a mob against the world blocks and applies what it asked for.
fn mob_worn_tick(s: &mut TestServer, id: i32) {
    let mut fx = Vec::new();
    {
        let reader = crate::explosion::Reader(&s.game.chunks);
        // Safe because the test runs alone.
        let e = unsafe { s.game.entities.get_unchecked(id) }.expect("mob");
        crate::combat::mob_tick(e, &reader, &mut fx);
    }
    s.game.apply_effects(fx);
}

#[test]
fn plugins_may_refuse_the_ice_and_snow_of_mobs() {
    use magnetite_block::state::default_of;
    let (mut s, _, y) = world("mob-forms", 1);
    let surface = y as i32 - 1;
    let water = state("minecraft:water");
    fill(&mut s, [-2, surface, -2], [2, surface, 2], water);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(0.5, y, 0.5));
    let boots = enchanted_stack("diamond_boots", &[("frost_walker", 1)]);
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.set_equipment(2, boots);
    let golem = mob(&mut s, "minecraft:snow_golem", Vec3::new(6.5, y, 0.5));
    let trail = GameOp::PlaceSnow {
        pos: [6, y as i32, 0],
        by: golem,
    };
    let formed = |s: &mut TestServer, x: f64| {
        s.game.entities.get_mut(z).expect("zombie").pos.x = x;
        mob_worn_tick(s, z);
        s.game.game_op(trail);
        let fired = fake::fired();
        let asked = |id: i32| {
            let form = fired.iter().filter(|f| f.0 == ids::BLOCK_FORM);
            form.filter(|f| f.1.windows(4).any(|w| w == id.to_le_bytes()))
                .count()
        };
        assert!(asked(z) > 0 && asked(golem) > 0);
        let ice = s.game.bs([0, surface, 0]) == default_of("minecraft:frosted_ice");
        let snow = s.game.bs([6, y as i32, 0]) == default_of("minecraft:snow");
        (ice, snow)
    };
    fake::listen();
    fake::fired();
    fake::answer(ids::BLOCK_FORM, vec![CANCELLED]);
    assert_eq!(formed(&mut s, 0.5), (false, false));
    fake::clear_answers();
    assert_eq!(formed(&mut s, 1.5), (true, true));
}

#[test]
fn mobs_wear_depth_strider_and_frost_walker() {
    let (mut s, _, y) = world("mob-worn", 1);
    let surface = y as i32 - 1;
    fill(
        &mut s,
        [-8, surface, -8],
        [8, surface, 8],
        state("minecraft:water"),
    );
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(0.5, y, 0.5));
    let boots = enchanted_stack(
        "diamond_boots",
        &[("frost_walker", 2), ("depth_strider", 3)],
    );
    s.game
        .entities
        .get_mut(z)
        .expect("zombie")
        .set_equipment(2, boots);
    mob_worn_tick(&mut s, z);
    let water = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(z).expect("zombie");
        e.mob_attribute("water_movement_efficiency")
            .map_or(0.0, |(_, v)| v)
    };
    assert_eq!(
        water(&mut s),
        f64::from(0.33333334f32 + 0.33333334f32 * 2.0)
    );
    use magnetite_entity::BlockView;
    let reader = crate::explosion::Reader(&s.game.chunks);
    let ice = |x: i32, z: i32| {
        magnetite_block::state::is(reader.block(x, surface, z), "minecraft:frosted_ice")
    };
    assert!(
        ice(0, 0) && ice(3, 0) && !ice(4, 0),
        "frost walker two on a zombie"
    );
    // Taking the boots off takes the bonus away and a bare mob costs nothing more.
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.set_equipment(2, ItemStack::empty());
    mob_worn_tick(&mut s, z);
    assert_eq!(water(&mut s), 0.0);
    let e = s.game.entities.get_mut(z).expect("zombie");
    assert!(e.mob().is_some_and(|m| m.x.equip.worn.is_none()));
}

#[test]
fn a_kill_opens_the_whole_inventory_of_the_killer_to_slots_entries() {
    let (mut s, ids, y) = world("kill-slots", 1);
    let pid = ids[0];
    let slots = |who: &str| {
        serde_json::json!({"rolls": 1, "entries": [{
            "type": "minecraft:slots",
            "slot_source": {"type": "minecraft:slot_range", "source": who, "slots": "inventory.4"}
        }]})
    };
    let table = serde_json::json!({"pools": [slots("attacker"), slots("attacking_player")]});
    let emerald = magnetite_inventory::stack::item_id("minecraft:emerald");
    let mut found = Vec::new();
    // Another test server may load its own tables meanwhile.
    for _ in 0..20 {
        ready(
            &mut s,
            pid,
            Vec3::new(0.5, y, 0.5),
            enchanted_stack("diamond_sword", &[]),
        );
        let p = player(&mut s, pid).player_mut().expect("player");
        p.inventory.slots[13] = ItemStack::new(emerald, 5);
        let cow = mob(&mut s, "minecraft:cow", Vec3::new(2.5, y, 0.5));
        let e = s.game.entities.get_mut(cow).expect("cow");
        e.set_death_loot_table(Some("test:killer_slots"));
        e.mob_mut().expect("mob").health = 1.0;
        let tables = [("test:killer_slots".to_string(), table.clone())];
        magnetite_entity::set_pack_loot_tables(tables.into());
        hit(&mut s, pid, cow);
        found = s
            .game
            .entities
            .ids()
            .into_iter()
            .filter_map(|id| Some(s.game.ent(id)?.item()?.stack.clone()))
            .filter(|i| i.item == emerald)
            .map(|i| i.count)
            .collect();
        if !found.is_empty() {
            break;
        }
    }
    assert_eq!(
        found,
        [5, 5],
        "once for the attacker and once for the player"
    );
}

#[test]
fn only_operators_break_stands_and_frames_at_the_spawn() {
    let (mut s, ids, y) = world("spawn-stand", 2);
    settle(&mut s);
    s.game.config.spawn_protection = 16;
    let boss = s.game.views[&ids[1]].link.clone();
    s.game.lists.lock().op(magnetite_command::lists::Profile {
        uuid: boss.uuid(),
        name: boss.profile.name.clone(),
    });
    let [x, z] = s.game.spawn_shield().1.map(|v| f64::from(v) + 0.5);
    let stand = mob(&mut s, "minecraft:armor_stand", Vec3::new(x + 1.0, y, z));
    let mut strike = |id: i32| {
        for _ in 0..2 {
            ready(&mut s, id, Vec3::new(x, y, z), ItemStack::empty());
            hit(&mut s, id, stand);
        }
        s.game.entities.get(stand).is_none_or(|e| e.removed)
    };
    assert!(!strike(ids[0]));
    assert!(strike(ids[1]));
    let nether = s
        .game
        .with_dim(magnetite_data::dims::NETHER, |g| g.spawn_shield().0);
    assert_eq!(nether, Some(0), "other worlds have no protection");
}

#[test]
fn a_crowd_hurts_players() {
    let (mut s, ids, y) = world("player-crowd", 1);
    settle(&mut s);
    s.game.run_console_capture("gamerule max_entity_cramming 4");
    ready(&mut s, ids[0], Vec3::new(0.5, y, 0.5), ItemStack::empty());
    // The crowd must not kill the pigs first.
    let pig = format!("summon pig 0.5 {y} 0.5 {{NoAI:1b,Invulnerable:1b}}");
    for _ in 0..6 {
        s.game.run_console_capture(&pig);
    }
    let full = health(&mut s, ids[0]);
    let hurt = (0..300).any(|_| {
        s.tick();
        health(&mut s, ids[0]) < full
    });
    assert!(hurt);
}

#[test]
fn plugins_hear_which_player_breaks_a_frame() {
    let (mut s, ids, y) = world("frame-hit", 1);
    let a = ids[0];
    ready(&mut s, a, Vec3::new(0.5, y, 0.5), ItemStack::empty());
    let frame = s
        .game
        .summon("minecraft:item_frame", [1.5, y + 1.0, 0.5])
        .expect("a frame");
    fake::listen();
    fake::fired();
    hit(&mut s, a, frame);
    let told = fake::fired();
    let broken = told
        .iter()
        .find(|(id, _)| *id == magnetite_entity::plugin_hooks::ids::HANGING)
        .expect("a hanging event");
    let text = String::from_utf8_lossy(&broken.1);
    assert!(text.contains("minecraft:player"), "{text}");
}
