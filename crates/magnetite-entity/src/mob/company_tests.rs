// Mobs that follow food, flee, follow owners and pick targets.

use super::new_mob;
use crate::entity::{
    DamageSource, Effect, Entity, Fights, GameOp, Level, NearEntity, NearPlayer, kind_name, spawned,
};
use crate::entity_events::reason;
use crate::math::{Aabb, Rng, Vec3};
use crate::mob::equip::MAINHAND;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_protocol::types::ItemStack;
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
fn animals_follow_a_player_with_their_food() {
    for (name, food) in [
        ("cow", "wheat"),
        ("chicken", "wheat_seeds"),
        ("pig", "carrot"),
        ("goat", "wheat"),
        ("strider", "warped_fungus"),
    ] {
        let mut w = World::of(vec![near(PLAYER, "player", at(8.5))]);
        let mut e = mob(name);
        w.food = Some(item("stone"));
        run(&mut e, &w, 20);
        e.pos = at(0.5);
        w.food = Some(item(food));
        run(&mut e, &w, 160);
        assert!(gap(&e, 8.5) < 4.0, "{name} stayed at {:?}", e.pos);
    }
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
fn creepers_run_from_cats_and_skeletons_from_wolves() {
    for (name, threat) in [
        ("creeper", "cat"),
        ("creeper", "ocelot"),
        ("skeleton", "wolf"),
        ("rabbit", "wolf"),
        ("vindicator", "creaking"),
    ] {
        let w = World::of(vec![near(7, threat, at(3.5))]);
        let mut e = mob(name);
        run(&mut e, &w, 80);
        assert!(gap(&e, 3.5) > 5.0, "{name} near a {threat} at {:?}", e.pos);
    }
}

#[test]
fn cats_fear_players_until_they_are_tamed() {
    let w = World::of(vec![near(PLAYER, "player", at(5.5))]);
    let mut wild = mob("cat");
    run(&mut wild, &w, 100);
    assert!(gap(&wild, 5.5) > 8.0, "at {:?}", wild.pos);
    let mut tame = owned("cat");
    run(&mut tame, &w, 100);
    assert!(gap(&tame, 5.5) < 8.0, "at {:?}", tame.pos);
}

#[test]
fn pets_follow_their_owner_and_sit_on_order() {
    for name in ["wolf", "cat"] {
        let w = World::of(vec![near(PLAYER, "player", at(11.5))]);
        let mut pet = owned(name);
        let close = (0..1200).any(|_| {
            run(&mut pet, &w, 1);
            gap(&pet, 11.5) < 3.0
        });
        assert!(close, "{name} at {:?}", pet.pos);
        let mut sits = owned(name);
        sits.toggle_sit();
        let fx = run(&mut sits, &w, 120);
        assert!(gap(&sits, 0.5) < 1.0, "{name} at {:?}", sits.pos);
        let jumps = |f: &Effect| matches!(f, Effect::Game(GameOp::JoinOwner(_)));
        assert!(!fx.iter().any(jumps));
        let far = World::of(vec![near(PLAYER, "player", at(30.5))]);
        let mut pet = owned(name);
        assert!(run(&mut pet, &far, 40).iter().any(jumps));
    }
}

#[test]
fn pets_sit_while_their_owner_is_away() {
    fake::listen();
    for name in ["wolf", "cat", "parrot"] {
        let mut pet = owned(name);
        run(&mut pet, &World::default(), 40);
        assert!(pet.is_sitting() && !pet.m().x.sitting, "{name}");
        assert!(fake::fired().iter().any(|f| f.0 == ids::SIT), "{name}");
        let back = World::of(vec![near(PLAYER, "player", at(1.5))]);
        run(&mut pet, &back, 4);
        assert!(!pet.is_sitting(), "{name} stands up again");
        pet.order_sit(true);
        run(&mut pet, &back, 4);
        assert!(pet.is_sitting(), "{name} sits on order");
    }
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
fn a_pet_appears_next_to_its_owner() {
    let w = World::default();
    let mut pet = owned("wolf");
    for _ in 0..5 {
        pet.pos = at(0.5);
        pet.join_owner(&w, at(40.5));
        if gap(&pet, 0.5) > 1.0 {
            break;
        }
    }
    assert!((1.5..6.0).contains(&gap(&pet, 40.5)), "at {:?}", pet.pos);
}

#[test]
fn wolves_join_the_fights_of_their_owner() {
    fake::listen();
    for (hurt_by, victim, why) in [
        (Some((7, 1)), None, reason::TARGET_ATTACKED_OWNER),
        (None, Some((7, 1)), reason::OWNER_ATTACKED_TARGET),
    ] {
        fake::fired();
        let mut w = World::of(vec![
            near(PLAYER, "player", at(2.5)),
            near(7, "zombie", at(5.5)),
        ]);
        let mut wolf = owned("wolf");
        run(&mut wolf, &w, 4);
        assert_eq!(wolf.m().x.target, None);
        let fight = Fights {
            hurt: Some((DamageSource::plain("minecraft:mob_attack"), 1)),
            hurt_by,
            victim,
            ..Default::default()
        };
        w.fights.insert(PLAYER, fight);
        run(&mut wolf, &w, 4);
        assert_eq!(wolf.m().x.target, Some(7));
        assert!(asked().contains(&(5, 7, why.to_owned())));
    }
}

#[test]
fn pets_never_fight_creepers_or_pets_of_their_owner() {
    let mut w = World::of(vec![
        near(PLAYER, "player", at(2.5)),
        near(7, "creeper", at(5.5)),
        near(8, "wolf", at(4.5)),
    ]);
    w.owners.insert(8, Uuid::from_u128(1));
    for (n, other) in [7, 8].into_iter().enumerate() {
        let fight = Fights {
            victim: Some((other, 1 + n as u64)),
            ..Default::default()
        };
        w.fights.insert(PLAYER, fight);
        let mut wolf = owned("wolf");
        run(&mut wolf, &w, 6);
        assert_eq!(wolf.m().x.target, None, "it went for {other}");
    }
}

#[test]
fn golems_defend_villagers_from_hated_players_and_monsters() {
    fake::listen();
    fake::fired();
    let mut w = World::of(vec![
        near(PLAYER, "player", at(5.5)),
        near(7, "villager", at(3.5)),
    ]);
    let mut golem = mob("iron_golem");
    run(&mut golem, &w, 20);
    assert_eq!(golem.m().x.target, None);
    w.hated = true;
    run(&mut golem, &w, 20);
    assert_eq!(golem.m().x.target, Some(PLAYER));
    assert!(asked().contains(&(5, PLAYER, reason::DEFEND_VILLAGE.to_owned())));
    for (kind, fights) in [("zombie", true), ("creeper", false), ("cow", false)] {
        let w = World::of(vec![near(9, kind, at(6.5))]);
        let mut golem = mob("iron_golem");
        run(&mut golem, &w, 120);
        assert_eq!(golem.m().x.target == Some(9), fights, "{kind}");
    }
}

#[test]
fn hunters_go_for_their_prey() {
    for (name, prey, hunts) in [
        ("fox", "chicken", true),
        ("fox", "cow", false),
        ("wolf", "sheep", true),
        ("wolf", "cow", false),
        ("zombie", "villager", true),
        ("zombie", "iron_golem", true),
        ("skeleton", "iron_golem", true),
        ("ocelot", "chicken", true),
        ("llama", "wolf", true),
        ("snow_golem", "zombie", true),
    ] {
        // Llamas only notice wolves close by.
        let far = if name == "llama" { 3.5 } else { 7.5 };
        let w = World::of(vec![near(9, prey, at(far))]);
        let mut e = mob(name);
        let mut target = false;
        for _ in 0..600 {
            run(&mut e, &w, 1);
            target |= e.m().x.target == Some(9);
            e.pos = at(0.5);
        }
        assert_eq!(target, hunts, "{name} and {prey}");
    }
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

#[test]
fn skeletons_fight_with_what_they_hold() {
    let w = World::default();
    let mut s = mob("skeleton");
    let shoots = |e: &mut Entity<()>| {
        let all = e.m().goals.infos("skeleton");
        let has = |key: &str| all.iter().any(|g| g.key == key);
        (has("ranged_bow_attack"), has("skeleton_melee"))
    };
    run(&mut s, &w, 2);
    assert_eq!(shoots(&mut s), (false, true));
    s.set_equipment(MAINHAND, ItemStack::new(item("bow"), 1));
    run(&mut s, &w, 2);
    assert_eq!(shoots(&mut s), (true, false));
    s.set_equipment(MAINHAND, ItemStack::new(item("stone_sword"), 1));
    run(&mut s, &w, 2);
    assert_eq!(shoots(&mut s), (false, true));
}

#[test]
fn a_burning_mob_runs_to_water() {
    let mut w = World::default();
    let water = magnetite_data::blocks::default_state("water").expect("water");
    w.blocks.blocks.insert([4, -1, 0], water);
    let mut cow = mob("cow");
    cow.m().x.fire_ticks = 100;
    assert_eq!(cow.water_to_douse(&w), Some(Vec3::new(4.0, -1.0, 0.0)));
    cow.m().x.fire_ticks = 0;
    assert_eq!(cow.water_to_douse(&w), None);
}

#[test]
fn hard_spawns_carry_random_bonuses() {
    let mut leaders = 0;
    for _ in 0..400 {
        let kind = magnetite_data::entities::by_name("zombie").unwrap();
        let mut z: Entity<()> =
            spawned(new_mob(5, kind, Vec3::ZERO, crate::entity::entity_rng()).unwrap());
        z.finalize_equipment(3, 1.0);
        let (calls, chance) = z.mob_attribute("spawn_reinforcements").unwrap();
        assert!((0.0..0.1001).contains(&calls.base));
        let (range, _) = z.mob_attribute("follow_range").unwrap();
        let ids: Vec<&str> = range.modifiers.iter().map(|m| m.id.as_str()).collect();
        assert!(ids.contains(&"minecraft:random_spawn_bonus"));
        if chance >= 0.5 {
            leaders += 1;
            let m = z.mob().unwrap();
            assert!(m.max_health >= 40.0 && m.health == m.max_health);
            assert!(z.breaks_doors());
        }
    }
    assert!((4..60).contains(&leaders), "{leaders} leaders");
}
