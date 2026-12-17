// Unit tests of raiders in raids and on patrol.

use super::{InRaid, JOINS, RaiderGoal};
use crate::birth::SpawnReason;
use crate::entity::{
    Effect, Entity, GameOp, Level, NearEntity, NearPlayer, PoiHit, RaidFacts, RaiderFacts, spawned,
};
use crate::math::{Aabb, Rng, Vec3};
use crate::mob::equip::{HEAD, is_ominous_banner};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_data::blocks;
use magnetite_data::entity_data::raider::IS_CELEBRATING;
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;
use std::cell::Cell;

const ME: i32 = 7;
const FRIEND: i32 = 20;
const PLAYER: i32 = 30;

#[derive(Default)]
struct Place {
    blocks: TestWorld,
    now: Cell<u64>,
    // Raiders around with what they do.
    friends: Vec<(NearEntity, RaiderFacts)>,
    player: Option<Vec3>,
    beds: Vec<[i32; 3]>,
    village: bool,
    raided: bool,
}

impl BlockView for Place {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Place {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER)
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|_| id == PLAYER).map(|pos| NearPlayer {
            id,
            pos,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.player(id)
    }
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        let near = self.friends.iter().map(|f| f.0);
        out.extend(near.filter(|n| n.bbox().intersects(area)));
    }
    fn raider(&self, id: i32) -> Option<RaiderFacts> {
        self.friends.iter().find(|f| f.0.id == id).map(|f| f.1)
    }
    fn village_sections(&self, center: [i32; 3], _: i32, out: &mut Vec<[i32; 3]>) {
        if self.village {
            out.push(center);
        }
    }
    fn pois_near(&self, _: [i32; 3], _: i32, out: &mut Vec<PoiHit>) {
        let kind = magnetite_data::poi::by_name("minecraft:home").expect("beds");
        out.extend(self.beds.iter().map(|&pos| PoiHit { pos, kind, free: 0 }));
    }
    fn raid_at(&self, _: [i32; 3]) -> Option<RaidFacts> {
        self.raided.then_some(RaidFacts {
            active: true,
            started: true,
            ..Default::default()
        })
    }
}

fn friend(x: f64, facts: RaiderFacts) -> (NearEntity, RaiderFacts) {
    let kind = magnetite_data::entities::by_name("pillager")
        .expect("a type")
        .id;
    let near = NearEntity {
        id: FRIEND,
        kind,
        size: crate::Size::of_id(kind),
        pos: Vec3::new(x, 0.0, 0.5),
        alive: true,
        attackable: true,
        is_player: false,
        love: false,
        adult: true,
    };
    (near, facts)
}

fn raider(name: &str, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(ME, kind, at, Rng::new(seed)).expect("a mob"));
    e.on_ground = true;
    e
}

fn live(e: &mut Entity<()>, w: &Place, ticks: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, &mut fx);
    }
    fx
}

fn games(fx: &[Effect]) -> Vec<GameOp> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(op) => Some(*op),
            _ => None,
        })
        .collect()
}

fn fighting(center: [i32; 3]) -> Option<InRaid> {
    Some(InRaid {
        center,
        active: true,
        ..Default::default()
    })
}

fn celebrates(e: &Entity<()>) -> bool {
    e.meta.get(IS_CELEBRATING.index) == Some(&MetaValue::Boolean(true))
}

#[test]
fn a_pillager_on_patrol_holds_its_ground_until_a_player_comes_close() {
    let mut w = Place {
        player: Some(Vec3::new(14.5, 0.0, 0.5)),
        friends: vec![friend(4.5, RaiderFacts::default())],
        ..Default::default()
    };
    let mut e = raider("pillager", 3);
    e.set_patrolling(true);
    e.m().x.target = Some(PLAYER);
    let fx = live(&mut e, &w, 6);
    let calls = |fx: &[Effect], loud: bool| {
        games(fx)
            .iter()
            .filter(|op| {
                matches!(op, GameOp::Rally { mob: FRIEND, target: PLAYER, angry } if *angry == loud)
            })
            .count()
    };
    assert_eq!(
        calls(&fx, false),
        1,
        "the others hear about the player once"
    );
    assert_eq!(calls(&fx, true), 0);
    let held = e.pos;
    live(&mut e, &w, 100);
    assert!(e.pos.distance_sqr(held) < 1.0, "it stays at {:?}", e.pos);
    assert!(!e.m().x.aggressive);
    let turn = (e.head_yaw + 90.0).rem_euclid(360.0);
    assert!(!(10.0..=350.0).contains(&turn), "it looks at the player");
    w.player = Some(Vec3::new(9.5, 0.0, 0.5));
    let fx = live(&mut e, &w, 4);
    assert!(e.m().x.aggressive, "close enough to fight");
    assert_eq!(calls(&fx, true), 1, "now the others fight too");
    // A raider that a player hurt does not wait.
    let mut e = raider("pillager", 3);
    w.player = Some(Vec3::new(14.5, 0.0, 0.5));
    e.set_patrolling(true);
    e.m().x.target = Some(PLAYER);
    e.m().last_hurt_by = Some((PLAYER, 1));
    assert_eq!(calls(&live(&mut e, &w, 6), false), 0);
}

