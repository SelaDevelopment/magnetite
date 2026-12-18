// In process checks of mob swings.

use super::tests::{health, mob, player, world};
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{BlockView, Effect, SplashHit, Vec3};
use magnetite_protocol::packets::play::{EntityEvent, SwingAnimation};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_protocol::{Decode, Packet};

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

fn stack(name: &str) -> ItemStack {
    enchanted_stack(name, &[])
}

// Packets of one kind the first player was sent.
fn sent<P: Packet + Decode>(s: &mut TestServer) -> Vec<P> {
    s.packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == P::ID).then_some(())?;
            P::decode(&mut r).ok()
        })
        .collect()
}

// Packets of one kind in a list of effects.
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

#[test]
fn swings_take_the_animation_of_the_held_item() {
    let spear = stack("diamond_spear");
    let p = crate::combat::swing_packet(7, 0, &spear, true);
    assert_eq!((p.id, p.hand, p.kind, p.duration), (7, 0, 2, 21), "a stab");
    // Using a spear on a block swings with the plain interact animation.
    let p = crate::combat::swing_packet(7, 1, &spear, false);
    assert_eq!((p.hand, p.kind, p.duration), (1, 1, 6));
    let p = crate::combat::swing_packet(7, 0, &stack("diamond_sword"), true);
    assert_eq!((p.kind, p.duration), (1, 6), "a whack");
    let p = crate::combat::swing_packet(7, 0, &ItemStack::empty(), true);
    assert_eq!((p.kind, p.duration), (1, 6), "the bare hand");
    // A patched component wins over the default one.
    let mut custom = stack("diamond_sword");
    let id = magnetite_data::registries::DATA_COMPONENT_TYPE
        .id("attack_animation")
        .expect("component") as i32;
    custom
        .components
        .added
        .push(magnetite_protocol::types::TypedComponent {
            kind: id,
            value: ComponentValue::Swing(magnetite_protocol::types::SwingAnimation {
                kind: 0,
                duration: 9,
            }),
        });
    let p = crate::combat::swing_packet(7, 0, &custom, true);
    assert_eq!((p.kind, p.duration), (0, 9), "no animation");
}

#[test]
fn a_zombie_swings_its_sword_before_the_hit() {
    let (mut s, ids, y) = world("mob-swing", 1);
    let pid = ids[0];
    let at = player(&mut s, pid).pos;
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(at.x + 1.2, y, at.z));
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.set_equipment(0, stack("diamond_sword"));
    let before = health(&mut s, pid);
    let mut swings = Vec::new();
    for _ in 0..240 {
        // The player stays put and in reach.
        let p = player(&mut s, pid);
        p.pos = at;
        s.tick();
        swings.extend(
            sent::<SwingAnimation>(&mut s)
                .into_iter()
                .filter(|w| w.id == z),
        );
        if !swings.is_empty() && health(&mut s, pid) < before {
            break;
        }
    }
    assert!(!swings.is_empty(), "the zombie swung");
    assert_eq!(
        (swings[0].hand, swings[0].kind, swings[0].duration),
        (0, 1, 6)
    );
    assert!(health(&mut s, pid) < before, "and the hit landed");
}

#[test]
fn burning_time_scales_how_long_a_mob_burns() {
    let (mut s, _, y) = world("mob-burn", 1);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(0.5, y, 0.5));
    let fire = |s: &mut TestServer| {
        s.game
            .entities
            .get_mut(z)
            .and_then(|e| e.mob().map(|m| m.x.fire_ticks))
            .expect("zombie")
    };
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.ignite(100);
    assert_eq!(fire(&mut s), 100, "a plain mob burns the full time");
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.ignite(40);
    assert_eq!(fire(&mut s), 100, "a shorter fire never shortens it");
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.mob_mut().expect("mob").x.fire_ticks = 0;
    assert!(e.set_mob_attribute_base("burning_time", 1.5));
    e.ignite(5);
    assert_eq!(fire(&mut s), 8, "seven and a half rounds up");
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.mob_mut().expect("mob").x.fire_ticks = 0;
    assert!(e.set_mob_attribute_base("burning_time", 0.5));
    // Fire aspect one sets four seconds.
    super::effects::ignite(&mut s.game, z, 4.0);
    assert_eq!(fire(&mut s), 40);
    // A mob that never burns stays out.
    let blaze = mob(&mut s, "minecraft:blaze", Vec3::new(3.5, y, 0.5));
    let e = s.game.entities.get_mut(blaze).expect("blaze");
    e.ignite(100);
    assert_eq!(e.mob().map(|m| m.x.fire_ticks), Some(0));
}

