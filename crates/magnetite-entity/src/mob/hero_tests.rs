// Unit tests of villager trading, hero gifts, raid celebrations and the wandering trader.

use super::brain::{Activity, Track};
use super::brain_hero::{GIFT_IDLE, celebration_rocket, gift_table};
use super::new_mob;
use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer, RaidFacts, spawned};
use crate::ext::Ext;
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::{ComponentValue, Holder};
use magnetite_protocol::{Decode, read_varint};
use std::cell::{Cell, RefCell};

const PLAYER: i32 = 50;

// A flat stone world with players, mobs, a raid and a clock.
struct Town {
    blocks: TestWorld,
    now: Cell<u64>,
    day: Cell<i64>,
    bright: Cell<bool>,
    players: RefCell<Vec<(i32, Vec3)>>,
    mobs: RefCell<Vec<NearEntity>>,
    heroes: Vec<i32>,
    screen: Cell<Option<(i32, i32)>>,
    raid: Cell<Option<RaidFacts>>,
}

impl Town {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(1000),
            day: Cell::new(1000),
            bright: Cell::new(true),
            players: RefCell::new(Vec::new()),
            mobs: RefCell::new(Vec::new()),
            heroes: Vec::new(),
            screen: Cell::new(None),
            raid: Cell::new(None),
        }
    }

    fn put_player(&self, id: i32, pos: Vec3) {
        let mut p = self.players.borrow_mut();
        p.retain(|(i, _)| *i != id);
        p.push((id, pos));
    }

    fn step(&self) {
        self.now.set(self.now.get() + 1);
    }
}

fn kind(name: &str) -> u32 {
    magnetite_data::entities::by_name(name).unwrap().id
}

fn near(name: &str, id: i32, pos: Vec3) -> NearEntity {
    NearEntity {
        id,
        kind: kind(name),
        size: crate::Size::of_id(kind(name)),
        pos,
        alive: true,
        attackable: true,
        is_player: false,
        love: false,
        adult: true,
    }
}

fn player_at(id: i32, pos: Vec3) -> NearPlayer {
    NearPlayer {
        id,
        pos,
        eye_height: 1.62,
        attackable: true,
    }
}

impl BlockView for Town {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Town {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn day_time(&self) -> i64 {
        self.day.get()
    }
    fn is_day(&self) -> bool {
        self.bright.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.players
            .borrow()
            .iter()
            .filter(|(_, p)| p.distance_sqr(pos) <= range * range)
            .min_by(|a, b| a.1.distance_sqr(pos).total_cmp(&b.1.distance_sqr(pos)))
            .map(|&(id, p)| player_at(id, p))
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.players
            .borrow()
            .iter()
            .find(|(i, _)| *i == id)
            .map(|&(i, p)| player_at(i, p))
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.player(id).or_else(|| {
            self.mobs.borrow().iter().find(|n| n.id == id).map(|n| {
                let k = magnetite_data::entities::by_id(n.kind).unwrap();
                NearPlayer {
                    id,
                    pos: n.pos,
                    eye_height: k.eye_height as f64,
                    attackable: true,
                }
            })
        })
    }
    fn entities_near(&self, _area: &Aabb, out: &mut Vec<NearEntity>) {
        for &(id, pos) in self.players.borrow().iter() {
            let mut n = near("minecraft:player", id, pos);
            n.is_player = true;
            out.push(n);
        }
        out.extend(self.mobs.borrow().iter().copied());
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        if self.player(id).is_some() {
            return Some(kind("minecraft:player"));
        }
        self.mobs
            .borrow()
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.kind)
    }
    fn has_effect(&self, id: i32, effect: &str) -> bool {
        effect == "hero_of_the_village" && self.heroes.contains(&id)
    }
    fn merchant_of(&self, player: i32) -> Option<i32> {
        self.screen
            .get()
            .filter(|(p, _)| *p == player)
            .map(|(_, m)| m)
    }
    fn raid_at(&self, _pos: [i32; 3]) -> Option<RaidFacts> {
        self.raid.get()
    }
    fn sees_sky(&self, x: i32, y: i32, z: i32) -> bool {
        !self.blocks.blocks.iter().any(|(p, &s)| {
            p[0] == x && p[2] == z && p[1] >= y && magnetite_data::blocks::is_solid_render(s)
        })
    }
}