#[test]
fn a_raider_walks_to_the_village_and_calls_others() {
    let joins = RaiderFacts {
        in_raid: false,
        joins: true,
    };
    let w = Place {
        friends: vec![friend(4.5, joins)],
        ..Default::default()
    };
    let mut e = raider("vindicator", 5);
    e.m().x.raid = fighting([60, 0, 0]);
    let fx = live(&mut e, &w, 300);
    assert!(e.pos.x > 12.0, "it walked to {:?}", e.pos);
    let call = |op: &GameOp| {
        matches!(
            op,
            GameOp::JoinRaid {
                mob: FRIEND,
                leader: ME
            }
        )
    };
    assert!(games(&fx).iter().any(call));
    // Raiders of a raid are not called again.
    let w = Place {
        friends: vec![friend(
            4.5,
            RaiderFacts {
                in_raid: true,
                joins: true,
            },
        )],
        ..Default::default()
    };
    let mut e = raider("vindicator", 5);
    e.m().x.raid = fighting([60, 0, 0]);
    assert!(!games(&live(&mut e, &w, 60)).iter().any(call));
    // Without a raid nobody sets out.
    let mut goal = RaiderGoal::ToRaid { recruit_at: 0 };
    e.m().x.raid = None;
    assert!(!goal.can_use(&mut e, &w));
}

#[test]
fn a_raider_goes_from_bed_to_bed() {
    let w = Place {
        village: true,
        beds: vec![[8, 0, 0]],
        ..Default::default()
    };
    let mut e = raider("pillager", 4);
    e.m().x.raid = fighting([0, 0, 0]);
    let mut goal = RaiderGoal::ThroughVillage {
        bed: [0; 3],
        visited: Vec::new(),
        stuck: false,
    };
    let mut fx = Vec::new();
    assert!(goal.can_use(&mut e, &w));
    goal.start(&mut e, &w, &mut fx);
    assert!(!e.m().nav.is_done());
    assert!(goal.can_continue(&mut e, &w));
    e.pos = Vec3::new(8.0, 0.0, 0.5);
    assert!(!goal.can_continue(&mut e, &w), "it arrived");
    goal.stop(&mut e, &w, &mut fx);
    assert!(!goal.can_use(&mut e, &w), "it has seen the only bed");
    // The whole mob walks there too.
    let mut e = raider("pillager", 4);
    e.m().x.raid = fighting([0, 0, 0]);
    let mut nearest = f64::MAX;
    for _ in 0..300 {
        live(&mut e, &w, 1);
        nearest = nearest.min(e.pos.distance_sqr(Vec3::new(8.5, 0.0, 0.5)));
    }
    assert!(nearest < 4.0, "it came within {nearest}");
}

#[test]
fn raiders_cheer_once_the_village_lost() {
    let w = Place::default();
    let mut e = raider("pillager", 9);
    e.m().x.raid = Some(InRaid {
        active: true,
        over: true,
        lost: true,
        ..Default::default()
    });
    let fx = live(&mut e, &w, 4);
    assert!(celebrates(&e));
    let mut sounds = fx.len();
    let mut jumped = false;
    for _ in 0..600 {
        let fx = live(&mut e, &w, 1);
        sounds += fx
            .iter()
            .filter(|f| matches!(f, Effect::Sound { .. }))
            .count();
        jumped |= e.vel.y > 0.1;
    }
    assert!(jumped, "it jumps for joy");
    assert!(sounds > 0);
    e.m().x.raid = Some(InRaid::default());
    live(&mut e, &w, 4);
    assert!(!celebrates(&e), "the party ended");
}

