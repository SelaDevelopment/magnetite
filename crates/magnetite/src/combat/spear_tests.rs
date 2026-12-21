// In process checks of spears.

use super::Arena;
use super::spear::{self, charge_tick, condition_holds, stab};
use super::tests::{after_zombie_armor, has_sound, health, mob, player, ready, world};
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{Aabb, Effect, Vec3};
use magnetite_protocol::packets::play::{EntityEvent, SwingAnimation};
use magnetite_protocol::{Decode, Packet};

// Runs work for a player with the whole world as the arena.
pub(super) fn with_arena(
    s: &mut TestServer,
    id: i32,
    f: impl FnOnce(&Arena<'_>, &mut GameEntity, &mut Vec<Effect>),
) -> Vec<Effect> {
    let mut fx = Vec::new();
    {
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
        // Safe because the test runs alone and the work never borrows the player twice.
        let p = unsafe { game.entities.get_unchecked(id) }.expect("player");
        f(&arena, p, &mut fx);
    }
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
    kept
}

// Packets of one kind the effects sent to trackers.
fn tracked<P: Packet + Decode>(fx: &[Effect]) -> Vec<P> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Tracking { packet, .. } => {
                let mut r = packet.as_slice();
                let id = magnetite_protocol::read_varint(&mut r).ok()?;
                (id == P::ID).then_some(())?;
                P::decode(&mut r).ok()
            }
            _ => None,
        })
        .collect()
}

fn ticker(s: &mut TestServer, id: i32) -> i32 {
    crate::survival::state(player(s, id))
        .expect("state")
        .melee
        .ticker
}

#[test]
fn a_spear_stabs_everything_along_its_reach() {
    let (mut s, ids, y) = world("spear-stab", 1);
    let pid = ids[0];
    ready(
        &mut s,
        pid,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("iron_spear", &[]),
    );
    // Too close for the two block minimum reach.
    let near = mob(&mut s, "minecraft:zombie", Vec3::new(1.2, y, 0.5));
    let mid = mob(&mut s, "minecraft:zombie", Vec3::new(3.0, y, 0.5));
    let far = mob(&mut s, "minecraft:zombie", Vec3::new(4.3, y, 0.5));
    let out = mob(&mut s, "minecraft:zombie", Vec3::new(6.0, y, 0.5));
    let before: Vec<f32> = [near, mid, far, out]
        .iter()
        .map(|&z| health(&mut s, z))
        .collect();
    let a = player(&mut s, pid);
    let r = spear::reach(a, &super::main_hand(a));
    let along = with_arena(&mut s, pid, |a, p, _| {
        let mut hit = spear::hits_along(a, p, &r);
        hit.sort_unstable();
        assert_eq!(hit, vec![mid, far]);
    });
    assert!(along.is_empty());
    let fx = with_arena(&mut s, pid, stab);
    // One for the hand and two for the iron spear.
    let lost = after_zombie_armor(3.0);
    assert_eq!(health(&mut s, near), before[0]);
    assert_eq!(health(&mut s, mid), before[1] - lost);
    assert_eq!(health(&mut s, far), before[2] - lost);
    assert_eq!(health(&mut s, out), before[3]);
    // Both are knocked away from the player along x.
    for z in [mid, far] {
        let v = s.game.entities.get_mut(z).expect("zombie").vel;
        assert!(v.x > 0.3, "{v:?}");
    }
    assert!(has_sound(&fx, "minecraft:item.spear.hit"));
    // The attack sound and the stab swing go to the others.
    let swings: Vec<SwingAnimation> = tracked(&fx);
    assert_eq!(swings.len(), 1);
    assert_eq!((swings[0].kind, swings[0].duration), (2, 19));
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Tracking { packet, .. }
        if magnetite_protocol::read_varint(&mut packet.as_slice()).ok()
            == Some(<magnetite_protocol::packets::play::Sound as Packet>::ID)))
    );
    assert_eq!(ticker(&mut s, pid), 0, "the stab resets the charge");
    // The spear wore once per entity it hit.
    let held = super::main_hand(player(&mut s, pid));
    assert_eq!(magnetite_entity::item_info::damage(&held), 2);
}

#[test]
fn a_weak_stab_does_nothing() {
    let (mut s, ids, y) = world("spear-weak", 1);
    let pid = ids[0];
    ready(
        &mut s,
        pid,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("iron_spear", &[]),
    );
    // Nineteen ticks fill an iron spear.
    crate::survival::state(player(&mut s, pid))
        .expect("state")
        .melee
        .ticker = 5;
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(3.0, y, 0.5));
    let before = health(&mut s, z);
    let fx = with_arena(&mut s, pid, stab);
    assert_eq!(health(&mut s, z), before);
    assert!(fx.is_empty());
    assert_eq!(ticker(&mut s, pid), 5);
}