#[test]
fn burning_time_scales_how_long_a_player_burns() {
    let (mut s, ids, _) = world("player-burn", 1);
    let p = player(&mut s, ids[0]);
    crate::survival::hazards::ignite_for_seconds(p, 8.0);
    assert_eq!(crate::survival::state(p).expect("state").fire_ticks, 160);
    let st = crate::survival::state(p).expect("state");
    st.fire_ticks = 0;
    st.attrs.set_base("burning_time", 0.15);
    crate::survival::hazards::ignite_for_seconds(p, 8.0);
    assert_eq!(crate::survival::state(p).expect("state").fire_ticks, 24);
}

// Water up to a level with stone below.
struct Pool {
    top: i32,
    floor: i32,
}

impl BlockView for Pool {
    fn block(&self, _: i32, y: i32, _: i32) -> u32 {
        if y < self.floor {
            state("stone")
        } else if y < self.top {
            state("water")
        } else {
            0
        }
    }
}

fn air(e: &mut GameEntity) -> i32 {
    crate::survival::state(e).expect("state").air
}

// One environment tick of a player in the pool.
fn breathe(e: &mut GameEntity, pool: &Pool, tick: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    crate::survival::hazards::environment(e, pool, tick, false, &mut fx);
    fx
}

#[test]
fn a_player_under_water_loses_air_and_drowns_with_bubbles() {
    let (mut s, ids, _) = world("player-drown", 1);
    let pid = ids[0];
    let pool = Pool { top: 70, floor: 60 };
    let p = player(&mut s, pid);
    p.pos = Vec3::new(0.5, 62.0, 0.5);
    let before = crate::survival::state(p).expect("state").health;
    breathe(p, &pool, 1);
    assert_eq!(air(p), 299, "one less each tick");
    crate::survival::state(p).expect("state").air = -19;
    let fx = breathe(p, &pool, 2);
    assert_eq!(air(p), 0, "the air starts over after the hit");
    let events: Vec<EntityEvent> = tracked(&fx);
    assert!(events.iter().any(|e| e.entity_id == pid && e.event == 67));
    let after = crate::survival::state(p).expect("state").health;
    assert_eq!(before - after, 2.0, "two points of drowning");
    // Out of the water the air comes back four at a time.
    p.pos = Vec3::new(0.5, 71.0, 0.5);
    breathe(p, &pool, 30);
    assert_eq!(air(p), 4);
}

#[test]
fn respiration_and_water_breathing_spare_the_air() {
    let (mut s, ids, _) = world("player-respire", 1);
    let pid = ids[0];
    let pool = Pool { top: 70, floor: 60 };
    let p = player(&mut s, pid);
    p.pos = Vec3::new(0.5, 62.0, 0.5);
    // Respiration three gives an oxygen bonus of three.
    crate::survival::state(p)
        .expect("state")
        .attrs
        .set_base("oxygen_bonus", 3.0);
    for t in 0..400 {
        breathe(p, &pool, 100 + t);
    }
    let lost = 300 - air(p);
    assert!((60..=140).contains(&lost), "lost {lost} of 400");
    crate::survival::state(p)
        .expect("state")
        .attrs
        .set_base("oxygen_bonus", 0.0);
    crate::survival::state(p).expect("state").air = 100;
    let breathing =
        crate::survival::effects::ActiveEffect::named("water_breathing", 0, 200).expect("effect");
    let mut fx = Vec::new();
    let why = magnetite_entity::entity_events::EffectCause::of(
        magnetite_entity::entity_events::cause::UNKNOWN,
    );
    crate::survival::effects::add_effect(p, breathing, why, 600, &mut fx);
    breathe(p, &pool, 601);
    assert_eq!(air(p), 104, "water breathing refills under water");
    crate::survival::effects::clear_effects(p, why);
    let nautilus = crate::survival::effects::ActiveEffect::named("breath_of_the_nautilus", 0, 200)
        .expect("effect");
    crate::survival::effects::add_effect(p, nautilus, why, 602, &mut fx);
    breathe(p, &pool, 603);
    assert_eq!(
        air(p),
        104,
        "the nautilus keeps the air but gives none back"
    );
}

