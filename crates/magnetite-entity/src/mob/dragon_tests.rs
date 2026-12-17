// The flight and the damage and the death of the dragon.

use super::super::dragon_phases::{Phase, find_route, nearest_node};
use super::*;
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};

type Mob = Entity<std::convert::Infallible>;

const DRAGON: i32 = 4;

fn dragon(at: Vec3, phase: Phase) -> Mob {
    let kind = magnetite_data::entities::by_name("ender_dragon").unwrap();
    let mut e = new_mob(DRAGON, kind, at, Rng::new(11)).unwrap();
    e.yaw = 0.0;
    e.set_phase(phase);
    e
}

fn phase(e: &Mob) -> Phase {
    e.dragon().unwrap().phase()
}

fn player(id: i32, pos: Vec3) -> Prey {
    Prey {
        id,
        pos,
        size: Size {
            width: 0.6,
            height: 1.8,
            eye: 1.62,
            shell: None,
        },
        enemy: true,
        visible: 1.0,
    }
}

// An end island that is flat up to its floor.
struct Island {
    world: TestWorld,
    players: Vec<Prey>,
    crystals: Vec<(i32, Vec3, Aabb)>,
    fight: Option<FightFacts>,
}

impl Island {
    fn new() -> Self {
        Self {
            world: TestWorld {
                floor: 60,
                ..Default::default()
            },
            players: Vec::new(),
            crystals: Vec::new(),
            fight: Some(FightFacts {
                crystals: 0,
                first: true,
            }),
        }
    }

    fn step(&self, e: &mut Mob, fx: &mut Vec<Effect>) -> Option<DragonTouch> {
        e.age += 1;
        let height = |_: i32, _: i32, _: bool| 60;
        let crystals = |area: &Aabb| {
            let near = self.crystals.iter().filter(|c| c.2.intersects(area));
            near.map(|c| (c.0, c.1)).collect()
        };
        e.dragon_step(
            &DragonView {
                blocks: &self.world,
                players: &self.players,
                crystals: &crystals,
                crystal_there: !self.crystals.is_empty(),
                fight: self.fight,
                height: &height,
            },
            fx,
        )
    }
}

fn by_player(part: usize) -> DamageSource {
    let mut src = DamageSource::player_attack(9, Vec3::new(0.0, 60.0, 0.0));
    src.note.part = Some(part as u8);
    src
}

#[test]
fn the_dragon_circles_the_island_and_comes_down_to_the_podium() {
    let island = Island::new();
    let mut e = dragon(Vec3::new(0.0, 128.0, 0.0), Phase::Hold);
    let (mut fx, mut seen, mut widest) = (Vec::new(), Vec::new(), 0.0f64);
    for _ in 0..40_000 {
        island.step(&mut e, &mut fx);
        widest = widest.max(e.pos.horizontal_distance_sqr().sqrt());
        if seen.last() != Some(&phase(&e)) {
            seen.push(phase(&e));
        }
        assert!(e.pos.y > 40.0 && e.pos.y < 250.0, "{:?}", e.pos);
    }
    assert!((30.0..150.0).contains(&widest), "{widest}");
    let found = seen.windows(4).any(|w| {
        w == [
            Phase::Hold,
            Phase::LandingApproach,
            Phase::Landing,
            Phase::Scanning,
        ]
    });
    assert!(found, "{seen:?}");
    // Nobody is there so it leaves again.
    assert!(
        seen.windows(3)
            .any(|w| w == [Phase::Scanning, Phase::Takeoff, Phase::Hold]),
        "{seen:?}"
    );
}

