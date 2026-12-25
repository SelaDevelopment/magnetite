// In process checks of melee combat and enchantment effects with vanilla numbers.

use super::{Arena, player_attack};
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{Aabb, Effect, GameOp, Vec3};
use magnetite_protocol::types::ItemStack;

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

pub(super) fn name_of(s: &mut TestServer, id: i32) -> String {
    player(s, id)
        .player()
        .expect("player")
        .link
        .profile
        .name
        .clone()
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
