// The flight and the damage and the death of the dragon.

use super::super::dragon_phases::Phase;
use super::*;
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;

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