#[test]
fn a_sitting_dragon_roars_and_breathes_at_a_player_in_front_of_it() {
    let mut island = Island::new();
    let mut e = dragon(Vec3::new(0.5, 60.0, 0.5), Phase::Scanning);
    island.players = vec![player(9, Vec3::new(0.5, 60.0, -9.0))];
    let mut fx = Vec::new();
    for _ in 0..26 {
        island.step(&mut e, &mut fx);
    }
    assert_eq!(phase(&e), Phase::Attacking);
    for _ in 0..40 {
        island.step(&mut e, &mut fx);
    }
    assert_eq!(phase(&e), Phase::Flaming);
    fx.clear();
    for _ in 0..10 {
        island.step(&mut e, &mut fx);
    }
    let cloud = fx.iter().find_map(|f| match f {
        Effect::Spawn(e) if e.kind.name == "minecraft:area_effect_cloud" => Some(e),
        _ => None,
    });
    let cloud = cloud.expect("it breathes");
    assert_eq!(cloud.pos.y, 60.0);
    assert!(cloud.pos.z < -5.0, "{:?}", cloud.pos);
    let uuid = cloud.uuid;
    assert!(e.dragon_mut().unwrap().take_snuffed().is_empty());
    for _ in 0..200 {
        island.step(&mut e, &mut fx);
    }
    assert_eq!(phase(&e), Phase::Scanning);
    assert_eq!(e.dragon_mut().unwrap().take_snuffed(), vec![uuid]);
    // The fourth flame is the last one.
    for _ in 0..3000 {
        island.step(&mut e, &mut fx);
        if phase(&e) == Phase::Takeoff {
            break;
        }
    }
    let clouds = fx.iter().filter(|f| matches!(f, Effect::Spawn(_)));
    assert_eq!(clouds.count(), 4);
    assert_eq!(phase(&e), Phase::Takeoff);
}

#[test]
fn a_player_far_away_is_charged_from_the_podium() {
    let mut island = Island::new();
    let mut e = dragon(Vec3::new(0.5, 60.0, 0.5), Phase::Scanning);
    let at = Vec3::new(60.5, 62.0, 0.5);
    island.players = vec![player(9, at)];
    let mut fx = Vec::new();
    for _ in 0..100 {
        island.step(&mut e, &mut fx);
    }
    assert_eq!(phase(&e), Phase::Charging);
    let mut near = f64::MAX;
    for _ in 0..400 {
        island.step(&mut e, &mut fx);
        near = near.min(e.pos.distance_sqr(at));
    }
    assert!(near < 100.0, "{near}");
    assert_ne!(phase(&e), Phase::Charging);
}

#[test]
fn the_dragon_spits_a_fireball_at_the_player_it_strafes() {
    let mut island = Island::new();
    let p = player(9, Vec3::new(40.5, 60.0, 0.5));
    island.players = vec![p];
    let mut hits = 0;
    for seed in 0..8 {
        let mut e = dragon(Vec3::new(0.5, 90.0, f64::from(seed) * 4.0), Phase::Hold);
        let mut fx = Vec::new();
        island.step(&mut e, &mut fx);
        let height = |_: i32, _: i32, _: bool| 60;
        let view = DragonView {
            blocks: &island.world,
            players: &island.players,
            crystals: &|_| Vec::new(),
            crystal_there: false,
            fight: island.fight,
            height: &height,
        };
        e.crystal_broke(&view, Some(&p));
        assert_eq!(phase(&e), Phase::Strafe);
        for _ in 0..2000 {
            island.step(&mut e, &mut fx);
            if phase(&e) != Phase::Strafe {
                break;
            }
        }
        let ball = fx
            .iter()
            .any(|f| matches!(f, Effect::Spawn(e) if e.kind.name == "minecraft:dragon_fireball"));
        hits += usize::from(ball);
        assert_eq!(ball, phase(&e) == Phase::Hold);
    }
    assert!(hits > 3, "{hits}");
}

