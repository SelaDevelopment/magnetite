// Unit tests of witches healing raiders in a raid and leaving players alone meanwhile.

use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer, RaidFacts, spawned};
use crate::ext::Ext;
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::types::{EffectDetails, ItemStack, MetaValue, StatusEffectInstance};
use std::cell::Cell;

/// Network id of the raider in these tests.
const RAIDER: i32 = 2;
/// Network id of the player in these tests.
const PLAYER: i32 = 3;

struct Raid {
    blocks: TestWorld,
    now: Cell<u64>,
    raider: NearEntity,
    hp: f32,
    raid: bool,
    player: Option<NearPlayer>,
    lead: Option<Vec3>,
    difficulty: u8,
}

impl Raid {
    fn new(raid: bool, hp: f32) -> Self {
        let kind = magnetite_data::entities::by_name("pillager").unwrap();
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(0),
            raider: NearEntity {
                id: RAIDER,
                kind: kind.id,
                size: crate::Size::of_id(kind.id),
                pos: Vec3::new(4.5, 0.0, 0.5),
                alive: true,
                attackable: true,
                is_player: false,
                love: false,
                adult: true,
            },
            hp,
            raid,
            player: None,
            lead: None,
            difficulty: 2,
        }
    }
}

impl BlockView for Raid {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Raid {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|p| p.id == id)
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        (id == RAIDER).then_some(NearPlayer {
            id,
            pos: self.raider.pos,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn entities_near(&self, _area: &crate::math::Aabb, out: &mut Vec<NearEntity>) {
        out.push(self.raider);
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        (id == RAIDER).then_some(self.raider.kind)
    }
    fn health_of(&self, id: i32) -> Option<f32> {
        (id == RAIDER).then_some(self.hp)
    }
    fn velocity_of(&self, id: i32) -> Option<Vec3> {
        self.lead.filter(|_| id == RAIDER)
    }
    fn difficulty(&self) -> u8 {
        self.difficulty
    }
    fn raid_at(&self, _pos: [i32; 3]) -> Option<RaidFacts> {
        self.raid.then_some(RaidFacts {
            active: true,
            started: true,
            ..Default::default()
        })
    }
}

fn witch() -> Entity<()> {
    let kind = magnetite_data::entities::by_name("witch").unwrap();
    let mut w = spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(21)).unwrap());
    w.on_ground = true;
    w.m().x.raid = Some(Default::default());
    w
}

// The potion of a stack.
fn potion_of(stack: &ItemStack) -> Option<String> {
    let id = crate::item_info::potion_contents(stack).potion?.0 as u32;
    Some(magnetite_data::registries::POTION.name(id)?.to_owned())
}

// The potion of the first splash potion the witch threw.
fn thrown(fx: &[Effect]) -> Option<String> {
    fx.iter().find_map(|f| match f {
        Effect::Spawn(e) => match e.ext() {
            Some(Ext::Potion(p)) => potion_of(&p.item),
            _ => None,
        },
        _ => None,
    })
}

fn throw_within(w: &mut Entity<()>, level: &Raid, ticks: u64) -> Option<String> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        level.now.set(level.now.get() + 1);
        w.tick_mob(level, &mut fx);
        if let Some(p) = thrown(&fx) {
            return Some(p);
        }
    }
    None
}

// A bottle with effects of its own.
fn bottle(effects: &[(&str, i32)]) -> ItemStack {
    let id = magnetite_data::registries::ITEM
        .id("potion")
        .expect("a potion");
    let mut item = ItemStack::new(id as i32, 1);
    let effect = |&(name, duration): &(&str, i32)| StatusEffectInstance {
        effect: magnetite_data::registries::MOB_EFFECT
            .id(name)
            .expect("an effect") as i32,
        details: EffectDetails {
            amplifier: 0,
            duration,
            ambient: false,
            show_particles: true,
            show_icon: true,
            hidden: None,
        },
    };
    let mut contents = crate::item_info::potion_contents(&item);
    contents.custom_effects = effects.iter().map(effect).collect();
    crate::item_info::set_potion_contents(&mut item, contents);
    item
}

