// Unit tests of what mobs pick up and wear.

use super::*;
use crate::entity::{NearPlayer, SeenItem};
use crate::math::{Aabb, Rng};
use crate::mob::equip::ominous_banner;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use uuid::Uuid;

pub(in crate::mob) const PLAYER: i32 = 9;
pub(in crate::mob) const PLAYER_UUID: Uuid = Uuid::from_u128(9);

/// A flat world with items on the floor and maybe a player.
pub(in crate::mob) struct Floor {
    blocks: TestWorld,
    pub(in crate::mob) now: Cell<u64>,
    pub(in crate::mob) items: RefCell<Vec<(i32, SeenItem)>>,
    pub(in crate::mob) player: Cell<Option<Vec3>>,
}

impl Floor {
    pub(in crate::mob) fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(1),
            items: RefCell::default(),
            player: Cell::new(None),
        }
    }

    pub(in crate::mob) fn lay(&self, id: i32, stack: ItemStack, pos: Vec3) {
        let item = SeenItem {
            pos,
            stack,
            waits: false,
            in_water: false,
            thrower: None,
        };
        self.items.borrow_mut().push((id, item));
    }
}

impl BlockView for Floor {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Floor {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER)
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        let pos = self.player.get().filter(|_| id == PLAYER)?;
        Some(NearPlayer {
            id,
            pos,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn items_near(&self, area: &Aabb, out: &mut Vec<(i32, Vec3, i32)>) {
        for (id, i) in self.items.borrow().iter() {
            let spot = Aabb::new(i.pos, i.pos).inflate(0.125, 0.125, 0.125);
            if area.intersects(&spot) {
                out.push((*id, i.pos, i.stack.item));
            }
        }
    }
    fn uuid_of(&self, id: i32) -> Option<Uuid> {
        self.player(id).map(|_| PLAYER_UUID)
    }
    fn find_uuid(&self, _: Vec3, uuid: Uuid) -> Option<i32> {
        self.uuid_of(PLAYER).filter(|u| *u == uuid).map(|_| PLAYER)
    }
    fn item_stack(&self, id: i32) -> Option<ItemStack> {
        self.seen_item(id).map(|i| i.stack)
    }
    fn seen_item(&self, id: i32) -> Option<SeenItem> {
        let items = self.items.borrow();
        items.iter().find(|(i, _)| *i == id).map(|(_, i)| i.clone())
    }
    fn claim_item(&self, id: i32) -> bool {
        let mut items = self.items.borrow_mut();
        let before = items.len();
        items.retain(|(i, _)| *i != id);
        items.len() < before
    }
}

pub(in crate::mob) fn mob(name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(&format!("minecraft:{name}")).expect("type");
    let mut e = new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).expect("mob");
    e.on_ground = true;
    e.m().x.equip.pickup = true;
    e
}

pub(in crate::mob) fn item(name: &str) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).expect("item");
    ItemStack::new(id as i32, 1)
}

#[test]
fn a_saved_banner_is_still_the_captain_banner() {
    let tag = crate::item_nbt::item_to_nbt(&ominous_banner());
    let back = crate::item_nbt::item_from_nbt(&tag).expect("item");
    assert!(is_ominous_banner(&back));
    assert!(!is_ominous_banner(&item("white_banner")));
}