#[test]
fn creative_players_never_lose_air() {
    let (mut s, ids, _) = world("player-creative-air", 1);
    let pid = ids[0];
    let pool = Pool { top: 70, floor: 60 };
    s.game
        .set_game_mode(pid, magnetite_command::GameMode::Creative);
    let p = player(&mut s, pid);
    p.pos = Vec3::new(0.5, 62.0, 0.5);
    breathe(p, &pool, 1);
    assert_eq!(air(p), 300);
}

// Air of a mob.
fn mob_air(s: &mut TestServer, id: i32) -> i32 {
    s.game.entities.get_mut(id).expect("mob").air_supply()
}

// A walled pool of still water four deep at the origin.
fn pool(s: &mut TestServer, y: i32) {
    let (stone, water) = (state("stone"), state("water"));
    s.game.with_level(|l| {
        for x in -3i32..=3 {
            for z in -3i32..=3 {
                for dy in -1..4 {
                    let wall = x.abs() == 3 || z.abs() == 3 || dy == -1;
                    let b = if wall { stone } else { water };
                    magnetite_block::set_block(l, [x, y + dy, z], b, 2);
                }
            }
        }
    });
}

#[test]
fn mobs_drown_and_fish_dry_out() {
    let (mut s, _, y) = world("mob-air", 1);
    let y = y as i32 + 10;
    pool(&mut s, y);
    let still = |s: &mut TestServer, id: i32| {
        let e = s.game.entities.get_mut(id).expect("mob");
        e.mob_mut().expect("mob").x.no_ai = true;
        e.no_gravity = true;
    };
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(0.5, f64::from(y), 0.5));
    let golem = mob(
        &mut s,
        "minecraft:iron_golem",
        Vec3::new(-1.0, f64::from(y), -1.0),
    );
    let cod = mob(
        &mut s,
        "minecraft:cod",
        Vec3::new(10.5, f64::from(y + 6), 10.5),
    );
    for id in [cow, golem, cod] {
        still(&mut s, id);
    }
    s.tick();
    let start = [cow, cod].map(|id| mob_air(&mut s, id));
    assert!(start[0] < 300, "the cow started losing air");
    for _ in 0..10 {
        s.tick();
    }
    assert_eq!(
        mob_air(&mut s, cow),
        start[0] - 10,
        "a cow loses one a tick"
    );
    assert_eq!(mob_air(&mut s, golem), 300, "a golem never loses air");
    assert_eq!(
        mob_air(&mut s, cod),
        start[1] - 10,
        "a fish dries out on land"
    );
    let hp = health(&mut s, cow);
    s.game.entities.get_mut(cow).expect("cow").meta.set(
        magnetite_data::entity_data::entity::DATA_AIR_SUPPLY_ID.index,
        magnetite_protocol::types::MetaValue::Int(-19),
    );
    s.tick();
    assert_eq!(mob_air(&mut s, cow), 0);
    assert_eq!(hp - health(&mut s, cow), 2.0, "two points of drowning");
    // Respiration on a mob is the oxygen bonus too.
    let e = s.game.entities.get_mut(cow).expect("cow");
    assert!(e.set_mob_attribute_base("oxygen_bonus", 1_000_000.0));
    let before = mob_air(&mut s, cow);
    for _ in 0..10 {
        s.tick();
    }
    assert!(before - mob_air(&mut s, cow) <= 1, "almost never loses air");
}

#[test]
fn an_axolotl_dries_out_on_land_unless_it_has_no_ai() {
    let (mut s, _, y) = world("axolotl-air", 1);
    let at = Vec3::new(0.5, f64::from(y as i32), 0.5);
    let a = mob(&mut s, "minecraft:axolotl", at);
    let b = mob(&mut s, "minecraft:axolotl", Vec3::new(4.5, at.y, 0.5));
    s.game
        .entities
        .get_mut(b)
        .and_then(|e| e.mob_mut())
        .expect("axolotl")
        .x
        .no_ai = true;
    s.tick();
    let start = mob_air(&mut s, a);
    for _ in 0..5 {
        s.tick();
    }
    // Clear skies.
    assert_eq!(mob_air(&mut s, a), start - 5, "dries one a tick");
    assert!(start < 6000);
    assert_eq!(mob_air(&mut s, b), 6000, "no ai keeps it wet");
}

