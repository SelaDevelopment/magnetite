// Unit tests of rain, water damage, the wolf shake, ravagers, hoglins, armadillos and turtles.

use super::kinds::{IDLE, ROLLING, SCARED, UNROLLING};
use super::new_mob;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearEntity, NearPlayer, spawned};
use crate::gameevent::GameEvent;
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::packets::play::{EntityEvent, Sound};
use magnetite_protocol::types::Holder;
use magnetite_protocol::{Decode, Packet, read_varint};
use std::cell::Cell;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    rain: bool,
    near: Vec<NearEntity>,
    sprinter: Option<i32>,
    griefing: bool,
    drops: bool,
}

impl World {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(0),
            rain: false,
            near: Vec::new(),
            sprinter: None,
            griefing: true,
            drops: true,
        }
    }
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn entities_near(&self, _area: &crate::math::Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.iter().copied());
    }
    fn rain_at(&self, _x: i32, _y: i32, _z: i32) -> bool {
        self.rain
    }
    fn sprints_or_rides(&self, id: i32) -> bool {
        self.sprinter == Some(id)
    }
    fn mob_griefing(&self) -> bool {
        self.griefing
    }
    fn mob_drops(&self) -> bool {
        self.drops
    }
}

fn mob(name: &str, pos: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(new_mob(1, kind, pos, Rng::new(seed)).unwrap());
    e.on_ground = true;
    e
}

fn near(name: &str, id: i32, pos: Vec3) -> NearEntity {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    NearEntity {
        id,
        kind: kind.id,
        pos,
        alive: true,
        attackable: true,
        is_player: name == "player",
        love: false,
        adult: true,
    }
}

fn run(e: &mut Entity<()>, w: &World, ticks: u64, fx: &mut Vec<Effect>) {
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, fx);
    }
}

fn has_event(fx: &[Effect], id: i32, event: i8) -> bool {
    let want = EntityEvent {
        entity_id: id,
        event,
    }
    .to_bytes();
    fx.iter()
        .any(|f| matches!(f, Effect::Tracking { packet, .. } if **packet == want))
}

