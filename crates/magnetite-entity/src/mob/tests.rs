use super::*;
use crate::entity::{NearPlayer, spawned};
use crate::physics::tests::TestWorld;
use std::cell::Cell;

struct Arena {
    world: TestWorld,
    now: Cell<u64>,
    player: NearPlayer,
}

impl crate::physics::BlockView for Arena {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        crate::physics::BlockView::block(&self.world, x, y, z)
    }
}

impl Level for Arena {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        (self.player.pos.distance_sqr(pos) <= range * range).then_some(self.player)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        (id == self.player.id).then_some(self.player)
    }
}

fn arena(wall: bool) -> Arena {
    let mut world = TestWorld::default();
    if wall {
        let stone = magnetite_data::blocks::default_state("stone").unwrap();
        for z in -1..=1 {
            for y in 0..3 {
                world.blocks.insert([2, y, z], stone);
            }
        }
    }
    Arena {
        world,
        now: Cell::new(0),
        player: NearPlayer {
            id: 99,
            pos: Vec3::new(5.5, 0.0, 0.5),
            eye_height: 1.62,
            attackable: true,
        },
    }
}

fn spawn(name: &str, pos: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    spawned(new_mob(1, kind, pos, Rng::new(5)).unwrap())
}

fn run(e: &mut Entity<()>, a: &Arena, ticks: u64, fx: &mut Vec<Effect>) {
    for t in 1..=ticks {
        a.now.set(t);
        e.tick_mob(a, fx);
    }
}

#[test]
fn zombie_paths_around_a_wall_and_attacks() {
    let a = arena(true);
    let mut z = spawn("zombie", Vec3::new(0.5, 0.0, 0.5));
    z.on_ground = true;
    // The target was seen before the wall mattered.
    z.mob_mut().unwrap().x.target = Some(99);
    let mut fx = Vec::new();
    run(&mut z, &a, 600, &mut fx);
    // The game deals the swing with the held weapon.
    let hits = fx
        .iter()
        .filter(|f| {
            matches!(f, Effect::Game(crate::entity::GameOp::Melee { target: 99, damage, .. })
                if *damage > 0.0)
        })
        .count();
    assert!(hits > 0, "zombie at {:?} never attacked", z.pos);
    assert!(
        z.pos.x > 2.5,
        "zombie stayed behind the wall at {:?}",
        z.pos
    );
}

#[test]
fn zombie_ignores_creative_players() {
    let mut a = arena(false);
    a.player.attackable = false;
    let mut z = spawn("zombie", Vec3::new(0.5, 0.0, 0.5));
    z.on_ground = true;
    let mut fx = Vec::new();
    run(&mut z, &a, 200, &mut fx);
    assert!(!fx.iter().any(|f| matches!(
        f,
        Effect::Hurt { .. } | Effect::Game(crate::entity::GameOp::Melee { .. })
    )));
}

#[test]
fn creeper_swells_and_explodes_near_a_player() {
    let mut a = arena(false);
    a.player.pos = Vec3::new(2.5, 0.0, 0.5);
    let mut c = spawn("creeper", Vec3::new(0.5, 0.0, 0.5));
    c.on_ground = true;
    let mut fx = Vec::new();
    run(&mut c, &a, 300, &mut fx);
    let boom = fx.iter().find_map(|f| match f {
        Effect::Explode(e) => Some(*e),
        _ => None,
    });
    let boom = boom.expect("creeper exploded");
    assert_eq!(boom.power, 3.0);
    assert!(c.removed);
}

#[test]
fn skeleton_shoots_arrows_at_a_player() {
    let mut a = arena(false);
    a.player.pos = Vec3::new(8.5, 0.0, 0.5);
    let mut s = spawn("skeleton", Vec3::new(0.5, 0.0, 0.5));
    let bow = magnetite_data::registries::ITEM.id("bow").unwrap() as i32;
    s.set_equipment(
        super::equip::MAINHAND,
        magnetite_protocol::types::ItemStack::new(bow, 1),
    );
    s.on_ground = true;
    let mut fx = Vec::new();
    run(&mut s, &a, 200, &mut fx);
    let arrows = fx
        .iter()
        .filter(|f| matches!(f, Effect::Spawn(e) if e.thing().is_some()))
        .count();
    assert!(arrows >= 1, "no arrows from the skeleton");
}

#[test]
fn zombie_death_drops_loot_and_experience() {
    let a = arena(false);
    let mut z = spawn("zombie", Vec3::new(0.5, 0.0, 0.5));
    let mut fx = Vec::new();
    let src = DamageSource::player_attack(99, Vec3::new(3.5, 0.0, 0.5));
    z.hurt(&src, 100.0, 0, &mut fx);
    run(&mut z, &a, 3, &mut fx);
    // The orbs come from the death game event.
    let xp: i32 = fx
        .iter()
        .filter_map(|f| match f {
            Effect::GameEvent(e) if e.event == crate::gameevent::GameEvent::EntityDie => {
                e.source.map(|s| s.xp_drop)
            }
            _ => None,
        })
        .sum();
    assert!(xp >= 1, "a player kill drops experience");
}

#[test]
fn armor_reduces_damage_and_hard_zombies_spawn_geared() {
    let kind = magnetite_data::entities::by_name("zombie").unwrap();
    let mut geared = 0;
    for seed in 0..400 {
        let mut z: Entity<()> = spawned(new_mob(1, kind, Vec3::ZERO, Rng::new(seed)).unwrap());
        z.finalize_equipment(3, 1.0);
        if !z.equipment(equip::HEAD).is_empty() {
            geared += 1;
        }
    }
    assert!(geared > 10 && geared < 150, "{geared} geared zombies");
    let mut bare: Entity<()> = spawned(new_mob(1, kind, Vec3::ZERO, Rng::new(1)).unwrap());
    let mut worn: Entity<()> = spawned(new_mob(2, kind, Vec3::ZERO, Rng::new(1)).unwrap());
    let helmet = magnetite_data::registries::ITEM
        .id("iron_chestplate")
        .unwrap();
    worn.set_equipment(
        equip::CHEST,
        magnetite_protocol::types::ItemStack::new(helmet as i32, 1),
    );
    let mut fx = Vec::new();
    let src = DamageSource::mob_attack(9, Vec3::ZERO);
    bare.hurt(&src, 10.0, 0, &mut fx);
    worn.hurt(&src, 10.0, 0, &mut fx);
    assert!(worn.mob().unwrap().health > bare.mob().unwrap().health);
}
