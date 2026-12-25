// Unit tests of the lasting anger of neutral mobs.

use super::*;
use crate::entity::NearEntity;
use crate::math::Rng;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use std::cell::Cell;
use std::convert::Infallible;

const PLAYER: i32 = 9;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    player: Option<NearPlayer>,
    kin: Vec<i32>,
    universal: bool,
    difficulty: u8,
}

impl World {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(100),
            player: Some(near_player(true)),
            kin: Vec::new(),
            universal: false,
            difficulty: 2,
        }
    }
}

fn near_player(attackable: bool) -> NearPlayer {
    NearPlayer {
        id: PLAYER,
        pos: Vec3::new(5.0, 0.0, 0.0),
        eye_height: 1.62,
        attackable,
    }
}

fn player_uuid() -> Uuid {
    Uuid::from_u128(9)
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
        self.player
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn nearest_attackable(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.nearest_player(pos, range).filter(|p| p.attackable)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|p| p.id == id)
    }
    fn uuid_of(&self, id: i32) -> Option<Uuid> {
        (id == PLAYER).then(player_uuid)
    }
    fn find_uuid(&self, _: Vec3, uuid: Uuid) -> Option<i32> {
        (uuid == player_uuid()).then_some(PLAYER)
    }
    fn difficulty(&self) -> u8 {
        self.difficulty
    }
    fn universal_anger(&self) -> bool {
        self.universal
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        let kind = magnetite_data::entities::by_name("zombified_piglin").unwrap();
        out.extend(self.kin.iter().map(|&id| NearEntity {
            id,
            kind: kind.id,
            size: crate::Size::of_id(kind.id),
            pos: Vec3::new(2.0, 0.0, 2.0),
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        }));
    }
}

fn mob(name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = new_mob(1, kind, Vec3::ZERO, Rng::new(7)).unwrap();
    e.m().x.age = 0;
    e
}

// One anger tick at the next game tick.
fn tick(e: &mut Entity<Infallible>, w: &World) -> Vec<Effect> {
    let mut fx = Vec::new();
    w.now.set(w.now.get() + 1);
    e.anger_tick(w, &mut fx);
    fx
}

#[test]
fn anger_is_saved_and_a_wolf_shows_it() {
    let w = World::new();
    let mut e = mob("wolf");
    e.m().x.target = Some(PLAYER);
    tick(&mut e, &w);
    let end = e.anger().unwrap().end;
    assert_eq!(
        e.meta.get(wolf::DATA_ANGER_END_TIME.index),
        Some(&MetaValue::Long(end))
    );
    let tag = crate::nbt::entity_to_nbt(&e).unwrap();
    assert_eq!(tag.get("anger_end_time"), Some(&Tag::Long(end)));
    let mut back = mob("wolf");
    back.load_anger(&tag);
    assert_eq!(back.anger().unwrap().end, end);
    assert_eq!(back.anger_prey(&w), Some(PLAYER));
}