fn sounds(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Sound { packet, .. } => {
                let mut b = &packet[..];
                read_varint(&mut b).ok()?;
                let s = Sound::decode(&mut b).ok()?;
                match s.sound {
                    Holder::Reference(id) => magnetite_data::registries::SOUND_EVENT
                        .name(id as u32)
                        .map(str::to_owned),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

fn heard(fx: &[Effect], name: &str) -> bool {
    sounds(fx).iter().any(|s| s == name)
}

fn game_events(fx: &[Effect], event: GameEvent) -> usize {
    fx.iter()
        .filter(|f| matches!(f, Effect::GameEvent(g) if g.event == event))
        .count()
}

fn spawned_item(fx: &[Effect], item: &str) -> bool {
    let id = magnetite_data::registries::ITEM.id(item).unwrap() as i32;
    fx.iter().any(|f| match f {
        Effect::Spawn(s) => s.item().is_some_and(|i| i.stack.item == id),
        _ => false,
    })
}

#[test]
fn levels_without_weather_never_rain() {
    let w = TestWorld::default();
    assert!(!w.rain_at(0, 0, 0));
    let e = mob("wolf", Vec3::new(0.5, 0.0, 0.5), 1);
    assert!(!e.in_rain(&w) && !e.in_water_or_rain(&w));
}

#[test]
fn rain_drowns_an_enderman_and_it_blinks_away() {
    let mut w = World::new();
    let mut e = mob("enderman", Vec3::new(0.5, 0.0, 0.5), 3);
    let mut fx = Vec::new();
    run(&mut e, &w, 30, &mut fx);
    assert_eq!(e.mob().unwrap().health, 40.0, "dry endermen stay whole");
    w.rain = true;
    let start = e.pos;
    run(&mut e, &w, 60, &mut fx);
    let hp = e.mob().unwrap().health;
    assert!(
        (34.0..40.0).contains(&hp),
        "one drown point every ten ticks, at {hp}"
    );
    assert!(
        game_events(&fx, GameEvent::Teleport) >= 1 && e.pos != start,
        "harm without an attacker makes it teleport"
    );
}

#[test]
fn water_drowns_endermen_blazes_and_snow_golems() {
    let mut w = World::new();
    let water = magnetite_data::blocks::default_state("water").unwrap();
    for x in -3..4 {
        for z in -3..4 {
            w.blocks.blocks.insert([x, 0, z], water);
            w.blocks.blocks.insert([x, 1, z], water);
        }
    }
    for name in ["blaze", "snow_golem", "strider", "zombie"] {
        let mut e = mob(name, Vec3::new(0.5, 0.0, 0.5), 4);
        e.m().x.no_ai = true;
        let full = e.mob().unwrap().max_health;
        let mut fx = Vec::new();
        run(&mut e, &w, 5, &mut fx);
        let hp = e.mob().unwrap().health;
        if name == "zombie" {
            assert_eq!(hp, full, "zombies do not mind water");
        } else {
            assert_eq!(hp, full - 1.0, "{name} drowns in water");
        }
    }
}

#[test]
fn a_wet_wolf_shakes_dry_and_rain_stops_the_shake() {
    let mut w = World::new();
    let mut e = mob("wolf", Vec3::new(0.5, 0.0, 0.5), 5);
    e.m().x.no_ai = true;
    let mut fx = Vec::new();
    run(&mut e, &w, 3, &mut fx);
    assert!(!e.shake_state().unwrap().wet);
    w.rain = true;
    run(&mut e, &w, 3, &mut fx);
    assert!(e.shake_state().unwrap().wet, "rain wets the fur");
    // Like vanilla, each tick in the rain starts a shake that the rain cancels at once.
    assert!(has_event(&fx, e.id, 8) && has_event(&fx, e.id, 56));
    assert!(
        !heard(&fx, "minecraft:entity.wolf.shake"),
        "no shaking in the rain"
    );
    w.rain = false;
    fx.clear();
    run(&mut e, &w, 1, &mut fx);
    assert!(has_event(&fx, e.id, 8), "the shake starts out of the rain");
    assert!(heard(&fx, "minecraft:entity.wolf.shake"));
    assert_eq!(game_events(&fx, GameEvent::EntityAction), 1);
    run(&mut e, &w, 39, &mut fx);
    assert!(e.shake_state().unwrap().shaking, "forty ticks of shaking");
    run(&mut e, &w, 2, &mut fx);
    let s = e.shake_state().unwrap();
    assert!(!s.wet && !s.shaking, "dry after the shake");

    // Rain during a shake cancels it.
    w.rain = true;
    run(&mut e, &w, 1, &mut fx);
    w.rain = false;
    run(&mut e, &w, 5, &mut fx);
    assert!(e.shake_state().unwrap().shaking);
    fx.clear();
    w.rain = true;
    run(&mut e, &w, 1, &mut fx);
    assert!(has_event(&fx, e.id, 56), "rain cancels the shake");
    assert!(!e.shake_state().unwrap().shaking);
}

#[test]
fn a_blocked_ravager_is_stunned_then_roars() {
    let mut w = World::new();
    w.near = vec![
        near("zombie", 20, Vec3::new(2.5, 0.0, 0.5)),
        near("player", 21, Vec3::new(-2.5, 0.0, 0.5)),
        near("pillager", 22, Vec3::new(0.5, 0.0, 3.0)),
        near("zombie", 23, Vec3::new(20.5, 0.0, 0.5)),
    ];
    let mut e = mob("ravager", Vec3::new(0.5, 0.0, 0.5), 6);
    e.m().x.no_ai = true;
    let mut fx = Vec::new();
    // Half the blocks stun, the rest throw the defender hard.
    let defender = Vec3::new(2.0, 0.0, 0.5);
    let mut thrown = None;
    for _ in 0..64 {
        let push = e.ravager_blocked(defender, &mut fx).unwrap();
        if e.stun_state().unwrap().stunned > 0 {
            assert!(push.x > 0.0 && push.y == 0.0, "pushed apart, {push:?}");
            break;
        }
        thrown = Some(push);
    }
    if let Some(t) = thrown {
        assert!(
            (t.y - 0.2).abs() < 1e-9 && t.x > 2.0,
            "strong knockback {t:?}"
        );
    }
    assert_eq!(e.stun_state().unwrap().stunned, 40);
    assert!(has_event(&fx, e.id, 39));
    assert!(heard(&fx, "minecraft:entity.ravager.stunned"));
    fx.clear();
    run(&mut e, &w, 39, &mut fx);
    assert!(e.immobile());
    assert!(!heard(&fx, "minecraft:entity.ravager.roar"));
    run(&mut e, &w, 1, &mut fx);
    assert!(
        heard(&fx, "minecraft:entity.ravager.roar"),
        "the stun ends in a roar"
    );
    assert_eq!(e.stun_state().unwrap().roar, 20);
    assert!(
        e.ravager_blocked(defender, &mut fx).is_none(),
        "no stun while roaring"
    );
    fx.clear();
    run(&mut e, &w, 10, &mut fx);
    assert!(has_event(&fx, e.id, 69), "the roar shows its particles");
    assert_eq!(game_events(&fx, GameEvent::EntityAction), 1);
    let hurt: Vec<i32> = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Hurt { target, amount, .. } if *amount == 6.0 => Some(*target),
            _ => None,
        })
        .collect();
    let pushed: Vec<i32> = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Push { target, .. } => Some(*target),
            _ => None,
        })
        .collect();
    assert_eq!(hurt, vec![20, 21], "illagers and far mobs are spared");
    assert_eq!(pushed, vec![20, 22], "players throw themselves");
    run(&mut e, &w, 10, &mut fx);
    assert!(!e.immobile());
}

