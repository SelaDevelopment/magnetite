// Unit tests of villagers showing trades, sight scaled by visibility and level random draws.

use super::new_mob;
use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::types::{ItemCost, ItemStack, MerchantOffer};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

const PLAYER: i32 = 50;

// A flat world with players, how well they are seen and what they hold.
struct Square {
    blocks: TestWorld,
    now: Cell<u64>,
    players: RefCell<Vec<(i32, Vec3)>>,
    mobs: RefCell<Vec<NearEntity>>,
    seen: RefCell<HashMap<i32, f64>>,
    hands: RefCell<HashMap<i32, i32>>,
    rng: Option<RefCell<Rng>>,
}

impl Square {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(1000),
            players: RefCell::new(Vec::new()),
            mobs: RefCell::new(Vec::new()),
            seen: RefCell::new(HashMap::new()),
            hands: RefCell::new(HashMap::new()),
            rng: None,
        }
    }
}

fn kind(name: &str) -> u32 {
    magnetite_data::entities::by_name(name).unwrap().id
}

fn item(name: &str) -> i32 {
    magnetite_data::registries::ITEM.id(name).unwrap() as i32
}

fn near(name: &str, id: i32, pos: Vec3) -> NearEntity {
    NearEntity {
        id,
        kind: kind(name),
        size: crate::Size::of_id(kind(name)),
        pos,
        alive: true,
        attackable: true,
        is_player: name == "minecraft:player",
        love: false,
        adult: true,
    }
}