fn mob(name: &str, seed: u64) -> Entity<()> {
    let k = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(new_mob(1, k, Vec3::new(0.5, 0.0, 0.5), Rng::new(seed)).unwrap());
    e.on_ground = true;
    e
}

fn sounds(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Sound { packet, .. } => {
                let mut b = &packet[..];
                read_varint(&mut b).ok()?;
                match Sound::decode(&mut b).ok()?.sound {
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

fn spawned_items(fx: &[Effect]) -> Vec<(i32, Vec3, Option<uuid::Uuid>)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Spawn(s) => s.item().map(|i| (i.stack.item, s.vel, i.thrower)),
            _ => None,
        })
        .collect()
}

// Runs the villager brain for a tick.
fn think(e: &mut Entity<()>, town: &Town, fx: &mut Vec<Effect>) {
    town.step();
    e.villager_ai(town, fx);
}

#[test]
fn gift_tables_follow_the_profession() {
    let t = |baby, p| gift_table(baby, p);
    assert_eq!(
        t(false, "farmer"),
        "gameplay/hero_of_the_village/farmer_gift"
    );
    assert_eq!(
        t(false, "minecraft:librarian"),
        "gameplay/hero_of_the_village/librarian_gift"
    );
    assert_eq!(
        t(false, "nitwit"),
        "gameplay/hero_of_the_village/unemployed_gift"
    );
    assert_eq!(
        t(false, "none"),
        "gameplay/hero_of_the_village/unemployed_gift"
    );
    assert_eq!(t(true, "farmer"), "gameplay/hero_of_the_village/baby_gift");
    // Every table exists in the vanilla data.
    let ctx = crate::loot::LootContext::default();
    let book = magnetite_data::registries::ITEM.id("book").unwrap() as i32;
    let got = crate::loot::roll_loot(&t(false, "librarian"), &ctx, &mut Rng::new(4));
    assert_eq!(got.iter().map(|s| s.item).collect::<Vec<_>>(), vec![book]);
}

#[test]
fn gift_wait_counts_only_while_a_hero_is_seen() {
    let mut town = Town::new();
    town.heroes.push(PLAYER);
    let mut v = mob("minecraft:villager", 3);
    let mut fx = Vec::new();
    let mut b = v.m().x.villager.take().unwrap();
    // A player without the effect is no hero.
    b.nearest_player = Some(PLAYER + 1);
    town.put_player(PLAYER + 1, Vec3::new(2.5, 0.0, 0.5));
    v.start_gift(&mut b, &town, 1000, GIFT_IDLE);
    assert_eq!(b.gifts[GIFT_IDLE].next, 600);
    b.nearest_player = Some(PLAYER);
    town.put_player(PLAYER, Vec3::new(2.5, 0.0, 0.5));
    for t in 0..600 {
        v.start_gift(&mut b, &town, 1000 + t, GIFT_IDLE);
    }
    assert_eq!(b.gifts[GIFT_IDLE].next, 0);
    assert!(b.gifts[GIFT_IDLE].run.is_none());
    v.start_gift(&mut b, &town, 1600, GIFT_IDLE);
    assert_eq!(b.gifts[GIFT_IDLE].run, Some((1600, 1700)));
    assert_eq!(b.interaction, Some(PLAYER));
    assert_eq!(b.look, Some(Track::Mob(PLAYER)));
    // Too soon to throw.
    v.tick_gifts(&mut b, &town, 1610, &mut fx);
    assert!(spawned_items(&fx).is_empty());
    v.tick_gifts(&mut b, &town, 1621, &mut fx);
    let thrown = spawned_items(&fx);
    assert!(!thrown.is_empty(), "the gift flies");
    // An unemployed villager gives wheat seeds.
    assert!(thrown.iter().all(|(item, vel, by)| {
        crate::item_info::item_name(*item) == "wheat_seeds" && vel.x > 0.0 && *by == Some(v.uuid)
    }));
    assert!(b.gifts[GIFT_IDLE].given);
    // The run ends and the next gift waits ten to a hundred and ten seconds.
    v.tick_gifts(&mut b, &town, 1622, &mut fx);
    let g = &b.gifts[GIFT_IDLE];
    assert!(g.run.is_none() && (600..=6600).contains(&g.next), "{g:?}");
    assert_eq!(b.interaction, None);
    v.m().x.villager = Some(b);
}