// Splashes a potion of a kind on a spot.
fn splash(s: &mut TestServer, potion: &str, at: Vec3, owner: Option<i32>) {
    throw(s, potion, at, owner, false);
}

// Breaks a splash or lingering potion somewhere.
fn throw(s: &mut TestServer, potion: &str, at: Vec3, owner: Option<i32>, lingering: bool) {
    let mut item = stack("splash_potion");
    let pid = magnetite_data::registries::POTION
        .id(potion)
        .expect("potion") as i32;
    let kind = magnetite_data::registries::DATA_COMPONENT_TYPE
        .id("potion_contents")
        .expect("component") as i32;
    item.components
        .added
        .push(magnetite_protocol::types::TypedComponent {
            kind,
            value: ComponentValue::PotionContents(magnetite_protocol::types::PotionContents {
                potion: Some(magnetite_protocol::types::VarInt(pid)),
                custom_color: None,
                custom_effects: Vec::new(),
                custom_name: None,
            }),
        });
    let by_player = owner.is_some_and(|o| s.game.entities.get(o).is_some_and(|e| e.is_player()));
    crate::vehicles::potions::splash(
        &mut s.game,
        SplashHit {
            pos: at,
            item,
            owner,
            by_player,
            lingering,
            hit: None,
            potion: -1,
            block: None,
        },
    );
}

#[test]
fn a_thrown_harming_potion_respects_teams_and_heals_undead() {
    let (mut s, ids, y) = world("potion-thrower", 2);
    let (a, b) = (ids[0], ids[1]);
    player(&mut s, a).pos = Vec3::new(10.5, y, 0.5);
    let spot = Vec3::new(0.5, y, 0.5);
    player(&mut s, b).pos = spot;
    let names = [a, b].map(|id| {
        let p = player(&mut s, id).player().expect("player");
        p.link.profile.name.clone()
    });
    let board = &mut s.game.world.cmd.scoreboard;
    board.add_team("green");
    board.modify_team("green", |t| t.friendly_fire = false);
    for n in &names {
        board.join_team(n, "green");
    }
    let before = health(&mut s, b);
    splash(&mut s, "harming", spot, Some(a));
    assert_eq!(health(&mut s, b), before, "a teammate is spared");
    // Thrown by nobody.
    splash(&mut s, "harming", spot, None);
    assert_eq!(before - health(&mut s, b), 6.0, "six at the centre");
    // A zombie heals from harming and hurts from healing.
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(20.5, y, 0.5));
    let full = health(&mut s, z);
    splash(&mut s, "healing", Vec3::new(20.5, y, 0.5), Some(a));
    let hurt = health(&mut s, z);
    assert!(hurt < full, "healing hurts the undead");
    splash(&mut s, "harming", Vec3::new(20.5, y, 0.5), Some(a));
    assert!(health(&mut s, z) > hurt, "harming heals them");
}

// Powder snow below a level.
struct Snow {
    top: i32,
}

impl BlockView for Snow {
    fn block(&self, _: i32, y: i32, _: i32) -> u32 {
        if y < self.top {
            state("powder_snow")
        } else {
            0
        }
    }
}

fn frozen(e: &mut GameEntity) -> i32 {
    crate::survival::state(e).expect("state").frozen_ticks
}

fn chill(e: &mut GameEntity, view: &Snow, from: u64, ticks: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    let snowed = view.block(0, e.pos.y.floor() as i32, 0) != 0;
    for t in from..from + ticks {
        crate::survival::state(e).expect("state").snowed = snowed;
        crate::survival::hazards::environment(e, view, t, false, &mut fx);
    }
    fx
}