impl BlockView for Square {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Square {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn day_time(&self) -> i64 {
        1000
    }
    fn is_day(&self) -> bool {
        true
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.players
            .borrow()
            .iter()
            .filter(|(_, p)| p.distance_sqr(pos) <= range * range)
            .map(|&(id, pos)| NearPlayer {
                id,
                pos,
                eye_height: 1.62,
                attackable: true,
            })
            .next()
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.players
            .borrow()
            .iter()
            .find(|(i, _)| *i == id)
            .map(|&(id, pos)| NearPlayer {
                id,
                pos,
                eye_height: 1.62,
                attackable: true,
            })
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.player(id).or_else(|| {
            self.mobs
                .borrow()
                .iter()
                .find(|n| n.id == id)
                .map(|n| NearPlayer {
                    id,
                    pos: n.pos,
                    eye_height: 1.74,
                    attackable: true,
                })
        })
    }
    fn entities_near(&self, _area: &Aabb, out: &mut Vec<NearEntity>) {
        for &(id, pos) in self.players.borrow().iter() {
            out.push(near("minecraft:player", id, pos));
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
    fn visibility(&self, id: i32, _looker: u32) -> f64 {
        self.seen.borrow().get(&id).copied().unwrap_or(1.0)
    }
    fn main_hand(&self, id: i32) -> Option<i32> {
        self.hands.borrow().get(&id).copied()
    }
    fn level_rng(&self) -> Option<&RefCell<Rng>> {
        self.rng.as_ref()
    }
}

fn villager() -> Entity<()> {
    let k = magnetite_data::entities::by_name("minecraft:villager").unwrap();
    let mut e = spawned(new_mob(1, k, Vec3::new(0.5, 0.0, 0.5), Rng::new(7)).unwrap());
    e.on_ground = true;
    e.set_profession("farmer");
    let offer = |cost: &str, result: &str, uses: i32| MerchantOffer {
        cost_a: ItemCost {
            item: item(cost),
            count: 20,
            components: Vec::new(),
        },
        result: ItemStack::new(item(result), 1),
        cost_b: None,
        out_of_stock: false,
        uses,
        max_uses: 16,
        xp: 2,
        special_price_diff: 0,
        price_multiplier: 0.05,
        demand: 0,
    };
    if let Some(t) = e.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
        // Some experience keeps the profession without a workstation.
        t.xp = 1;
        t.offers = vec![
            offer("wheat", "emerald", 0),
            offer("emerald", "bread", 0),
            offer("emerald", "pumpkin_pie", 0),
            offer("emerald", "apple", 16),
        ];
    }
    e
}

fn think(e: &mut Entity<()>, w: &Square, fx: &mut Vec<Effect>) {
    w.now.set(w.now.get() + 1);
    e.villager_ai(w, fx);
}

fn held(e: &Entity<()>) -> i32 {
    e.equipment(super::equip::MAINHAND).item
}

#[test]
fn a_close_player_is_shown_what_its_hand_item_buys() {
    let w = Square::new();
    w.players
        .borrow_mut()
        .push((PLAYER, Vec3::new(2.5, 0.0, 0.5)));
    w.hands.borrow_mut().insert(PLAYER, item("wheat"));
    let mut v = villager();
    let mut fx = Vec::new();
    let mut shown = None;
    for t in 0..60 {
        think(&mut v, &w, &mut fx);
        if held(&v) == item("emerald") {
            shown = Some(t);
            break;
        }
    }
    assert!(shown.is_some(), "the villager holds up the emerald it pays");
    let b = v.villager_brain().unwrap();
    assert_eq!(b.interaction, Some(PLAYER));
    assert!(matches!(b.look, Some(super::brain::Track::Mob(PLAYER))));
    // An emerald buys bread and pie, the sold out apple is left out, and they take turns.
    w.hands.borrow_mut().insert(PLAYER, item("emerald"));
    think(&mut v, &w, &mut fx);
    assert_eq!(held(&v), item("bread"));
    let mut turns = vec![item("bread")];
    for _ in 0..80 {
        think(&mut v, &w, &mut fx);
        if turns.last() != Some(&held(&v)) {
            turns.push(held(&v));
        }
    }
    assert_eq!(
        turns,
        vec![item("bread"), item("pumpkin_pie"), item("bread")],
        "forty ticks each"
    );
    // An empty hand puts the item away, the look runs out and the player is let go.
    w.hands.borrow_mut().remove(&PLAYER);
    think(&mut v, &w, &mut fx);
    assert_eq!(held(&v), 0);
    let mut released = false;
    for _ in 0..41 {
        think(&mut v, &w, &mut fx);
        released |= v.villager_brain().unwrap().interaction.is_none();
    }
    assert!(released, "the behaviour stopped and dropped the target");
}

#[test]
fn babies_and_far_players_are_not_shown_trades() {
    let w = Square::new();
    w.players
        .borrow_mut()
        .push((PLAYER, Vec3::new(5.5, 0.0, 0.5)));
    w.hands.borrow_mut().insert(PLAYER, item("wheat"));
    let mut v = villager();
    let mut fx = Vec::new();
    for _ in 0..60 {
        think(&mut v, &w, &mut fx);
    }
    assert_eq!(
        held(&v),
        0,
        "five blocks is past the four of SetLookAndInteract"
    );
    assert_ne!(v.villager_brain().unwrap().interaction, Some(PLAYER));
    // A baby looks at a close player but has nothing to show.
    w.players.borrow_mut()[0].1 = Vec3::new(2.5, 0.0, 0.5);
    let mut kid = villager();
    kid.apply_age(-24000);
    for _ in 0..60 {
        think(&mut kid, &w, &mut fx);
    }
    assert_eq!(held(&kid), 0);
    assert!(
        kid.villager_brain()
            .unwrap()
            .shows
            .iter()
            .all(Option::is_none)
    );
}

#[test]
fn sneaking_and_invisible_players_are_seen_closer() {
    let w = Square::new();
    w.players
        .borrow_mut()
        .push((PLAYER, Vec3::new(14.5, 0.0, 0.5)));
    let mut v = villager();
    let mut b = v.m().x.villager.take().unwrap();
    v.sense_living(&mut b, &w);
    v.sense_players(&mut b, &w);
    assert!(b.near.iter().any(|s| s.id == PLAYER && s.visible));
    assert_eq!(b.nearest_player, Some(PLAYER));
    // Sneaking sees the player from twelve point eight, not fourteen.
    w.seen.borrow_mut().insert(PLAYER, 0.8);
    v.sense_living(&mut b, &w);
    v.sense_players(&mut b, &w);
    assert!(b.near.iter().any(|s| s.id == PLAYER && !s.visible));
    assert_eq!(b.nearest_player, None);
    // Nearly invisible, only from two blocks.
    w.seen.borrow_mut().insert(PLAYER, 0.01);
    w.players.borrow_mut()[0].1 = Vec3::new(2.4, 0.0, 0.5);
    v.sense_living(&mut b, &w);
    assert!(b.near.iter().any(|s| s.id == PLAYER && s.visible));
    w.players.borrow_mut()[0].1 = Vec3::new(3.0, 0.0, 0.5);
    v.sense_living(&mut b, &w);
    assert!(b.near.iter().any(|s| s.id == PLAYER && !s.visible));
}

#[test]
fn a_trader_does_not_flee_a_zombie_it_cannot_see() {
    let w = Square::new();
    let k = magnetite_data::entities::by_name("minecraft:wandering_trader").unwrap();
    let mut t: Entity<()> = spawned(new_mob(1, k, Vec3::new(0.5, 0.0, 0.5), Rng::new(19)).unwrap());
    t.on_ground = true;
    w.mobs
        .replace(vec![near("minecraft:zombie", 60, Vec3::new(5.5, 0.0, 0.5))]);
    assert!((0..30).find_map(|_| t.flee_path(&w, 0)).is_some());
    // An invisible bare zombie counts a tenth of armor, so it shows from two blocks.
    w.seen.borrow_mut().insert(60, 0.7 * 0.1);
    assert!((0..30).find_map(|_| t.flee_path(&w, 0)).is_none());
}

#[test]
fn brain_rolls_draw_from_the_level_random() {
    let mut w = Square::new();
    w.rng = Some(RefCell::new(Rng::new(3)));
    w.players
        .borrow_mut()
        .push((PLAYER, Vec3::new(2.5, 0.0, 0.5)));
    w.hands.borrow_mut().insert(PLAYER, item("wheat"));
    let mut v = villager();
    let before = v.villager_brain().unwrap().level_rng.clone();
    let level_before = w.rng.as_ref().unwrap().borrow().clone();
    let mut fx = Vec::new();
    for _ in 0..60 {
        think(&mut v, &w, &mut fx);
    }
    assert_eq!(held(&v), item("emerald"));
    // The show length came from the level, the stand in stayed put.
    assert_eq!(
        format!("{:?}", v.villager_brain().unwrap().level_rng),
        format!("{before:?}")
    );
    assert_ne!(
        format!("{:?}", w.rng.as_ref().unwrap().borrow()),
        format!("{level_before:?}")
    );
}

#[test]
fn hoglin_rolls_leave_the_hoglin_random_alone() {
    let mut w = Square::new();
    w.rng = Some(RefCell::new(Rng::new(9)));
    let k = magnetite_data::entities::by_name("minecraft:hoglin").unwrap();
    let mut h: Entity<()> = spawned(new_mob(1, k, Vec3::new(0.5, 0.0, 0.5), Rng::new(4)).unwrap());
    let before = format!("{:?}", h.rng);
    for _ in 0..20 {
        let d = h.hoglin_damage(6.0, &w);
        assert!((3.0..9.0).contains(&d), "{d}");
    }
    assert_eq!(
        format!("{:?}", h.rng),
        before,
        "the level rolled the damage"
    );
}