#[test]
fn a_villager_walks_up_to_a_far_hero() {
    let mut town = Town::new();
    town.heroes.push(PLAYER);
    let mut v = mob("minecraft:villager", 5);
    v.set_profession("farmer");
    let mut b = v.m().x.villager.take().unwrap();
    town.put_player(PLAYER, Vec3::new(9.5, 0.0, 0.5));
    b.nearest_player = Some(PLAYER);
    b.gifts[GIFT_IDLE].next = 0;
    let mut fx = Vec::new();
    v.start_gift(&mut b, &town, 1000, GIFT_IDLE);
    v.tick_gifts(&mut b, &town, 1000, &mut fx);
    let w = b.walk.expect("walks to the hero");
    assert_eq!((w.to, w.speed, w.close), (Track::Mob(PLAYER), 0.5, 5));
    // Close by.
    town.put_player(PLAYER, Vec3::new(3.5, 0.0, 0.5));
    v.tick_gifts(&mut b, &town, 1030, &mut fx);
    let names: Vec<&str> = spawned_items(&fx)
        .iter()
        .map(|(i, _, _)| crate::item_info::item_name(*i))
        .collect();
    assert!(
        !names.is_empty()
            && names
                .iter()
                .all(|n| matches!(*n, "bread" | "pumpkin_pie" | "cookie")),
        "{names:?}"
    );
    v.m().x.villager = Some(b);
}

#[test]
fn a_trading_villager_follows_and_watches_its_player() {
    let town = Town::new();
    let mut v = mob("minecraft:villager", 7);
    let mut fx = Vec::new();
    town.put_player(PLAYER, Vec3::new(3.5, 0.0, 0.5));
    v.set_trading_player(Some(PLAYER));
    town.screen.set(Some((PLAYER, v.id)));
    think(&mut v, &town, &mut fx);
    let b = v.villager_brain().unwrap();
    assert!(b.trade_follow);
    assert_eq!(b.look, Some(Track::Mob(PLAYER)));
    let w = b.walk.expect("walks after the player");
    assert_eq!((w.to, w.speed, w.close), (Track::Mob(PLAYER), 0.5, 2));
    // Within two blocks it stands still and only watches.
    town.put_player(PLAYER, Vec3::new(1.5, 0.0, 1.5));
    v.m().nav.stop();
    let b = v.villager_brain_mut().unwrap();
    b.sink.running = false;
    think(&mut v, &town, &mut fx);
    assert!(v.m().nav.is_done(), "no walking next to the player");
    assert_eq!(v.villager_brain().unwrap().look, Some(Track::Mob(PLAYER)));
    // A player more than four blocks away is let go.
    town.put_player(PLAYER, Vec3::new(5.5, 0.0, 0.5));
    think(&mut v, &town, &mut fx);
    let b = v.villager_brain().unwrap();
    assert!(!b.trade_follow);
    assert!(b.walk.is_none_or(|w| w.to != Track::Mob(PLAYER)));
    // A hurt villager does not follow.
    town.put_player(PLAYER, Vec3::new(2.5, 0.0, 0.5));
    v.m().hurt_time = 5;
    think(&mut v, &town, &mut fx);
    assert!(!v.villager_brain().unwrap().trade_follow);
}

