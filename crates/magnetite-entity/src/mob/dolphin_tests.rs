// Dolphins that breathe, leap and follow players.

use super::*;
use crate::entity::{NearEntity, Pilot};
use crate::math::{Aabb, Rng};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;

const PLAYER: i32 = 50;
const BOAT: i32 = 60;

#[derive(Default)]
struct Sea {
    blocks: TestWorld,
    surface: i32,
    player: Option<Vec3>,
    swims: bool,
    boat: bool,
}

impl BlockView for Sea {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        match self.blocks.block(x, y, z) {
            0 if y < self.surface => blocks::default_state("water").unwrap(),
            s => s,
        }
    }
}

impl Level for Sea {
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER)
            .filter(|p| p.pos.distance_sqr(pos) < range * range)
    }
    fn nearest_player_where(
        &self,
        pos: Vec3,
        range: f64,
        test: &dyn Fn(&NearPlayer) -> bool,
    ) -> Option<NearPlayer> {
        self.nearest_player(pos, range).filter(|p| test(p))
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        let pos = self.player.filter(|_| id == PLAYER)?;
        Some(NearPlayer {
            id,
            pos,
            eye_height: 0.4,
            attackable: true,
        })
    }
    fn swimming(&self, id: i32) -> bool {
        id == PLAYER && self.swims
    }
    fn driver(&self, vehicle: i32) -> Option<i32> {
        (self.boat && vehicle == BOAT).then_some(PLAYER)
    }
    fn pilot(&self, _: i32) -> Option<Pilot> {
        self.player.filter(|_| self.boat).map(|pos| Pilot {
            pos,
            yaw: 0.0,
            moving: true,
        })
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        let kind = magnetite_data::entities::by_name("oak_boat").unwrap().id;
        out.extend(self.player.filter(|_| self.boat).map(|pos| NearEntity {
            id: BOAT,
            kind,
            size: crate::Size::of_id(kind),
            pos,
            alive: true,
            attackable: false,
            is_player: false,
            love: false,
            adult: true,
        }));
    }
}

type Mob = Entity<std::convert::Infallible>;

fn dolphin(y: f64) -> Mob {
    let kind = magnetite_data::entities::by_name("dolphin").unwrap();
    new_mob(7, kind, Vec3::new(0.5, y, 0.5), Rng::new(5)).unwrap()
}

fn deep() -> Sea {
    Sea {
        surface: 20,
        ..Default::default()
    }
}

fn run(e: &mut Mob, sea: &Sea, ticks: usize) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        e.tick_mob(sea, &mut fx);
    }
    fx
}

fn graced(fx: &[Effect]) -> usize {
    fx.iter()
        .filter(|f| matches!(f, Effect::MobEffect(a) if a.target == PLAYER && a.cause == cause::DOLPHIN))
        .count()
}

#[test]
fn a_swimming_player_gets_grace_and_company() {
    let mut sea = deep();
    sea.player = Some(Vec3::new(7.0, 10.0, 0.5));
    let mut e = dolphin(10.0);
    assert_eq!(graced(&run(&mut e, &sea, 10)), 0);
    sea.swims = true;
    let fx = run(&mut e, &sea, 60);
    assert!(graced(&fx) > 1);
    let far = e.pos.distance_sqr(sea.player.unwrap()).sqrt();
    assert!(far < 4.0, "stays {far} away");
}

#[test]
fn a_dolphin_without_air_comes_up() {
    let sea = deep();
    let mut e = dolphin(6.0);
    let full = e.air_supply();
    run(&mut e, &sea, 10);
    assert!(e.air_supply() < full);
    let air = magnetite_data::entity_data::entity::DATA_AIR_SUPPLY_ID.index;
    e.meta.set(air, MetaValue::Int(60));
    run(&mut e, &sea, 200);
    assert!(e.air_supply() > 4000, "has {}", e.air_supply());
}

#[test]
fn a_dolphin_on_land_flops_and_dries() {
    let sea = Sea::default();
    let mut e = dolphin(0.0);
    let fx = run(&mut e, &sea, 40);
    assert!(!fx.is_empty());
    let left = |e: &Mob| match e.meta.get(MOISTNESS_LEVEL.index) {
        Some(MetaValue::Int(v)) => *v,
        _ => WET,
    };
    assert!(left(&e) < WET - 30);
    e.meta.set(MOISTNESS_LEVEL.index, MetaValue::Int(1));
    let before = e.mob().unwrap().health;
    run(&mut e, &sea, 3);
    assert!(e.mob().unwrap().health < before);
    let mut e = dolphin(5.0);
    run(&mut e, &deep(), 3);
    assert_eq!(left(&e), WET);
}