#[test]
fn ravager_timers_and_turtle_home_are_saved() {
    let mut r = mob("ravager", Vec3::new(0.5, 0.0, 0.5), 7);
    if let Some(s) = r.stun_mut() {
        s.stunned = 12;
        s.roar = 3;
    }
    let mut tag = magnetite_nbt::Compound::new();
    r.save_mob(&mut tag);
    let mut back = mob("ravager", Vec3::new(0.5, 0.0, 0.5), 8);
    back.load_mob(&tag);
    assert_eq!(back.stun_state().unwrap().stunned, 12);
    assert_eq!(back.stun_state().unwrap().roar, 3);

    let mut t = mob("turtle", Vec3::new(10.5, 4.0, -3.5), 9);
    assert_eq!(
        t.home_state().unwrap().pos,
        [10, 4, -4],
        "home is where it spawned"
    );
    t.set_has_egg(true);
    let mut tag = magnetite_nbt::Compound::new();
    t.save_mob(&mut tag);
    let mut back = mob("turtle", Vec3::new(0.5, 0.0, 0.5), 10);
    back.load_mob(&tag);
    assert_eq!(back.home_state().unwrap().pos, [10, 4, -4]);
    assert!(back.has_egg());
}

fn armadillo_world() -> World {
    let mut w = World::new();
    w.near = vec![near("zombie", 30, Vec3::new(3.5, 0.0, 0.5))];
    w
}

#[test]
fn an_armadillo_rolls_up_near_undead_and_unrolls_later() {
    let mut w = armadillo_world();
    let mut e = mob("armadillo", Vec3::new(0.5, 0.0, 0.5), 11);
    let mut fx = Vec::new();
    run(&mut e, &w, 12, &mut fx);
    assert_eq!(e.armadillo_state(), ROLLING, "a zombie close by scares it");
    assert!(heard(&fx, "minecraft:entity.armadillo.roll"));
    assert!(game_events(&fx, GameEvent::EntityAction) >= 1);
    run(&mut e, &w, 12, &mut fx);
    assert_eq!(e.armadillo_state(), SCARED, "rolled up after ten ticks");
    assert!(heard(&fx, "minecraft:entity.armadillo.land"));
    let pos = e.pos;
    run(&mut e, &w, 40, &mut fx);
    assert_eq!(
        e.armadillo_state(),
        SCARED,
        "it hides while the zombie stays"
    );
    assert!(
        (e.pos.x - pos.x).abs() < 1e-9,
        "a rolled armadillo stays put"
    );
    w.near.clear();
    fx.clear();
    let mut seen = Vec::new();
    for _ in 0..120 {
        run(&mut e, &w, 1, &mut fx);
        if seen.last() != Some(&e.armadillo_state()) {
            seen.push(e.armadillo_state());
        }
    }
    assert_eq!(
        seen,
        vec![SCARED, UNROLLING, IDLE],
        "it peeks out then unrolls"
    );
    assert!(heard(&fx, "minecraft:entity.armadillo.unroll_start"));
    assert!(heard(&fx, "minecraft:entity.armadillo.unroll_finish"));
}