#[test]
fn kinetic_conditions_need_time_speed_and_relative_speed() {
    let c = Some((50, 11.0, 0.0));
    assert!(condition_holds(c, 50, 11.0, 0.0, 1.0));
    assert!(!condition_holds(c, 51, 11.0, 0.0, 1.0), "past its duration");
    assert!(!condition_holds(c, 10, 10.9, 0.0, 1.0), "too slow");
    // Mobs need a fifth of the speed.
    assert!(condition_holds(c, 10, 2.2, 0.0, 0.2));
    let d = Some((225, 0.0, 4.6));
    assert!(condition_holds(d, 0, 0.0, 4.6, 1.0));
    assert!(
        !condition_holds(d, 0, 20.0, 4.5, 1.0),
        "the target keeps up"
    );
    assert!(
        !condition_holds(None, 0, 20.0, 20.0, 1.0),
        "no condition never holds"
    );
}

// A player charging an iron spear along x at a speed in blocks per second.
fn charging(s: &mut TestServer, id: i32, y: f64, speed: f64) {
    ready(
        s,
        id,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("iron_spear", &[]),
    );
    let tick = s.game.tick;
    let p = player(s, id);
    crate::interact::hold_use(p, 0, tick);
    let st = crate::survival::state(p).expect("state");
    st.melee.known_movement = Vec3::new(speed / 20.0, 0.0, 0.0);
    st.melee.stabbed.clear();
}

fn charge(s: &mut TestServer, id: i32, used: i32) -> Vec<Effect> {
    let spear = super::main_hand(player(s, id));
    with_arena(s, id, |a, p, fx| charge_tick(a, p, &spear, 0, used, fx))
}

#[test]
fn a_fast_charge_damages_knocks_back_once_per_contact() {
    let (mut s, ids, y) = world("spear-charge", 1);
    let pid = ids[0];
    charging(&mut s, pid, y, 12.0);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let before = health(&mut s, z);
    // Inside the twelve tick delay nothing happens.
    charge(&mut s, pid, 11);
    assert_eq!(health(&mut s, z), before);
    let fx = charge(&mut s, pid, 22);
    // The base attack damage of one and the floor of twelve times ninety five hundredths.
    assert_eq!(health(&mut s, z), before - after_zombie_armor(1.0 + 11.0));
    let v = s.game.entities.get_mut(z).expect("zombie").vel;
    assert!(v.x > 0.3, "{v:?}");
    let events: Vec<EntityEvent> = tracked(&fx);
    assert!(events.iter().any(|e| e.entity_id == pid && e.event == 2));
    // The same zombie is spared for the ten tick contact cooldown.
    let after = health(&mut s, z);
    let fx = charge(&mut s, pid, 23);
    assert_eq!(health(&mut s, z), after);
    assert!(tracked::<EntityEvent>(&fx).is_empty());
}

#[test]
fn a_slow_or_late_charge_does_nothing() {
    let (mut s, ids, y) = world("spear-slow", 1);
    let pid = ids[0];
    // Four blocks per second is below every condition of an iron spear.
    charging(&mut s, pid, y, 4.0);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let before = health(&mut s, z);
    charge(&mut s, pid, 30);
    assert_eq!(health(&mut s, z), before);
    let v = s.game.entities.get_mut(z).expect("zombie").vel;
    assert_eq!(v.x, 0.0);
    // Fast but after every duration ran out.
    charging(&mut s, pid, y, 12.0);
    let late = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let before = health(&mut s, late);
    charge(&mut s, pid, 12 + 226);
    assert_eq!(health(&mut s, late), before);
    // Past the knockback duration the damage still lands.
    charging(&mut s, pid, y, 12.0);
    let hurt = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let before = health(&mut s, hurt);
    charge(&mut s, pid, 12 + 200);
    assert_eq!(health(&mut s, hurt), before - after_zombie_armor(12.0));
    // Six blocks per second deals the floor of five point seven on top of the base.
    charging(&mut s, pid, y, 6.0);
    let six = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let before = health(&mut s, six);
    charge(&mut s, pid, 12 + 100);
    assert_eq!(health(&mut s, six), before - after_zombie_armor(1.0 + 5.0));
    // A target running away at two blocks per second only gets knocked back.
    charging(&mut s, pid, y, 6.0);
    let away = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let runner = s.game.entities.get_mut(away).expect("zombie");
    runner.old_pos = runner.pos - Vec3::new(0.1, 0.0, 0.0);
    let before = health(&mut s, away);
    charge(&mut s, pid, 12 + 100);
    assert_eq!(health(&mut s, away), before);
    let v = s.game.entities.get_mut(away).expect("zombie").vel;
    assert!(v.x > 0.3, "{v:?}");
}