#[test]
fn a_dolphin_with_a_fish_leads_to_treasure() {
    let sea = deep();
    let mut e = dolphin(10.0);
    e.set_got_fish(true);
    let fx = run(&mut e, &sea, 4);
    let asked = |f: &Effect| matches!(f, Effect::Game(GameOp::FindTreasure(7)));
    assert_eq!(fx.iter().filter(|f| asked(f)).count(), 1);
    e.treasure_found(Some([40, 0, 0]), &mut Vec::new());
    for _ in 0..1200 {
        run(&mut e, &sea, 1);
        if !e.got_fish() {
            break;
        }
    }
    assert!(!e.got_fish());
    assert!((e.pos.x - 40.0).abs() < 5.0, "ends at {:?}", e.pos);
    let mut e = dolphin(10.0);
    e.set_got_fish(true);
    run(&mut e, &sea, 4);
    e.treasure_found(None, &mut Vec::new());
    run(&mut e, &sea, 4);
    assert!(!e.got_fish(), "no treasure close by");
}

#[test]
fn a_dolphin_leaps_where_the_surface_is_free() {
    let mut sea = deep();
    let mut e = dolphin(19.2);
    e.in_water = true;
    let mut g = DolphinGoal::Leap { breached: false };
    assert!((0..200).any(|_| g.can_use(&mut e, &sea)));
    let mut fx = Vec::new();
    g.start(&mut e, &sea, &mut fx);
    let (mut top, mut ticks) = (e.pos.y, 0);
    while g.can_continue(&mut e, &sea) {
        g.tick(&mut e, &sea, &mut fx);
        e.in_water = e.pos.y < 20.0;
        if !e.propel(&sea, Vec3::ZERO, ticks, &mut fx) {
            e.travel(&sea, Vec3::ZERO, ticks, &mut fx);
        }
        top = top.max(e.pos.y);
        ticks += 1;
        assert!(ticks < 100, "comes down again");
    }
    assert!(top > 21.5, "reached {top}");
    assert!(fx.iter().any(|f| matches!(f, Effect::Sound { .. })));
    g.stop(&mut e);
    assert_eq!(e.pitch, 0.0);
    sea.blocks
        .blocks
        .insert([0, 20, 4], blocks::default_state("lily_pad").unwrap());
    e.pos = Vec3::new(0.5, 19.2, 0.5);
    e.yaw = 0.0;
    assert!(!(0..200).any(|_| g.can_use(&mut e, &sea)));
}

#[test]
fn a_dolphin_follows_a_boat() {
    let mut sea = deep();
    sea.boat = true;
    sea.player = Some(Vec3::new(4.5, 12.0, 0.5));
    let mut e = dolphin(11.0);
    let mut g = DolphinGoal::follow(false);
    assert!(g.can_use(&mut e, &sea));
    assert!(!DolphinGoal::follow(true).can_use(&mut e, &sea));
    g.start(&mut e, &sea, &mut Vec::new());
    g.tick(&mut e, &sea, &mut Vec::new());
    assert_eq!(e.mob().unwrap().nav.wanted(), Some([4, 11, -1]));
    assert!(g.can_continue(&mut e, &sea));
    sea.boat = false;
    assert!(!g.can_continue(&mut e, &sea));
}

#[test]
fn a_beached_dolphin_heads_for_water() {
    let mut land = Sea::default();
    land.blocks
        .blocks
        .insert([2, -1, 0], blocks::default_state("water").unwrap());
    let mut e = dolphin(0.0);
    e.on_ground = true;
    let mut g = DolphinGoal::FindWater;
    assert!(g.can_use(&mut e, &land));
    g.start(&mut e, &land, &mut Vec::new());
    let wanted = e.mob().unwrap().move_ctl.wanted;
    assert_eq!(containing(wanted.to_array()), [2, -1, 0]);
    e.pos = Vec3::new(2.5, -0.5, 0.5);
    assert!(!g.can_use(&mut e, &land), "it is back in water");
}