#[test]
fn the_head_takes_more_than_the_body_and_others_do_no_harm() {
    let mut e = dragon(Vec3::new(0.0, 80.0, 0.0), Phase::Hold);
    let mut fx = Vec::new();
    let hit = |e: &mut Mob, src: &DamageSource, amount: f32, fx: &mut Vec<Effect>| {
        e.mob_mut().unwrap().damage_cooldown = 0;
        let before = e.mob().unwrap().health;
        let hurt = e.hurt(src, amount, 1, fx);
        (hurt, before - e.mob().unwrap().health)
    };
    assert_eq!(hit(&mut e, &by_player(HEAD), 12.0, &mut fx), (true, 12.0));
    assert_eq!(hit(&mut e, &by_player(NECK), 12.0, &mut fx), (true, 12.0));
    assert_eq!(hit(&mut e, &by_player(BODY), 12.0, &mut fx), (true, 4.0));
    assert_eq!(hit(&mut e, &by_player(TAIL), 0.5, &mut fx), (true, 0.625));
    let golem = DamageSource::mob_attack(7, Vec3::ZERO);
    assert_eq!(hit(&mut e, &golem, 12.0, &mut fx), (true, 0.0));
    let blast = DamageSource::named("explosion");
    assert_eq!(hit(&mut e, &blast, 12.0, &mut fx), (true, 4.0));
    assert!(!hit(&mut e, &by_player(HEAD), 0.0, &mut fx).0);
}

#[test]
fn arrows_burn_on_a_sitting_dragon_and_much_damage_drives_it_off() {
    let mut e = dragon(Vec3::new(0.0, 60.0, 0.0), Phase::Scanning);
    let mut fx = Vec::new();
    let mut arrow = DamageSource::projectile("minecraft:arrow", Some(9), true, Vec3::ZERO);
    arrow = arrow.dealt_by(33);
    arrow.note.part = Some(HEAD as u8);
    assert!(!e.hurt(&arrow, 10.0, 1, &mut fx));
    let singed = |f: &Effect| matches!(f, Effect::Game(GameOp::Singe { id: 33 }));
    assert!(fx.iter().any(singed));
    for i in 0..5 {
        assert_eq!(phase(&e), Phase::Scanning, "{i}");
        e.mob_mut().unwrap().damage_cooldown = 0;
        assert!(e.hurt(&by_player(HEAD), 10.5, 1, &mut fx));
    }
    assert_eq!(phase(&e), Phase::Takeoff);
    assert!(e.hurt(&arrow, 10.0, 1, &mut fx), "in the air arrows work");
}

#[test]
fn a_killed_dragon_flies_home_and_gives_its_experience_there() {
    let island = Island::new();
    let mut e = dragon(Vec3::new(60.0, 90.0, 0.0), Phase::Hold);
    let mut fx = Vec::new();
    island.step(&mut e, &mut fx);
    assert!(e.hurt(&by_player(HEAD), 500.0, 1, &mut fx));
    assert_eq!(phase(&e), Phase::Dying);
    assert!(e.is_alive());
    assert!(!e.hurt(&by_player(HEAD), 500.0, 1, &mut fx));
    let mut steps = 0;
    while e.is_alive() {
        island.step(&mut e, &mut fx);
        steps += 1;
        assert!(steps < 2000);
    }
    assert!(e.pos.distance_sqr(Vec3::new(0.5, 60.0, 0.5)) < 100.0);
    assert!(island.step(&mut e, &mut fx).is_none());
    let y = e.pos.y;
    fx.clear();
    for tick in 1..=DEATH_TICKS {
        assert!(!e.removed, "{tick}");
        e.dragon_death_tick(&mut fx);
    }
    assert!(e.removed);
    assert!((e.pos.y - y - 20.0).abs() < 1.0e-4);
    let xp: i32 = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Award(a)) => Some(a.amount),
            _ => None,
        })
        .sum();
    assert_eq!(xp, FIRST_WORTH * 10 / 100 * 10);
    let told = |f: &Effect| matches!(f, Effect::Game(GameOp::DragonKilled(_)));
    assert_eq!(fx.iter().filter(|f| told(f)).count(), 1);
    let loud = |f: &Effect| matches!(f, Effect::Game(GameOp::GlobalEvent { event: 1028, .. }));
    assert_eq!(fx.iter().filter(|f| loud(f)).count(), 1);
}