#[test]
fn a_charge_spares_a_teammate_without_friendly_fire() {
    let (mut s, ids, y) = world("spear-team", 2);
    let (a, b) = (ids[0], ids[1]);
    charging(&mut s, a, y, 12.0);
    let p = player(&mut s, b);
    p.pos = Vec3::new(3.5, y, 0.5);
    let names: Vec<String> = [a, b]
        .iter()
        .map(|&id| {
            player(&mut s, id)
                .player()
                .expect("player")
                .link
                .profile
                .name
                .clone()
        })
        .collect();
    let board = &mut s.game.world.cmd.scoreboard;
    board.add_team("blue");
    board.modify_team("blue", |t| t.friendly_fire = false);
    for n in &names {
        board.join_team(n, "blue");
    }
    let before = health(&mut s, b);
    charge(&mut s, a, 22);
    assert_eq!(health(&mut s, b), before);
}

// A husk charging along x at a speed in blocks per second.
fn charging_mob(s: &mut TestServer, y: f64, speed: f64) -> i32 {
    let id = mob(s, "minecraft:husk", Vec3::new(0.5, y, 0.5));
    let e = s.game.entities.get_mut(id).expect("husk");
    e.set_equipment(0, enchanted_stack("iron_spear", &[]));
    e.yaw = -90.0;
    e.head_yaw = -90.0;
    e.pitch = 0.0;
    e.old_pos = e.pos - Vec3::new(speed / 20.0, 0.0, 0.0);
    e.mob_mut().expect("mob").x.charge = Some(Box::default());
    id
}

#[test]
fn a_charging_mob_needs_a_fifth_of_the_speed_and_hits_once_per_contact() {
    let (mut s, _, y) = world("spear-mob", 1);
    let husk = charging_mob(&mut s, y, 2.0);
    let target = mob(&mut s, "minecraft:villager", Vec3::new(2.4, y, 0.5));
    let before = health(&mut s, target);
    crate::combat::mob_charge(&mut s.game, husk, 11);
    assert_eq!(
        health(&mut s, target),
        before,
        "the weapon is not ready yet"
    );
    crate::combat::mob_charge(&mut s.game, husk, 12);
    // The base attack damage of three and the floor of two times ninety five hundredths.
    assert_eq!(health(&mut s, target), before - 4.0);
    let v = s.game.entities.get_mut(target).expect("villager").vel;
    assert!(v.x > 0.2, "{v:?}");
    let after = health(&mut s, target);
    crate::combat::mob_charge(&mut s.game, husk, 13);
    assert_eq!(health(&mut s, target), after);
    // Standing still it does nothing.
    let idle = charging_mob(&mut s, y, 0.0);
    let other = mob(&mut s, "minecraft:villager", Vec3::new(2.4, y, 0.5));
    crate::combat::mob_charge(&mut s.game, idle, 40);
    assert_eq!(health(&mut s, other), before);
}

#[test]
fn a_charging_mob_throws_riders_off() {
    let (mut s, _, y) = world("spear-rider", 1);
    let husk = charging_mob(&mut s, y, 4.0);
    let cart = s
        .game
        .summon("minecraft:minecart", [2.4, y, 0.5])
        .expect("cart");
    let rider = mob(&mut s, "minecraft:villager", Vec3::new(2.4, y, 0.5));
    let names = [rider, cart].map(|id| s.game.entities.get(id).expect("entity").uuid.to_string());
    let (n, out) = s
        .game
        .run_console_capture(&format!("ride {} mount {}", names[0], names[1]));
    assert!(n > 0, "{out}");
    assert_eq!(
        s.game.entities.get(rider).and_then(|e| e.vehicle),
        Some(cart)
    );
    crate::combat::mob_charge(&mut s.game, husk, 12);
    assert_eq!(s.game.entities.get(rider).and_then(|e| e.vehicle), None);
}

#[test]
fn a_spear_passes_invulnerable_entities_by() {
    let (mut s, ids, y) = world("spear-spares", 1);
    let pid = ids[0];
    let spear = enchanted_stack("iron_spear", &[]);
    ready(&mut s, pid, Vec3::new(0.5, y, 0.5), spear);
    let near = mob(&mut s, "minecraft:zombie", Vec3::new(3.0, y, 0.5));
    let far = mob(&mut s, "minecraft:zombie", Vec3::new(4.3, y, 0.5));
    let marked = s.game.entities.get_mut(near).expect("zombie");
    marked.mob_mut().expect("a mob").invulnerable = true;
    let a = player(&mut s, pid);
    let r = spear::reach(a, &super::main_hand(a));
    with_arena(&mut s, pid, |a, p, _| {
        assert_eq!(spear::hits_along(a, p, &r), vec![far]);
    });
}