#[test]
fn armadillo_scares_hurts_and_love() {
    // Sprinting players scare it, walking ones do not.
    let mut w = World::new();
    w.near = vec![near("player", 40, Vec3::new(2.5, 0.0, 0.5))];
    let mut e = mob("armadillo", Vec3::new(0.5, 0.0, 0.5), 12);
    let mut fx = Vec::new();
    run(&mut e, &w, 20, &mut fx);
    assert_eq!(e.armadillo_state(), IDLE, "a walking player is fine");
    w.sprinter = Some(40);
    run(&mut e, &w, 12, &mut fx);
    assert_ne!(e.armadillo_state(), IDLE, "a sprinting player scares it");
    assert!(!e.can_fall_in_love(), "no love while rolled up");

    // Damage to a rolled armadillo shrinks.
    let hp = e.mob().unwrap().health;
    fx.clear();
    let hit = DamageSource::mob_attack(40, Vec3::new(2.5, 0.0, 0.5));
    assert!(e.hurt(&hit, 5.0, w.now.get(), &mut fx));
    assert_eq!(e.mob().unwrap().health, hp - 2.0);
    assert!(heard(&fx, "minecraft:entity.armadillo.hurt_reduced"));

    // A hit from an attacker rolls an idle one up at once, fire brings it out.
    let w = World::new();
    let mut e = mob("armadillo", Vec3::new(0.5, 0.0, 0.5), 13);
    run(&mut e, &w, 2, &mut fx);
    assert!(e.can_fall_in_love());
    assert!(e.hurt(&hit, 1.0, w.now.get(), &mut fx));
    assert_eq!(e.armadillo_state(), ROLLING);
    run(&mut e, &w, 30, &mut fx);
    let fire = DamageSource::plain("minecraft:in_fire");
    assert!(e.hurt(&fire, 4.0, w.now.get(), &mut fx));
    assert_eq!(e.armadillo_state(), IDLE, "harm from the world unrolls it");
}

#[test]
fn armadillo_scutes_fall_off_and_brush_off() {
    let w = World::new();
    let mut e = mob("armadillo", Vec3::new(0.5, 0.0, 0.5), 14);
    if let Some(r) = e.roll_mut() {
        r.scute_time = 2;
    }
    let mut fx = Vec::new();
    run(&mut e, &w, 1, &mut fx);
    assert!(!spawned_item(&fx, "armadillo_scute"));
    run(&mut e, &w, 1, &mut fx);
    assert!(spawned_item(&fx, "armadillo_scute"), "a scute falls off");
    assert!(heard(&fx, "minecraft:entity.armadillo.scute_drop"));
    assert_eq!(game_events(&fx, GameEvent::EntityPlace), 1);
    let next = e.roll_state().unwrap().scute_time;
    assert!(
        (6000..12000).contains(&next),
        "next drop in five to ten minutes"
    );

    fx.clear();
    assert!(e.brush_off_scute(&mut fx));
    assert!(spawned_item(&fx, "armadillo_scute"));
    assert!(heard(&fx, "minecraft:entity.armadillo.brush"));
    assert_eq!(game_events(&fx, GameEvent::EntityInteract), 1);

    let mut baby = mob("armadillo", Vec3::new(0.5, 0.0, 0.5), 15);
    baby.apply_age(-24000);
    if let Some(r) = baby.roll_mut() {
        r.scute_time = 1;
    }
    fx.clear();
    run(&mut baby, &w, 3, &mut fx);
    assert!(
        !spawned_item(&fx, "armadillo_scute"),
        "babies keep their scutes"
    );
    assert!(!baby.brush_off_scute(&mut fx));
}

fn beach(w: &mut World, x0: i32, x1: i32) {
    let sand = magnetite_data::blocks::default_state("sand").unwrap();
    for x in x0..=x1 {
        for z in -4..=4 {
            w.blocks.blocks.insert([x, -1, z], sand);
        }
    }
}