#[test]
fn a_crystal_heals_the_dragon_until_it_is_gone() {
    let mut island = Island::new();
    let mut e = dragon(Vec3::new(0.0, 80.0, 0.0), Phase::Hover);
    e.set_health(100.0);
    let at = Vec3::new(10.0, 80.0, 0.0);
    island.crystals = vec![(21, at, Aabb::of_entity(at, 2.0, 2.0))];
    let mut fx = Vec::new();
    fake::listen();
    for _ in 0..400 {
        island.step(&mut e, &mut fx);
    }
    assert_eq!(e.dragon().unwrap().crystal(), Some(21));
    let health = e.mob().unwrap().health;
    assert!((130.0..=140.0).contains(&health), "{health}");
    let heals = fake::fired();
    let heals = heals.iter().filter(|(id, _)| *id == ids::REGAIN_HEALTH);
    assert_eq!(heals.count(), (health - 100.0) as usize);
    island.crystals.clear();
    for _ in 0..400 {
        island.step(&mut e, &mut fx);
    }
    assert_eq!(e.dragon().unwrap().crystal(), None);
    assert_eq!(e.mob().unwrap().health, health);
    assert_eq!(e.pos, Vec3::new(0.0, 80.0, 0.0), "it hovers in place");
    fake::clear_answers();
}

#[test]
fn the_parts_stand_around_the_dragon() {
    let island = Island::new();
    let mut e = dragon(Vec3::new(0.0, 80.0, 0.0), Phase::Hover);
    assert!(e.dragon().unwrap().boxes().is_none());
    let touch = island.step(&mut e, &mut Vec::new()).unwrap();
    let parts = *e.dragon().unwrap().parts().unwrap();
    let near = |a: Vec3, b: Vec3| assert!(a.distance_sqr(b) < 0.01, "{a:?} {b:?}");
    let pos = e.pos;
    near(parts[HEAD], pos + Vec3::new(0.0, -1.0, -6.5));
    near(parts[NECK], pos + Vec3::new(0.0, -1.0, -5.5));
    near(parts[BODY], pos + Vec3::new(0.0, 0.0, -0.5));
    near(parts[TAIL], pos + Vec3::new(0.0, 1.5, 3.5));
    near(parts[TAIL + 2], pos + Vec3::new(0.0, 1.5, 7.5));
    near(parts[WINGS], pos + Vec3::new(4.5, 2.0, 0.0));
    near(parts[WINGS + 1], pos + Vec3::new(-4.5, 2.0, 0.0));
    near(touch.center, parts[BODY]);
    assert!(!touch.hurt);
}

#[test]
fn a_saved_dragon_goes_on_where_it_was() {
    let mut e = dragon(Vec3::new(0.0, 80.0, 0.0), Phase::Scanning);
    let mut fx = Vec::new();
    e.hurt(&by_player(HEAD), 20.0, 1, &mut fx);
    let mut tag = magnetite_nbt::Compound::new();
    e.save_mob(&mut tag);
    let mut back = dragon(Vec3::new(0.0, 80.0, 0.0), Phase::Hold);
    back.load_mob(&tag);
    assert_eq!(phase(&back), Phase::Scanning);
    assert_eq!(back.d().sitting_damage, 20.0);
    assert_eq!(back.mob().unwrap().health, 180.0);
    tag.insert("DragonPhase".into(), magnetite_nbt::Tag::Int(44));
    back.load_mob(&tag);
    assert_eq!(phase(&back), Phase::Hold);
}

#[test]
fn ways_stay_on_the_inner_rings_without_crystals() {
    let nodes = std::array::from_fn(|i| [i as i32 * 3, 80, 0]);
    assert_eq!(nearest_node(&nodes, 0, Vec3::new(6.0, 80.0, 0.0)), 2);
    assert_eq!(nearest_node(&nodes, 12, Vec3::new(6.0, 80.0, 0.0)), 12);
    let whole = find_route(&nodes, 0, (0, 1), Some([7, 7, 7])).unwrap();
    assert!(format!("{whole:?}").contains("[[0, 80, 0], [3, 80, 0], [7, 7, 7]]"));
    assert_eq!(find_route(&nodes, 12, (12, 12), None).map(|_| ()), Some(()));
    // A node of the outer ring is only approached.
    let way = format!("{:?}", find_route(&nodes, 12, (20, 3), None).unwrap());
    assert!(!way.contains("[9, 80, 0]"), "{way}");
}