#[test]
fn a_closed_trading_screen_ends_the_trade() {
    let town = Town::new();
    let mut v = mob("minecraft:villager", 9);
    v.set_profession("farmer");
    assert!(v.trade_offers().is_some_and(|o| !o.0.is_empty()));
    v.set_trading_player(Some(PLAYER));
    town.screen.set(Some((PLAYER, v.id)));
    v.check_trading_player(&town);
    assert_eq!(v.trading_player(), Some(PLAYER));
    town.screen.set(None);
    v.check_trading_player(&town);
    assert_eq!(v.trading_player(), None);
    // A dying merchant stops trading.
    v.set_trading_player(Some(PLAYER));
    let mut fx = Vec::new();
    v.villager_died(None, &mut fx);
    assert_eq!(v.trading_player(), None);
}

fn victory() -> RaidFacts {
    RaidFacts {
        active: true,
        started: true,
        victory: true,
        ..Default::default()
    }
}

fn fireworks(fx: &[Effect]) -> Vec<i32> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Spawn(s) => match s.ext() {
                Some(Ext::Firework(d)) => match crate::item_info::patched(&d.item, "fireworks") {
                    Some(ComponentValue::Fireworks(f)) => Some(f.explosions[0].shape),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn villagers_celebrate_a_won_raid_with_fireworks() {
    let town = Town::new();
    town.raid.set(Some(victory()));
    let mut v = mob("minecraft:villager", 12);
    {
        let b = v.villager_brain_mut().unwrap();
        b.default_activity = Activity::Raid;
        b.activity = Activity::Raid;
    }
    let mut fx = Vec::new();
    think(&mut v, &town, &mut fx);
    let c = v.villager_brain().unwrap().celebrate.expect("celebrates");
    assert_eq!(c.end, town.now.get() as i64 + 600);
    for _ in 0..600 {
        think(&mut v, &town, &mut fx);
    }
    // It runs through its last tick and stops after.
    assert!(v.villager_brain().unwrap().celebrate.is_some());
    think(&mut v, &town, &mut fx);
    let heard = sounds(&fx);
    assert!(
        heard
            .iter()
            .any(|s| s == "minecraft:entity.villager.celebrate")
    );
    let shapes = fireworks(&fx);
    assert!(!shapes.is_empty(), "fireworks go up");
    assert!(shapes.iter().all(|&s| s == 4), "every rocket bursts");
    assert!(v.villager_brain().unwrap().celebrate.is_none(), "times out");
}

#[test]
fn a_roof_or_a_stopped_raid_ends_the_party() {
    let mut town = Town::new();
    town.raid.set(Some(victory()));
    // Glass lets the sky light through but blocks motion.
    let glass = magnetite_data::blocks::default_state("glass").unwrap();
    town.blocks.blocks.insert([0, 3, 0], glass);
    let mut v = mob("minecraft:villager", 13);
    let mut b = v.m().x.villager.take().unwrap();
    v.start_celebration(&mut b, &town, 1000, town.raid.get());
    assert!(b.celebrate.is_none(), "no party under a roof");
    town.blocks.blocks.clear();
    v.start_celebration(&mut b, &town, 1000, town.raid.get());
    assert!(b.celebrate.is_some());
    town.raid.set(None);
    let mut fx = Vec::new();
    v.tick_celebration(&mut b, &town, 1001, &mut fx);
    assert!(b.celebrate.is_none(), "the raid is gone");
    v.m().x.villager = Some(b);
}

#[test]
fn raid_status_moves_villagers_between_raid_activities() {
    let town = Town::new();
    let mut v = mob("minecraft:villager", 15);
    let mut fx = Vec::new();
    town.raid.set(Some(RaidFacts {
        active: true,
        ..Default::default()
    }));
    let until = |v: &mut Entity<()>, fx: &mut Vec<Effect>, a: Activity| {
        for _ in 0..600 {
            think(v, &town, fx);
            if v.villager_brain().unwrap().activity == a {
                return true;
            }
        }
        false
    };
    assert!(until(&mut v, &mut fx, Activity::PreRaid));
    assert_eq!(
        v.villager_brain().unwrap().default_activity,
        Activity::PreRaid
    );
    town.raid.set(Some(RaidFacts {
        active: true,
        started: true,
        ..Default::default()
    }));
    assert!(until(&mut v, &mut fx, Activity::Raid));
    assert_eq!(v.villager_brain().unwrap().default_activity, Activity::Raid);
    town.raid.set(None);
    assert!(until(&mut v, &mut fx, Activity::Idle));
    assert_eq!(v.villager_brain().unwrap().default_activity, Activity::Idle);
}

#[test]
fn the_celebration_rocket_is_one_colored_burst() {
    let r = celebration_rocket(1, 2);
    let Some(ComponentValue::Fireworks(f)) = crate::item_info::patched(&r, "fireworks") else {
        panic!("fireworks component");
    };
    assert_eq!(f.flight_duration, 2);
    assert_eq!(f.explosions.len(), 1);
    assert_eq!(f.explosions[0].shape, 4);
    assert_eq!(f.explosions[0].colors, vec![15435844]);
    assert!(f.explosions[0].fade_colors.is_empty());
}

fn tick_trader(e: &mut Entity<()>, town: &Town, n: usize, fx: &mut Vec<Effect>) {
    for _ in 0..n {
        town.step();
        e.tick_mob(town, fx);
    }
}

#[test]
fn a_trader_drinks_invisibility_at_night_and_milk_by_day() {
    crate::potion::set_potion_table(|name| {
        let spec = crate::potion::EffectSpec::named("invisibility", 0, 3600);
        spec.filter(|_| name == "invisibility")
            .into_iter()
            .collect()
    });
    let town = Town::new();
    town.bright.set(false);
    let mut t = mob("minecraft:wandering_trader", 17);
    let mut fx = Vec::new();
    tick_trader(&mut t, &town, 2, &mut fx);
    assert!(t.using_item(), "drinks in the dark");
    let potion = magnetite_data::registries::ITEM.id("potion").unwrap() as i32;
    assert_eq!(t.equipment(super::equip::MAINHAND).item, potion);
    tick_trader(&mut t, &town, 40, &mut fx);
    assert!(!t.using_item());
    assert!(t.invisible() && t.has_mob_effect("minecraft:invisibility"));
    assert!(t.equipment(super::equip::MAINHAND).is_empty());
    let heard = sounds(&fx);
    assert!(
        heard
            .iter()
            .any(|s| s == "minecraft:entity.wandering_trader.drink_potion")
    );
    assert!(
        heard
            .iter()
            .any(|s| s == "minecraft:entity.wandering_trader.disappeared")
    );
    // It drinks once.
    fx.clear();
    tick_trader(&mut t, &town, 10, &mut fx);
    assert!(!t.using_item());
    // At dawn the milk washes the potion away.
    town.bright.set(true);
    tick_trader(&mut t, &town, 2, &mut fx);
    let milk = magnetite_data::registries::ITEM.id("milk_bucket").unwrap() as i32;
    assert_eq!(t.equipment(super::equip::MAINHAND).item, milk);
    tick_trader(&mut t, &town, 40, &mut fx);
    assert!(!t.invisible() && !t.has_mob_effect("minecraft:invisibility"));
    let heard = sounds(&fx);
    assert!(
        heard
            .iter()
            .any(|s| s == "minecraft:entity.wandering_trader.drink_milk")
    );
    assert!(
        heard
            .iter()
            .any(|s| s == "minecraft:entity.wandering_trader.reappeared")
    );
    // A visible trader by day drinks nothing.
    tick_trader(&mut t, &town, 10, &mut fx);
    assert!(!t.using_item());
}

#[test]
fn a_trader_flees_threats_in_their_range() {
    let town = Town::new();
    let mut t = mob("minecraft:wandering_trader", 19);
    // Random spots on flat land often miss.
    let flee = |t: &mut Entity<()>, name: &str, x: f64, threat: usize| {
        town.mobs
            .replace(vec![near(name, 60, Vec3::new(x, 0.0, 0.5))]);
        (0..30).find_map(|_| t.flee_path(&town, threat))
    };
    // Zombies and their kin from eight blocks.
    let path = flee(&mut t, "minecraft:husk", 6.5, 0).expect("runs from a husk");
    let end = *path.nodes.last().unwrap();
    assert!(end[0] < 0, "away from the husk {path:?}");
    assert!(flee(&mut t, "minecraft:zombie", 9.5, 0).is_none());
    // Pillagers from fifteen.
    assert!(flee(&mut t, "minecraft:pillager", 14.5, 4).is_some());
    assert!(flee(&mut t, "minecraft:vindicator", 9.5, 2).is_none());
    assert!(flee(&mut t, "minecraft:vindicator", 7.5, 2).is_some());
    // A cow is no threat.
    assert!(flee(&mut t, "minecraft:cow", 3.5, 0).is_none());
    // A wall hides the threat.
    let mut walled = Town::new();
    let stone = magnetite_data::blocks::default_state("stone").unwrap();
    for y in 0..4 {
        for z in -4..=4 {
            walled.blocks.blocks.insert([3, y, z], stone);
        }
    }
    walled
        .mobs
        .replace(vec![near("minecraft:zombie", 60, Vec3::new(6.5, 0.0, 0.5))]);
    assert!(t.flee_path(&walled, 0).is_none());
    // The goal runs the trader off at flee speed.
    town.mobs
        .replace(vec![near("minecraft:zombie", 60, Vec3::new(4.5, 0.0, 0.5))]);
    let mut fx = Vec::new();
    tick_trader(&mut t, &town, 60, &mut fx);
    assert!(t.pos.x < -1.0, "runs away {:?}", t.pos);
}

#[test]
fn a_trader_stands_still_for_its_trading_player() {
    let town = Town::new();
    let mut t = mob("minecraft:wandering_trader", 21);
    let mut fx = Vec::new();
    town.put_player(PLAYER, Vec3::new(2.5, 0.0, 0.5));
    // It wanders off at first.
    t.set_trader_plan(0, Some([20, 0, 0]));
    tick_trader(&mut t, &town, 4, &mut fx);
    assert!(!t.m().nav.is_done(), "walks to its target");
    t.set_trading_player(Some(PLAYER));
    town.screen.set(Some((PLAYER, t.id)));
    tick_trader(&mut t, &town, 2, &mut fx);
    assert!(t.m().nav.is_done(), "stops for the trade");
    let eye = Vec3::new(2.5, 1.62, 0.5);
    assert!(
        t.m().look.wanted.distance_sqr(eye) < 1.0e-6,
        "watches the player"
    );
    assert_eq!(t.trading_player(), Some(PLAYER));
    // The trade ends once the player steps more than four blocks away.
    town.put_player(PLAYER, Vec3::new(5.5, 0.0, 0.5));
    tick_trader(&mut t, &town, 2, &mut fx);
    assert_eq!(t.trading_player(), None);
    // The interrupted wander goal forgot its target.
    let target = t
        .mob()
        .and_then(|m| m.x.trading.as_deref())
        .unwrap()
        .wander_target;
    assert_eq!(target, None);
}

#[test]
fn a_trader_stays_while_trading_and_keeps_its_home() {
    let town = Town::new();
    let mut t = mob("minecraft:wandering_trader", 23);
    t.set_trader_plan(2, None);
    t.set_trader_home(Some(([4, 0, 4], 16)));
    t.set_trading_player(Some(PLAYER));
    town.screen.set(Some((PLAYER, t.id)));
    town.put_player(PLAYER, Vec3::new(1.5, 0.0, 0.5));
    let mut fx = Vec::new();
    tick_trader(&mut t, &town, 5, &mut fx);
    assert!(!t.removed, "no leaving mid trade");
    let tag = crate::nbt::entity_to_nbt(&t).unwrap();
    let back = crate::nbt::entity_from_tag(&tag, 2).unwrap();
    let home = back
        .mob()
        .and_then(|m| m.x.trading.as_deref())
        .unwrap()
        .home;
    assert_eq!(home, Some(([4, 0, 4], 16)));
    town.screen.set(None);
    tick_trader(&mut t, &town, 3, &mut fx);
    assert!(t.removed, "leaves once the trade ends");
}