#[test]
fn a_turtle_with_eggs_lays_them_on_its_home_beach() {
    let mut w = World::new();
    beach(&mut w, -4, 4);
    let mut e = mob("turtle", Vec3::new(0.5, 0.0, 0.5), 16);
    e.set_has_egg(true);
    assert!(
        !e.can_fall_in_love(),
        "a turtle with eggs takes no more love"
    );
    let mut fx = Vec::new();
    // The go home goal keeps nudging it about the beach, like vanilla, so this takes a while.
    let mut laid = None;
    for _ in 0..3000 {
        run(&mut e, &w, 1, &mut fx);
        laid = fx.iter().find_map(|f| match f {
            Effect::Game(GameOp::SetBlock { pos, to, .. }) => Some((*pos, *to)),
            _ => None,
        });
        if laid.is_some() {
            break;
        }
    }
    let (pos, state) = laid.expect("the turtle laid its eggs");
    let egg = magnetite_data::blocks::by_name("turtle_egg").unwrap();
    assert!((egg.first_state..egg.first_state + egg.state_count).contains(&state));
    assert!(
        w.block(pos[0], pos[1] - 1, pos[2]) != 0,
        "the eggs sit on the sand"
    );
    assert!(!e.has_egg());
    assert_eq!(e.mob().unwrap().x.love, 600, "laying puts it in love again");
    assert_eq!(game_events(&fx, GameEvent::BlockPlace), 1);
    assert!(heard(&fx, "minecraft:entity.turtle.lay_egg"));
    let dust = fx
        .iter()
        .filter(|f| matches!(f, Effect::Game(GameOp::LevelEvent { event: 2001, .. })))
        .count();
    assert!(dust >= 30, "it digs for ten seconds, {dust} dust puffs");
}

#[test]
fn a_turtle_with_eggs_walks_back_home() {
    let mut w = World::new();
    beach(&mut w, 26, 34);
    let mut e = mob("turtle", Vec3::new(0.5, 0.0, 0.5), 17);
    if let Some(h) = e.home_mut() {
        h.pos = [30, 0, 0];
    }
    e.set_has_egg(true);
    let mut fx = Vec::new();
    let home = Vec3::new(30.5, 0.5, 0.5);
    let start = e.pos.distance_sqr(home).sqrt();
    run(&mut e, &w, 1, &mut fx);
    assert!(e.home_state().unwrap().going_home, "eggs send it home");
    let mut best = start;
    // Ashore a turtle crawls at about a third of a block a second, like vanilla.
    for _ in 0..4800 {
        run(&mut e, &w, 1, &mut fx);
        best = best.min(e.pos.distance_sqr(home).sqrt());
        if best < 9.0 {
            break;
        }
    }
    assert!(
        best < 9.0,
        "it got within reach of home, best {best} from {start}"
    );
}

#[test]
fn hoglin_bites_roll_their_damage_and_babies_bite_softly() {
    let mut e = mob("hoglin", Vec3::new(0.5, 0.0, 0.5), 20);
    e.m().x.no_ai = true;
    assert_eq!(e.mob().unwrap().x.attack, 6.0);
    let lw = World::new();
    for _ in 0..50 {
        let d = e.hoglin_damage(6.0, &lw);
        assert!(
            (3.0..9.0).contains(&d) && d.fract() == 0.0,
            "half plus a roll, {d}"
        );
    }
    e.apply_age(-24000);
    assert_eq!(
        e.mob().unwrap().x.attack,
        0.5,
        "a baby bites for half a point"
    );
    assert_eq!(e.hoglin_damage(0.5, &lw), 0.5, "babies do not roll");
    e.apply_age(-1);
    let w = World::new();
    let mut fx = Vec::new();
    run(&mut e, &w, 1, &mut fx);
    assert_eq!(
        e.mob().unwrap().x.attack,
        6.0,
        "grown up it bites hard again"
    );

    // A saved baby zoglin keeps its soft bite and throws nothing.
    let mut z = mob("zoglin", Vec3::new(0.5, 0.0, 0.5), 21);
    let mut tag = magnetite_nbt::Compound::new();
    tag.insert("IsBaby".into(), magnetite_nbt::Tag::from(true));
    z.load_mob(&tag);
    assert!(z.hoglin_baby());
    assert_eq!(z.mob().unwrap().x.attack, 0.5);
    let mut r = Rng::new(1);
    assert!(
        z.hoglin_throw(Vec3::new(3.5, 0.0, 0.5), 0.0, &mut r)
            .is_none()
    );
}