#[test]
fn a_captain_leads_its_patrol_and_a_lonely_one_gives_up() {
    let w = Place {
        friends: vec![friend(3.5, RaiderFacts::default())],
        ..Default::default()
    };
    let mut e = raider("pillager", 12);
    e.set_patrol_leader();
    e.set_patrol_target([300, 0, 0]);
    let fx = live(&mut e, &w, 200);
    assert!(e.pos.distance_sqr(Vec3::new(0.5, 0.0, 0.5)) > 9.0);
    let follow = |op: &GameOp| matches!(op, GameOp::FollowPatrol { mob: FRIEND, .. });
    assert!(games(&fx).iter().any(follow));
    // Close to its target it picks a new one.
    e.set_patrol_target([e.pos.x as i32, 0, e.pos.z as i32]);
    let old = e.patrol_target();
    e.m().nav.stop();
    live(&mut e, &w, 2);
    assert_ne!(e.patrol_target(), old);
    // A raider in the same place that only follows tells nobody.
    let mut e = raider("pillager", 12);
    e.set_patrol_target([300, 0, 0]);
    assert!(!games(&live(&mut e, &w, 60)).iter().any(follow));
    // Alone it stops patrolling.
    let mut e = raider("pillager", 12);
    e.set_patrol_leader();
    e.set_patrol_target([300, 0, 0]);
    live(&mut e, &Place::default(), 4);
    assert!(!e.patrolling());
}

// A stone hut around the raider with a closed door two blocks east of it.
fn hut() -> Place {
    let mut w = Place {
        raided: true,
        village: true,
        ..Default::default()
    };
    let stone = blocks::default_state("stone").expect("stone");
    for x in -4..=2 {
        for z in -4..=4 {
            if x == -4 || x == 2 || z == -4 || z == 4 {
                for y in 0..4 {
                    w.blocks.blocks.insert([x, y, z], stone);
                }
            }
        }
    }
    let door = blocks::by_name("oak_door").expect("a door");
    for (y, half) in [(0, "lower"), (1, "upper")] {
        let props = [("facing", "east"), ("half", half), ("open", "false")];
        let state = door.state_with(&props).expect("a state");
        w.blocks.blocks.insert([2, y, 0], state);
    }
    w
}

fn push_out(w: &Place, e: &mut Entity<()>, ticks: u64) -> Vec<GameOp> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        super::nav::keep_moving_to(e, w, Vec3::new(6.5, 0.0, 0.5), 1.0);
        fx.extend(live(e, w, 1));
    }
    games(&fx)
}

#[test]
fn a_vindicator_opens_and_breaks_doors_only_in_a_raid() {
    let mut w = hut();
    let mut e = raider("vindicator", 6);
    e.m().x.raid = fighting([30, 0, 0]);
    let ops = push_out(&w, &mut e, 400);
    let opens = |op: &GameOp| matches!(op, GameOp::DoorOpen { open: true, .. });
    let breaks = |op: &GameOp| matches!(op, GameOp::LevelEvent { event: 1019, .. });
    assert!(ops.iter().any(opens), "it opens the door");
    assert!(ops.iter().any(breaks), "it bangs on the door");
    w.raided = false;
    let mut e = raider("vindicator", 6);
    let ops = push_out(&w, &mut e, 400);
    assert!(!ops.iter().any(opens) && !ops.iter().any(breaks));
}

#[test]
fn new_raiders_are_rolled() {
    let mut captains = 0;
    for seed in 0..1000 {
        let mut e = raider("pillager", seed);
        e.finalize_equipment(2, 0.0);
        if e.leads_patrol() {
            captains += 1;
            assert!(is_ominous_banner(&e.equipment(HEAD)));
            assert_eq!(e.m().x.equip.drop[HEAD], 2.0, "the banner always drops");
        }
        assert!(!e.patrolling());
    }
    assert!((35..90).contains(&captains), "{captains} captains");
    let mut e = raider("pillager", 1);
    e.birth.reason = SpawnReason::Patrol;
    e.finalize_equipment(2, 0.0);
    assert!(e.patrolling());
    let joins = |name: &str, reason: SpawnReason| {
        let mut e = raider(name, 1);
        e.birth.reason = reason;
        e.finalize_equipment(2, 0.0);
        e.kept(JOINS) == Some(&Tag::from(true))
    };
    assert!(joins("pillager", SpawnReason::Natural));
    assert!(!joins("witch", SpawnReason::Natural), "swamp witches stay");
    assert!(joins("witch", SpawnReason::Raid));
    let ravager = |seed| {
        let mut e = raider("ravager", seed);
        e.finalize_equipment(2, 0.0);
        e.leads_patrol()
    };
    assert!(!(0..300).any(ravager));
}