#[test]
fn a_player_freezes_in_powder_snow_or_under_the_freezing_effect() {
    use crate::survival::effects::{ActiveEffect, add_effect};
    use magnetite_entity::entity_events::{EffectCause, cause};
    let (mut s, ids, _) = world("player-freeze", 1);
    let p = player(&mut s, ids[0]);
    p.pos = Vec3::new(0.5, 62.0, 0.5);
    let snow = Snow { top: 63 };
    let warm = Snow { top: 0 };
    chill(p, &snow, 1, 10);
    assert_eq!(frozen(p), 10);
    let slow = crate::survival::state(p)
        .expect("state")
        .attrs
        .modifier("movement_speed", "minecraft:powder_snow");
    assert!(slow.is_some_and(|m| m < 0.0), "{slow:?}");
    // Out of the snow the freezing effect keeps adding a tick a tick.
    let eff = ActiveEffect::named("freezing", 0, 600).expect("freezing");
    add_effect(p, eff, EffectCause::of(cause::COMMAND), 11, &mut Vec::new());
    chill(p, &warm, 11, 5);
    assert_eq!(frozen(p), 15);
    // A full freeze under the effect hurts for one and a half.
    crate::survival::state(p).expect("state").frozen_ticks = 140;
    let before = crate::survival::state(p).expect("state").health;
    chill(p, &warm, 40, 1);
    let after = crate::survival::state(p).expect("state").health;
    assert!((before - after - 1.5).abs() < 1e-4, "{before} {after}");
}

#[test]
fn freeze_immune_wearables_and_fire_keep_a_player_warm() {
    let (mut s, ids, _) = world("player-warm", 1);
    let p = player(&mut s, ids[0]);
    p.pos = Vec3::new(0.5, 62.0, 0.5);
    let snow = Snow { top: 63 };
    crate::mobs::set_slot(p, 36, stack("leather_boots"));
    chill(p, &snow, 1, 10);
    assert_eq!(frozen(p), 0);
    crate::mobs::set_slot(p, 36, ItemStack::empty());
    crate::survival::state(p).expect("state").fire_ticks = 100;
    chill(p, &snow, 11, 3);
    assert_eq!(frozen(p), 0);
}

#[test]
fn a_frostbite_hit_freezes_what_it_hurts() {
    let (mut s, ids, y) = world("frostbite-hit", 1);
    let pid = ids[0];
    let at = player(&mut s, pid).pos;
    let f = mob(
        &mut s,
        "minecraft:frostbite",
        Vec3::new(at.x + 1.2, y, at.z),
    );
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(at.x - 1.2, y, at.z));
    crate::combat::mob_melee(&mut s.game, f, cow, 3.0);
    let chilled = s.game.entities.get(cow).expect("cow");
    assert!(chilled.has_mob_effect("minecraft:freezing"));
    crate::combat::mob_melee(&mut s.game, f, pid, 3.0);
    let p = player(&mut s, pid);
    assert!(crate::survival::effects::has_effect(p, "freezing"));
    // A zombie hit leaves no frost.
    let z = mob(
        &mut s,
        "minecraft:zombie",
        Vec3::new(at.x - 1.2, y, at.z + 1.0),
    );
    let other = mob(
        &mut s,
        "minecraft:cow",
        Vec3::new(at.x - 1.2, y, at.z + 2.0),
    );
    crate::combat::mob_melee(&mut s.game, z, other, 3.0);
    let warm = s.game.entities.get(other).expect("cow");
    assert!(!warm.has_mob_effect("minecraft:freezing"));
}

#[test]
fn an_empty_lingering_potion_leaves_the_cloud_plugins_want() {
    use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
    let (mut s, _, y) = world("potion-empty", 1);
    let mut breaks = |potion: &str, answer: Vec<u8>| {
        fake::listen();
        fake::answer(ids::POTION_SPLASH, answer);
        throw(&mut s, potion, Vec3::new(0.5, y, 0.5), None, true);
        fake::clear_answers();
        fake::fired();
        let ids = s.game.entities.ids();
        let clouds = ids.iter().filter(|&&id| {
            let e = s.game.entities.get(id);
            e.is_some_and(|e| e.kind.name == "minecraft:area_effect_cloud")
        });
        let n = clouds.count();
        s.game
            .run_console_capture("kill @e[type=area_effect_cloud]");
        n
    };
    assert_eq!(breaks("awkward", vec![0, 0, 0, 0, 0]), 0);
    assert_eq!(breaks("awkward", vec![0, 1, 0, 0, 0]), 1);
    assert_eq!(breaks("harming", vec![0, 0, 0, 0, 0]), 1);
    assert_eq!(breaks("harming", vec![CANCELLED]), 0);
}