// Items spawned and experience given when a player kills the mob.
fn death_drops(e: &mut Entity<()>) -> (usize, i32) {
    let mut fx = Vec::new();
    e.drop_loot(&DamageSource::player_attack(99, e.pos), &mut fx);
    let items = fx.iter().filter(|f| matches!(f, Effect::Spawn(_))).count();
    let xp = fx
        .iter()
        .find_map(|f| match f {
            Effect::GameEvent(g) => g.source.as_ref().map(|s| s.xp_drop),
            _ => None,
        })
        .unwrap_or(0);
    (items, xp)
}

#[test]
fn babies_and_the_mob_drops_rule_gate_death_loot_like_vanilla() {
    let at = Vec3::new(0.5, 0.0, 0.5);
    let (items, xp) = death_drops(&mut mob("cow", at, 40));
    assert!(
        items > 0 && xp > 0,
        "an adult cow drops beef and experience"
    );
    let mut calf = mob("cow", at, 41);
    calf.apply_age(-24000);
    assert_eq!(death_drops(&mut calf), (0, 0), "a calf drops nothing");
    let mut cow = mob("cow", at, 42);
    cow.m().world_facts.no_mob_drops = true;
    assert_eq!(death_drops(&mut cow), (0, 0), "mob_drops off");
    // A baby monster still gives experience.
    let mut baby = mob("zombie", at, 43);
    baby.apply_age(-24000);
    assert!(
        death_drops(&mut baby).1 > 0,
        "a baby zombie gives experience"
    );
    let mut tadpole = mob("tadpole", at, 44);
    assert_eq!(
        death_drops(&mut tadpole).1,
        0,
        "tadpoles never give experience"
    );
}

#[test]
fn zombies_and_piglins_stay_babies_while_animals_grow_up() {
    let w = World::new();
    let mut fx = Vec::new();
    for name in ["zombie", "husk", "piglin", "zoglin"] {
        let mut e = mob(name, Vec3::new(0.5, 0.0, 0.5), 30);
        e.apply_age(-1);
        run(&mut e, &w, 5, &mut fx);
        assert!(e.is_young(), "{name} stays a baby");
        e.apply_age(0);
        assert!(!e.is_young(), "{name} grows up on request");
    }
    let mut cow = mob("cow", Vec3::new(0.5, 0.0, 0.5), 31);
    cow.apply_age(-1);
    assert!(cow.is_young());
    run(&mut cow, &w, 1, &mut fx);
    assert!(!cow.is_young(), "a calf grows up");
}

#[test]
fn adult_hoglins_throw_what_they_hit_and_what_blocks_them() {
    let target = Vec3::new(3.5, 0.0, 0.5);
    let mut fx = Vec::new();
    let mut r = Rng::new(2);
    for name in ["hoglin", "zoglin"] {
        let mut e = mob(name, Vec3::new(0.5, 0.0, 0.5), 22);
        for _ in 0..40 {
            let p = e.hoglin_throw(target, 0.0, &mut r).unwrap();
            let h = (p.x * p.x + p.z * p.z).sqrt();
            assert!((0.2 - 1e-6..0.7).contains(&h), "{name} sideways {p:?}");
            assert!((0.0..0.5).contains(&p.y), "{name} upward {p:?}");
        }
        // Knockback resistance takes from the throw and a full one stops it.
        let p = e.hoglin_throw(target, 0.6, &mut r).unwrap();
        assert!((p.x * p.x + p.z * p.z).sqrt() < 0.4 * 0.7 && p.y < 0.2);
        assert!(e.hoglin_throw(target, 1.0, &mut r).is_none());
        // A raised shield still gets the defender thrown, with no stun or sound.
        assert!(e.shield_blocked(target, 0.0, &mut r, &mut fx).is_some());
        assert!(fx.is_empty(), "{name} is not stunned like a ravager");
    }
    let mut baby = mob("hoglin", Vec3::new(0.5, 0.0, 0.5), 23);
    baby.apply_age(-24000);
    assert!(baby.shield_blocked(target, 0.0, &mut r, &mut fx).is_none());
    assert!(
        baby.hoglin_throw(target, 0.0, &mut r).is_none(),
        "babies throw nothing"
    );
    let mut zombie = mob("zombie", Vec3::new(0.5, 0.0, 0.5), 24);
    assert!(
        zombie
            .shield_blocked(target, 0.0, &mut r, &mut fx)
            .is_none()
    );
    assert!(zombie.hoglin_throw(target, 0.0, &mut r).is_none());
}