#[test]
fn a_witch_gets_every_effect_of_what_it_drinks() {
    let level = Raid::new(false, 20.0);
    let mut w = witch();
    w.m().health = 10.0;
    let drink = bottle(&[("instant_health", 1), ("strength", 600)]);
    w.set_equipment(crate::mob::equip::MAINHAND, drink);
    w.meta.set(
        magnetite_data::entity_data::witch::DATA_USING_ITEM.index,
        MetaValue::Boolean(true),
    );
    w.caster().drinking = 0;
    w.witch_tick(&level, &mut Vec::new());
    assert!(w.has_mob_effect("instant_health") && w.has_mob_effect("strength"));
    assert_eq!(w.m().health, 10.0);
    // The next tick heals and ends it.
    w.tick_mob_effects(1, &mut Vec::new());
    assert!(!w.has_mob_effect("instant_health") && w.has_mob_effect("strength"));
    assert_eq!(w.m().health, 14.0);
}

#[test]
fn a_witch_in_a_raid_heals_a_hurt_raider() {
    let level = Raid::new(true, 3.0);
    let mut w = witch();
    assert_eq!(
        throw_within(&mut w, &level, 400).as_deref(),
        Some("minecraft:healing")
    );
    assert_eq!(w.m().x.target, None, "the witch lets go after the throw");
    assert!(w.witch_heal_cooldown() > 0, "and waits before the next one");
}

#[test]
fn a_raider_with_health_left_gets_regeneration() {
    let level = Raid::new(true, 20.0);
    let mut w = witch();
    assert_eq!(
        throw_within(&mut w, &level, 400).as_deref(),
        Some("minecraft:regeneration")
    );
}

#[test]
fn without_a_raid_the_witch_leaves_raiders_alone() {
    let level = Raid::new(false, 3.0);
    let mut w = witch();
    assert_eq!(throw_within(&mut w, &level, 400), None);
    assert_eq!(w.m().x.target, None);
}

#[test]
fn players_wait_while_the_heal_cooldown_runs() {
    let mut level = Raid::new(true, 20.0);
    level.player = Some(NearPlayer {
        id: PLAYER,
        pos: Vec3::new(-3.5, 0.0, 0.5),
        eye_height: 1.62,
        attackable: true,
    });
    let mut w = witch();
    let mut fx = Vec::new();
    let mut picked = false;
    for _ in 0..400 {
        level.now.set(level.now.get() + 1);
        w.tick_mob(&level, &mut fx);
        if w.m().x.target == Some(RAIDER) {
            picked = true;
            break;
        }
        // Players are fair game until a raider is chosen.
        w.m().x.target = None;
    }
    assert!(picked, "the witch picked the raider");
    // One hundred ticks.
    assert_eq!(w.witch_heal_cooldown(), 99);
    while w.witch_heal_cooldown() > 1 {
        level.now.set(level.now.get() + 1);
        w.tick_mob(&level, &mut fx);
        assert_ne!(w.m().x.target, Some(PLAYER), "no player while cooling down");
    }
    let mut player = false;
    for _ in 0..4000 {
        level.now.set(level.now.get() + 1);
        w.tick_mob(&level, &mut fx);
        player |= w.m().x.target == Some(PLAYER);
    }
    assert!(
        player,
        "the player is a target again once the cooldown ran out"
    );
}

// Horizontal heading of the first thrown potion.
fn heading(fx: &[Effect]) -> f64 {
    let v = fx
        .iter()
        .find_map(|f| match f {
            Effect::Spawn(e) if e.ext().is_some() => Some(e.vel),
            _ => None,
        })
        .expect("a potion");
    v.z / v.x
}

#[test]
fn the_aim_leads_a_moving_target() {
    let mut level = Raid::new(true, 20.0);
    // On hard the throw barely spreads.
    level.difficulty = 3;
    let t = level.living(RAIDER).unwrap();
    let mut still = Vec::new();
    witch().ranged_attack(&t, 1.0, &level, &mut still);
    assert!(heading(&still).abs() < 0.05, "{}", heading(&still));
    // A target running two blocks a tick along z is met where it will be.
    level.lead = Some(Vec3::new(0.0, 0.0, 2.0));
    let mut led = Vec::new();
    witch().ranged_attack(&t, 1.0, &level, &mut led);
    assert!((heading(&led) - 0.5).abs() < 0.05, "{}", heading(&led));
}
