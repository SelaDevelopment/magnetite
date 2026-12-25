// Unit tests of what mobs pick up and wear.

use super::*;
use crate::entity::{DamageSource, NearPlayer, SeenItem};
use crate::math::{Aabb, Rng};
use crate::mob::equip::{CHEST, ominous_banner};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::types::{ComponentValue, TypedComponent};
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

/// Items that fell into the world.
pub(in crate::mob) fn dropped(fx: &[Effect]) -> Vec<&'static str> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Spawn(e) => e.item().map(|d| item_name(d.stack.item)),
            _ => None,
        })
        .collect()
}

fn damaged(name: &str, damage: i32) -> ItemStack {
    let mut s = item(name);
    let kind = magnetite_data::registries::DATA_COMPONENT_TYPE.id("damage");
    s.components.added.push(TypedComponent {
        kind: kind.expect("component") as i32,
        value: ComponentValue::VarInt(damage),
    });
    s
}

// Offers an item.
fn offer(e: &mut Entity<Infallible>, s: &ItemStack, fx: &mut Vec<Effect>) -> i32 {
    let Some(plan) = e.plan_pickup(s) else {
        return 0;
    };
    e.take_pickup(&plan, s, &Floor::new(), fx);
    plan.taken
}

fn held(e: &Entity<Infallible>, slot: usize) -> &'static str {
    let s = e.equipment(slot);
    if s.is_empty() { "" } else { item_name(s.item) }
}

#[test]
fn zombies_trade_up_weapons_and_armor() {
    let (mut z, mut fx) = (mob("zombie"), Vec::new());
    assert_eq!(offer(&mut z, &item("stone_sword"), &mut fx), 1);
    assert!(z.mob().unwrap().x.persistent, "it stays for its loot");
    assert_eq!(offer(&mut z, &item("wooden_sword"), &mut fx), 0);
    assert_eq!(offer(&mut z, &item("diamond_sword"), &mut fx), 1);
    assert_eq!(held(&z, MAINHAND), "diamond_sword");
    assert_eq!(dropped(&fx), ["stone_sword"], "what it took always drops");
    assert_eq!(offer(&mut z, &item("iron_chestplate"), &mut fx), 1);
    assert_eq!(offer(&mut z, &item("leather_chestplate"), &mut fx), 0);
    assert_eq!(offer(&mut z, &item("diamond_chestplate"), &mut fx), 1);
    assert_eq!(held(&z, CHEST), "diamond_chestplate");
    assert_eq!(z.mob().unwrap().x.equip.drop[CHEST], KEEPS);
}

#[test]
fn equal_gear_is_swapped_for_less_wear() {
    let (mut z, mut fx) = (mob("zombie"), Vec::new());
    offer(&mut z, &damaged("iron_sword", 100), &mut fx);
    assert_eq!(offer(&mut z, &damaged("iron_sword", 120), &mut fx), 0);
    assert_eq!(offer(&mut z, &damaged("iron_sword", 20), &mut fx), 1);
    assert_eq!(item_info::damage(&z.equipment(MAINHAND)), 20);
}

#[test]
fn an_empty_hand_takes_a_whole_stack_and_worse_armor() {
    let (mut z, mut fx) = (mob("zombie"), Vec::new());
    let mut dirt = item("dirt");
    dirt.count = 12;
    assert_eq!(offer(&mut z, &dirt, &mut fx), 12);
    assert_eq!(z.equipment(MAINHAND).count, 12);
    let mut z = mob("zombie");
    offer(&mut z, &item("iron_helmet"), &mut fx);
    assert_eq!(offer(&mut z, &item("leather_helmet"), &mut fx), 1);
    assert_eq!(held(&z, MAINHAND), "leather_helmet");
    assert_eq!(held(&z, HEAD), "iron_helmet");
}

#[test]
fn every_type_has_its_taste() {
    let mut fx = Vec::new();
    let mut s = mob("skeleton");
    offer(&mut s, &item("bow"), &mut fx);
    assert_eq!(
        offer(&mut s, &item("diamond_sword"), &mut fx),
        0,
        "bows first"
    );
    assert_eq!(offer(&mut mob("skeleton"), &item("iron_spear"), &mut fx), 0);
    assert_eq!(offer(&mut mob("zombie"), &item("glow_ink_sac"), &mut fx), 0);
    let zp = &mut mob("zombified_piglin");
    assert_eq!(offer(zp, &item("glow_ink_sac"), &mut fx), 1);
    let mut d = mob("drowned");
    offer(&mut d, &item("nautilus_shell"), &mut fx);
    assert_eq!(
        offer(&mut d, &item("trident"), &mut fx),
        0,
        "it keeps the shell"
    );
    let brute = &mut mob("piglin_brute");
    assert_eq!(offer(brute, &item("diamond_axe"), &mut fx), 0);
    assert_eq!(offer(brute, &item("golden_axe"), &mut fx), 1);
    assert_eq!(offer(&mut mob("zombie"), &item("saddle"), &mut fx), 0);
    assert_eq!(
        offer(&mut mob("pillager"), &item("diamond_sword"), &mut fx),
        0
    );
}

#[test]
fn a_mob_without_the_flag_or_life_takes_nothing() {
    let mut z = mob("zombie");
    z.m().x.equip.pickup = false;
    assert!(z.plan_pickup(&item("iron_sword")).is_none());
    let mut z = mob("zombie");
    let mut fx = Vec::new();
    z.hurt(
        &DamageSource::plain("minecraft:generic_kill"),
        1000.0,
        1,
        &mut fx,
    );
    assert!(z.plan_pickup(&item("iron_sword")).is_none());
}

#[test]
fn a_raider_of_a_headless_wave_takes_the_banner() {
    let (mut p, mut fx) = (mob("pillager"), Vec::new());
    p.set_equipment(MAINHAND, item("crossbow"));
    let banner = ominous_banner();
    assert!(p.plan_banner(&banner).is_none(), "its wave has a leader");
    assert_eq!(offer(&mut p, &banner, &mut fx), 0);
    p.m().x.leaderless = true;
    assert_eq!(offer(&mut p, &item("white_banner"), &mut fx), 0);
    assert_eq!(offer(&mut p, &banner, &mut fx), 1);
    assert!(p.wears_banner());
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Game(GameOp::RaidLeader { mob: 1 })))
    );
    assert!(p.plan_banner(&banner).is_none(), "one is enough");
}

#[test]
fn a_saved_banner_is_still_the_captain_banner() {
    let tag = crate::item_nbt::item_to_nbt(&ominous_banner());
    let back = crate::item_nbt::item_from_nbt(&tag).expect("item");
    assert!(is_ominous_banner(&back));
    assert!(!is_ominous_banner(&item("white_banner")));
}

#[test]
fn foxes_take_one_and_spit_out_junk_for_food() {
    let (mut f, mut fx) = (mob("fox"), Vec::new());
    let mut eggs = item("egg");
    eggs.count = 5;
    assert_eq!(offer(&mut f, &eggs, &mut fx), 1);
    assert_eq!(offer(&mut f, &item("emerald"), &mut fx), 0);
    assert_eq!(
        offer(&mut f, &item("apple"), &mut fx),
        0,
        "it just took something"
    );
    f.m().x.eaten = 5;
    assert_eq!(offer(&mut f, &item("apple"), &mut fx), 1);
    assert_eq!(held(&f, MAINHAND), "apple");
    assert_eq!(dropped(&fx), ["egg"]);
}