fn destroyed(fx: &[Effect]) -> Vec<[i32; 3]> {
    let mut out: Vec<[i32; 3]> = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::DestroyBlock { pos, .. }) => Some(*pos),
            _ => None,
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_ravager_breaks_leaves_it_walks_into_when_mobs_may_grief() {
    let mut w = World::new();
    let leaves = magnetite_data::blocks::default_state("oak_leaves").unwrap();
    let azalea = magnetite_data::blocks::default_state("azalea_leaves").unwrap();
    let stone = magnetite_data::blocks::default_state("stone").unwrap();
    w.blocks.blocks.insert([1, 0, 0], leaves);
    w.blocks.blocks.insert([1, 2, 1], azalea);
    w.blocks.blocks.insert([1, 1, 0], stone);
    // Out of reach of its box grown by a fifth of a block.
    w.blocks.blocks.insert([2, 0, 0], leaves);
    let mut e = mob("ravager", Vec3::new(0.0, 0.0, 0.5), 25);
    let mut fx = Vec::new();
    e.horizontal_collision = true;
    e.ravager_tail(&w, &mut fx);
    assert_eq!(
        destroyed(&fx),
        vec![[1, 0, 0], [1, 2, 1]],
        "only leaves break"
    );
    // The ravager is the source of the block destroy event, like destroyBlock with a breaker.
    assert!(fx.iter().all(|f| match f {
        Effect::Game(GameOp::DestroyBlock { by, .. }) => *by == Some(e.id),
        _ => true,
    }));
    assert_eq!(e.vel.y, 0.0, "breaking leaves it does not jump");

    // Without mob griefing nothing breaks and it does not jump either.
    w.griefing = false;
    fx.clear();
    e.ravager_tail(&w, &mut fx);
    assert!(destroyed(&fx).is_empty());
    assert_eq!(e.vel.y, 0.0);

    // A wall with no leaves makes it jump, walking freely changes nothing.
    w.griefing = true;
    w.blocks.blocks.clear();
    e.ravager_tail(&w, &mut fx);
    assert!(destroyed(&fx).is_empty());
    assert!(e.vel.y > 0.4, "it jumps at the wall, {}", e.vel.y);
    e.vel.y = 0.0;
    e.horizontal_collision = false;
    w.blocks.blocks.insert([1, 0, 0], leaves);
    e.ravager_tail(&w, &mut fx);
    assert!(destroyed(&fx).is_empty() && e.vel.y == 0.0);
}

#[test]
fn a_turtle_sheds_a_scute_when_it_grows_up_if_mobs_drop_loot() {
    let mut w = World::new();
    let mut e = mob("turtle", Vec3::new(0.5, 0.0, 0.5), 26);
    e.m().x.no_ai = true;
    e.apply_age(-2);
    let mut fx = Vec::new();
    run(&mut e, &w, 1, &mut fx);
    assert!(!spawned_item(&fx, "turtle_scute"), "still a baby");
    run(&mut e, &w, 1, &mut fx);
    assert!(
        spawned_item(&fx, "turtle_scute"),
        "grown up it sheds a scute"
    );
    fx.clear();
    run(&mut e, &w, 5, &mut fx);
    assert!(!spawned_item(&fx, "turtle_scute"), "only once");

    // A baby fed until grown sheds it on its next tick, none with mob drops off.
    e.apply_age(-100);
    e.apply_age(0);
    run(&mut e, &w, 1, &mut fx);
    assert!(spawned_item(&fx, "turtle_scute"));
    fx.clear();
    w.drops = false;
    e.apply_age(-2);
    run(&mut e, &w, 4, &mut fx);
    assert!(e.mob().unwrap().x.age >= 0);
    assert!(!spawned_item(&fx, "turtle_scute"), "mob drops off keeps it");
}

