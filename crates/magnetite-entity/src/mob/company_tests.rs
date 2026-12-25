// Mobs that follow food, flee, follow owners and pick targets.

use super::new_mob;
use crate::entity::{Effect, Entity, Fights, Level, NearEntity, NearPlayer, kind_name, spawned};
use crate::entity_events::reason;
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use std::cell::Cell;
use std::collections::HashMap;
use uuid::Uuid;

const PLAYER: i32 = 50;

#[derive(Default)]
struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    crowd: Vec<NearEntity>,
    food: Option<i32>,
    fights: HashMap<i32, Fights>,
    owners: HashMap<i32, Uuid>,
    hated: bool,
}

fn near(id: i32, kind: &str, pos: Vec3) -> NearEntity {
    let kind = magnetite_data::entities::by_name(kind).expect("a type").id;
    NearEntity {
        id,
        kind,
        size: crate::Size::of_id(kind),
        pos,
        alive: true,
        attackable: true,
        is_player: kind_name(kind) == "minecraft:player",
        love: false,
        adult: true,
    }
}

impl World {
    fn of(crowd: Vec<NearEntity>) -> Self {
        Self {
            crowd,
            ..Default::default()
        }
    }

    fn seen(n: &NearEntity) -> NearPlayer {
        NearPlayer {
            id: n.id,
            pos: n.pos,
            eye_height: 1.6,
            attackable: n.attackable,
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
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.nearest_player_where(pos, range, &|_| true)
    }
    fn nearest_player_where(
        &self,
        pos: Vec3,
        range: f64,
        test: &dyn Fn(&NearPlayer) -> bool,
    ) -> Option<NearPlayer> {
        self.crowd
            .iter()
            .filter(|n| n.is_player && n.pos.distance_sqr(pos) <= range * range)
            .map(Self::seen)
            .filter(|p| test(p))
            .min_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)))
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        let n = self.crowd.iter().find(|n| n.id == id && n.is_player)?;
        Some(Self::seen(n))
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.crowd.iter().find(|n| n.id == id).map(Self::seen)
    }
    fn entity(&self, id: i32) -> Option<NearEntity> {
        self.crowd.iter().copied().find(|n| n.id == id)
    }
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.crowd.iter().filter(|n| n.bbox().intersects(area)));
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        self.entity(id).map(|n| n.kind)
    }
    fn place_of(&self, id: i32) -> Option<(Vec3, u32)> {
        self.entity(id).map(|n| (n.pos, n.kind))
    }
    fn holds(&self, id: i32, test: &dyn Fn(i32) -> bool) -> bool {
        id == PLAYER && self.food.is_some_and(test)
    }
    fn fights(&self, id: i32) -> Option<Fights> {
        self.fights.get(&id).copied()
    }
    fn owner_of(&self, id: i32) -> Option<Uuid> {
        self.owners.get(&id).copied()
    }
    fn tamed(&self, id: i32) -> bool {
        self.owners.contains_key(&id)
    }
    fn uuid_of(&self, id: i32) -> Option<Uuid> {
        (id == PLAYER).then(|| Uuid::from_u128(1))
    }
    fn reputation(&self, _villager: i32, _player: i32) -> i32 {
        if self.hated { -100 } else { 0 }
    }
}

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    let mut e = spawned(new_mob(5, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).expect("a mob"));
    e.on_ground = true;
    e
}

fn item(name: &str) -> i32 {
    magnetite_data::registries::ITEM.id(name).expect("an item") as i32
}

fn run(e: &mut Entity<()>, w: &World, ticks: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, &mut fx);
    }
    fx
}

fn at(x: f64) -> Vec3 {
    Vec3::new(x, 0.0, 0.5)
}

fn gap(e: &Entity<()>, x: f64) -> f64 {
    (e.pos - at(x)).length()
}

// True while a goal of the mob runs.
fn busy(e: &mut Entity<()>, key: &str) -> bool {
    let m = e.m();
    let all = m.goals.infos(m.x.name);
    all.iter().any(|g| g.running && g.key == key)
}

// The mobs, targets and reasons of the fired target events.
fn asked() -> Vec<(i32, i32, String)> {
    fake::fired()
        .into_iter()
        .filter(|(id, _)| *id == ids::ENTITY_TARGET)
        .map(|(_, p)| {
            let mut r = fake::read(&p);
            let mut who = || {
                let id = r.int().unwrap();
                r.str();
                (0..3).for_each(|_| assert!(r.double().is_some()));
                id
            };
            let (me, to) = (who(), who());
            (me, to, r.str().unwrap())
        })
        .collect()
}

fn owned(name: &str) -> Entity<()> {
    let mut pet = mob(name);
    pet.set_owner_uuid(Uuid::from_u128(1));
    pet.m().x.owner = Some(PLAYER);
    pet
}

#[test]
fn plugins_stop_and_redirect_a_tempted_animal() {
    fake::listen();
    fake::fired();
    let mut w = World::of(vec![near(PLAYER, "player", at(8.5))]);
    w.food = Some(item("wheat"));
    let mut cow = mob("cow");
    run(&mut cow, &w, 40);
    let all = asked();
    assert!(!all.is_empty());
    assert!(
        all.iter()
            .all(|a| *a == (5, PLAYER, reason::TEMPT.to_owned()))
    );
    assert!(gap(&cow, 8.5) < 7.5);
    fake::answer(ids::ENTITY_TARGET, vec![CANCELLED]);
    let mut cow = mob("cow");
    for _ in 0..40 {
        run(&mut cow, &w, 1);
        assert!(!busy(&mut cow, "tempt"));
    }
    fake::clear_answers();
}

#[test]
fn plugins_may_keep_a_pet_on_its_feet() {
    fake::listen();
    fake::answer(ids::SIT, vec![CANCELLED]);
    let mut pet = owned("wolf");
    pet.order_sit(true);
    run(&mut pet, &World::default(), 40);
    assert!(!pet.is_sitting());
    fake::clear_answers();
}

#[test]
fn babies_walk_after_a_grown_one_unless_plugins_refuse() {
    let w = World::of(vec![near(9, "goat", at(7.5))]);
    let mut kid = mob("goat");
    kid.apply_age(-24000);
    run(&mut kid, &w, 100);
    assert!(gap(&kid, 7.5) < 5.0, "at {:?}", kid.pos);
    fake::listen();
    fake::fired();
    fake::answer(ids::ENTITY_TARGET, vec![CANCELLED]);
    let mut kid = mob("goat");
    kid.apply_age(-24000);
    for _ in 0..40 {
        run(&mut kid, &w, 1);
        assert!(!busy(&mut kid, "follow_parent"));
    }
    let all = asked();
    assert!(all.contains(&(5, 9, reason::FOLLOW_LEADER.to_owned())));
    fake::clear_answers();
}