#[test]
fn armadillo_shedding_needs_mob_drops_but_brushing_does_not() {
    let mut w = World::new();
    w.drops = false;
    let mut e = mob("armadillo", Vec3::new(0.5, 0.0, 0.5), 27);
    if let Some(r) = e.roll_mut() {
        r.scute_time = 1;
    }
    let mut fx = Vec::new();
    run(&mut e, &w, 5, &mut fx);
    assert!(!spawned_item(&fx, "armadillo_scute"));
    assert!(
        e.roll_state().unwrap().scute_time <= 0,
        "the timer runs on and waits"
    );
    assert!(e.brush_off_scute(&mut fx), "a brush ignores the rule");
    assert!(spawned_item(&fx, "armadillo_scute"));
    fx.clear();
    w.drops = true;
    run(&mut e, &w, 1, &mut fx);
    assert!(
        spawned_item(&fx, "armadillo_scute"),
        "it sheds once allowed"
    );
    assert!((6000..12000).contains(&e.roll_state().unwrap().scute_time));
}

#[test]
fn turtle_steering_swims_up_and_crawls_ashore() {
    let mut e = mob("turtle", Vec3::new(0.5, -3.0, 0.5), 28);
    if let Some(h) = e.home_mut() {
        h.pos = [100, 0, 0];
    }
    e.in_water = true;
    e.on_ground = false;
    super::nav::follow_path(&mut e, vec![[0, -3, 0], [0, -1, 0]], 1.0);
    e.m().move_ctl.set_wanted(Vec3::new(0.5, -1.0, 0.5), 1.0);
    super::turtle::move_tick(&mut e);
    // Far from home it swims a little faster than the floor of 0.08.
    let speed = e.mob().unwrap().speed;
    assert!((speed - 0.10125).abs() < 1e-6, "swim speed {speed}");
    assert!(
        (e.vel.y - (0.005 + 0.10125 * 0.1)).abs() < 1e-6,
        "floats and swims up, {}",
        e.vel.y
    );
    assert!(e.turtle_sinks(), "an idle swimmer far from home sinks");

    // Ashore it crawls at half speed.
    e.vel = Vec3::ZERO;
    e.in_water = false;
    e.on_ground = true;
    e.m().speed = 0.25;
    e.m().move_ctl.set_wanted(Vec3::new(4.5, -3.0, 0.5), 1.0);
    super::turtle::move_tick(&mut e);
    let speed = e.mob().unwrap().speed;
    assert!((speed - 0.140625).abs() < 1e-6, "crawl speed {speed}");
    assert_eq!(e.vel.y, 0.0);

    // Without a path it stops, and near home on its way it stops sinking.
    e.m().nav.stop();
    super::turtle::move_tick(&mut e);
    assert_eq!(e.mob().unwrap().speed, 0.0);
    if let Some(h) = e.home_mut() {
        h.pos = [5, -3, 0];
        h.going_home = true;
    }
    assert!(!e.turtle_sinks());
}

#[test]
fn a_turtle_with_eggs_swims_up_from_the_sea_floor_to_lay_them() {
    let mut w = World::new();
    let water = magnetite_data::blocks::default_state("water").unwrap();
    // A pool three deep with steep sides, then a sand beach level with its surface.
    for x in -14..=-1 {
        for z in -4..=4 {
            for y in -3..=-1 {
                w.blocks.blocks.insert([x, y, z], water);
            }
        }
    }
    beach(&mut w, 0, 8);
    let mut e = mob("turtle", Vec3::new(-8.5, -3.0, 0.5), 29);
    if let Some(h) = e.home_mut() {
        h.pos = [4, 0, 0];
    }
    e.set_has_egg(true);
    let mut fx = Vec::new();
    let mut laid = None;
    let mut ashore = None;
    for t in 0..4000 {
        run(&mut e, &w, 1, &mut fx);
        if ashore.is_none() && e.pos.y >= 0.0 && e.pos.x > 0.0 {
            ashore = Some(t);
        }
        laid = fx.iter().find_map(|f| match f {
            Effect::Game(GameOp::SetBlock { pos, .. }) => Some(*pos),
            _ => None,
        });
        if laid.is_some() {
            break;
        }
    }
    let at = laid.unwrap_or_else(|| panic!("no eggs, turtle at {:?}", e.pos));
    assert!(ashore.is_some(), "it climbed out of the pool");
    assert!(
        (0..=8).contains(&at[0]) && at[1] == 0,
        "eggs on the beach {at:?}"
    );
    assert!(!e.has_egg());
}
