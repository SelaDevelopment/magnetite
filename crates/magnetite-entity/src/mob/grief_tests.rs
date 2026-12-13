// Unit tests of the enderman, silverfish, rabbit and fox block goals and end crystal fire.

use super::*;
use crate::entity::{DamageSource, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use std::cell::Cell;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    griefing: bool,
}

impl World {
    fn new() -> Self {
        let blocks = TestWorld {
            floor: 1,
            ..Default::default()
        };
        Self {
            blocks,
            now: Cell::new(0),
            griefing: true,
        }
    }

    fn put(&mut self, p: [i32; 3], state: u32) {
        self.blocks.blocks.insert(p, state);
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
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn mob_griefing(&self) -> bool {
        self.griefing
    }
}

fn state(name: &str) -> u32 {
    blocks::default_state(name).unwrap()
}

fn with(name: &str, props: &[(&str, &str)]) -> u32 {
    blocks::by_name(name).unwrap().state_with(props).unwrap()
}

fn mob(name: &str, pos: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(super::super::new_mob(7, kind, pos, Rng::new(seed)).unwrap());
    e.on_ground = true;
    e
}

fn griefs(fx: &[Effect]) -> Vec<Grief> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Grief(g)) => Some(*g),
            _ => None,
        })
        .collect()
}

#[test]
fn infested_blocks_map_to_their_hosts() {
    let stone = state("stone");
    let infested = state("infested_stone");
    assert!(is_infestable(stone) && !is_infested(stone));
    assert!(is_infested(infested) && !is_infestable(infested));
    assert_eq!(infested_by_host(stone), Some(infested));
    assert_eq!(host_by_infested(infested), Some(stone));
    let deep = with("deepslate", &[("axis", "x")]);
    let deep_infested = with("infested_deepslate", &[("axis", "x")]);
    assert_eq!(
        infested_by_host(deep),
        Some(deep_infested),
        "the axis stays"
    );
    assert_eq!(host_by_infested(deep_infested), Some(deep));
    assert_eq!(
        infested_by_host(state("mossy_stone_bricks")),
        Some(state("infested_mossy_stone_bricks"))
    );
    assert!(!is_infestable(state("dirt")));
    assert_eq!(infested_by_host(state("andesite")), None);
}

#[test]
fn an_enderman_takes_only_blocks_it_can_reach() {
    let mut w = World::new();
    let dirt = state("dirt");
    // A ring of dirt two wide around the enderman feet, the outer ring hiding behind the inner.
    for x in -2..=2 {
        for z in -2..=2 {
            if (x, z) != (0, 0) {
                w.put([x, 1, z], dirt);
            }
        }
    }
    let mut e = mob("enderman", Vec3::new(0.5, 1.0, 0.5), 11);
    let mut g = GriefGoal::TakeBlock;
    let mut fx = Vec::new();
    for _ in 0..400 {
        tick(&mut g, &mut e, &w, &mut fx);
    }
    let taken = griefs(&fx);
    assert!(!taken.is_empty(), "some block was in reach");
    for t in taken {
        let Grief::Take { pos, state, .. } = t else {
            panic!("only takes, got {t:?}");
        };
        assert_eq!(state, dirt);
        assert_eq!(pos[1], 1, "only blocks at its feet are there");
        assert!(
            pos[0].abs() <= 1 && pos[2].abs() <= 1,
            "{pos:?} hides behind the inner ring"
        );
    }
    // Carrying a block, the take goal no longer starts, the leave goal may.
    set_carried_block(&mut e, dirt);
    let mut take = GriefGoal::TakeBlock;
    assert!((0..200).all(|_| !can_use(&mut take, &mut e, &w)));
    let mut leave = GriefGoal::LeaveBlock;
    assert!((0..20000).any(|_| can_use(&mut leave, &mut e, &w)));
    w.griefing = false;
    assert!((0..20000).all(|_| !can_use(&mut leave, &mut e, &w)));
}

#[test]
fn an_enderman_leaves_its_block_beside_itself() {
    let w = World::new();
    let mut e = mob("enderman", Vec3::new(0.5, 1.0, 0.5), 3);
    let mut g = GriefGoal::LeaveBlock;
    let mut fx = Vec::new();
    tick(&mut g, &mut e, &w, &mut fx);
    assert!(griefs(&fx).is_empty(), "nothing to put down");
    set_carried_block(&mut e, state("sand"));
    for _ in 0..50 {
        tick(&mut g, &mut e, &w, &mut fx);
    }
    let spots = griefs(&fx);
    assert_eq!(spots.len(), 50);
    for s in spots {
        let Grief::Place { enderman, pos } = s else {
            panic!("only places, got {s:?}");
        };
        assert_eq!(enderman, 7);
        assert!((-1..=1).contains(&pos[0]) && (-1..=1).contains(&pos[2]));
        assert!((1..=2).contains(&pos[1]));
    }
}

#[test]
fn a_ray_stops_at_the_first_outline() {
    let mut w = World::new();
    w.put([2, 1, 0], state("stone"));
    let from = Vec3::new(0.5, 1.5, 0.5);
    let to = Vec3::new(3.5, 1.5, 0.5);
    assert_eq!(clip_block(&w, from, to), [2, 1, 0]);
    // Plants have no collision but an outline, water has none.
    w.put([1, 1, 0], state("poppy"));
    assert_eq!(clip_block(&w, from, to), [1, 1, 0]);
    w.put([1, 1, 0], state("water"));
    assert_eq!(clip_block(&w, from, to), [2, 1, 0]);
    // A ray meeting nothing ends in the block of its end.
    let up = Vec3::new(0.5, 5.5, 0.5);
    assert_eq!(clip_block(&w, from, up), [0, 5, 0]);
}

#[test]
fn a_silverfish_hides_in_stone_next_to_it() {
    let mut w = World::new();
    let stone = state("stone");
    for p in [[1, 1, 0], [-1, 1, 0], [0, 1, 1], [0, 1, -1], [0, 2, 0]] {
        w.put(p, stone);
    }
    let mut e = mob("silverfish", Vec3::new(0.5, 1.0, 0.5), 5);
    let mut g = GriefGoal::Merge {
        merge: None,
        wanted: Vec3::ZERO,
    };
    let mut fx = Vec::new();
    let used = (0..200).any(|_| {
        can_use(&mut g, &mut e, &w) && matches!(g, GriefGoal::Merge { merge: Some(_), .. })
    });
    assert!(used, "the silverfish picked a stone to hide in");
    start(&mut g, &mut e, &w, &mut fx);
    let merges = griefs(&fx);
    let [
        Grief::Merge {
            silverfish,
            pos,
            host,
        },
    ] = merges[..]
    else {
        panic!("one merge, got {merges:?}");
    };
    assert_eq!((silverfish, host), (7, stone));
    let d = (pos[0].abs(), pos[1] - 1, pos[2].abs());
    assert!(matches!(d, (1, 0, 0) | (0, 1, 0) | (0, 0, 1) | (0, -1, 0)));
    assert!(
        !can_continue(&mut g, &mut e, &w),
        "merging ends the goal at once"
    );
    // Without mob griefing it only strolls.
    w.griefing = false;
    let mut g = GriefGoal::Merge {
        merge: None,
        wanted: Vec3::ZERO,
    };
    for _ in 0..200 {
        can_use(&mut g, &mut e, &w);
        assert!(matches!(g, GriefGoal::Merge { merge: None, .. }));
    }
}

#[test]
fn a_silverfish_hurt_by_an_entity_calls_its_friends_after_a_second() {
    let w = World::new();
    let mut e = mob("silverfish", Vec3::new(0.5, 1.0, 0.5), 9);
    let mut fx = Vec::new();
    // Damage without a cause does not wake anyone.
    e.hurt(&DamageSource::named("minecraft:cactus"), 0.5, 0, &mut fx);
    fx.clear();
    for _ in 0..30 {
        w.now.set(w.now.get() + 1);
        e.tick_mob(&w, &mut fx);
    }
    assert!(griefs(&fx).is_empty(), "a cactus wakes nobody");
    let hit = DamageSource::named("minecraft:mob_attack").caused_by(40, Vec3::ZERO, false);
    e.hurt(&hit, 0.5, w.now.get(), &mut fx);
    let mut woke = None;
    for t in 0..40 {
        w.now.set(w.now.get() + 1);
        fx.clear();
        e.tick_mob(&w, &mut fx);
        if griefs(&fx).contains(&Grief::Wake { silverfish: 7 }) {
            woke = Some(t);
            break;
        }
    }
    let t = woke.expect("the silverfish called");
    assert!((15..=25).contains(&t), "after about a second, took {t}");
    // Magic wakes them as well.
    let mut g = GriefGoal::WakeFriends {
        look_for_friends: 0,
    };
    g.notify_hurt();
    assert!(matches!(
        g,
        GriefGoal::WakeFriends {
            look_for_friends: 10
        }
    ));
}

// Farmland with ripe carrots and a rabbit standing in them.
fn garden() -> (World, Entity<()>, u32) {
    let mut w = World::new();
    w.put([0, 0, 0], state("farmland"));
    let ripe = with("carrots", &[("age", "7")]);
    w.put([0, 1, 0], ripe);
    let rabbit = mob("rabbit", Vec3::new(0.5, 0.9375, 0.5), 2);
    (w, rabbit, ripe)
}

fn raid() -> GriefGoal {
    GriefGoal::RaidGarden {
        walk: MoveTo::default(),
        wants: false,
        can_raid: false,
        more_carrots: 0,
        counted: 0,
    }
}

#[test]
fn a_rabbit_nibbles_ripe_carrots_it_stands_in() {
    let (w, mut e, ripe) = garden();
    let mut g = raid();
    let mut fx = Vec::new();
    assert!(can_use(&mut g, &mut e, &w), "the carrots are found");
    start(&mut g, &mut e, &w, &mut fx);
    tick(&mut g, &mut e, &w, &mut fx);
    let younger = with("carrots", &[("age", "6")]);
    assert_eq!(
        griefs(&fx),
        vec![Grief::Nibble {
            pos: [0, 1, 0],
            from: ripe,
            to: younger
        }]
    );
    assert!(fx.iter().any(|f| matches!(
        f,
        Effect::Game(GameOp::LevelEvent { event: 2001, data, .. }) if *data == ripe as i32
    )));
    // Full for two seconds or so, the next search finds nothing to raid.
    let GriefGoal::RaidGarden {
        walk, more_carrots, ..
    } = &mut g
    else {
        unreachable!()
    };
    assert_eq!(*more_carrots, 40);
    walk.next_start = 0;
    assert!(!can_use(&mut g, &mut e, &w), "not hungry yet");
    // Carrots that became a seedling after the search go away whole and quietly.
    let (mut w, mut e, _) = garden();
    let seedling = with("carrots", &[("age", "0")]);
    let mut g = raid();
    assert!(can_use(&mut g, &mut e, &w));
    w.put([0, 1, 0], seedling);
    let mut fx = Vec::new();
    start(&mut g, &mut e, &w, &mut fx);
    tick(&mut g, &mut e, &w, &mut fx);
    assert_eq!(
        griefs(&fx),
        vec![Grief::Nibble {
            pos: [0, 1, 0],
            from: seedling,
            to: 0
        }]
    );
    assert!(
        !fx.iter()
            .any(|f| matches!(f, Effect::Game(GameOp::LevelEvent { .. }))),
        "no break particles for a seedling"
    );
}

#[test]
fn a_cancelled_nibble_leaves_the_carrots_and_the_goal() {
    fake::listen();
    let (w, mut e, _) = garden();
    let mut g = raid();
    let mut fx = Vec::new();
    assert!(can_use(&mut g, &mut e, &w));
    start(&mut g, &mut e, &w, &mut fx);
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    tick(&mut g, &mut e, &w, &mut fx);
    fake::clear_answers();
    assert!(griefs(&fx).is_empty(), "no change after the cancel");
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(7));
    assert_eq!(r.str().as_deref(), Some("minecraft:rabbit"));
    r.double();
    r.double();
    r.double();
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(1), Some(0)));
    let younger = with("carrots", &[("age", "6")]);
    assert_eq!(
        r.int(),
        Some(younger as i32),
        "the event names the younger crop"
    );
    let GriefGoal::RaidGarden {
        can_raid,
        more_carrots,
        ..
    } = &g
    else {
        unreachable!()
    };
    assert!(*can_raid, "like Paper the goal keeps its find");
    assert_eq!(*more_carrots, 0);
}

#[test]
fn a_fox_picks_berries_after_waiting_two_seconds() {
    let mut w = World::new();
    let bush = with("sweet_berry_bush", &[("age", "3")]);
    w.put([1, 1, 0], bush);
    let mut e = mob("fox", Vec3::new(0.5, 1.0, 0.5), 4);
    let mut g = GriefGoal::EatBerries {
        walk: MoveTo::default(),
        waited: 0,
    };
    let mut fx = Vec::new();
    assert!(can_use(&mut g, &mut e, &w), "the bush is found");
    start(&mut g, &mut e, &w, &mut fx);
    let mut picked = None;
    for t in 0..60 {
        tick(&mut g, &mut e, &w, &mut fx);
        if !griefs(&fx).is_empty() {
            picked = Some(t);
            break;
        }
    }
    assert_eq!(picked, Some(41), "it waits forty ticks next to the bush");
    assert_eq!(
        griefs(&fx),
        vec![Grief::Berries {
            fox: 7,
            pos: [1, 1, 0]
        }]
    );
    // An unripe bush is no target, a vine with berries is.
    let mut w = World::new();
    w.put([1, 1, 0], with("sweet_berry_bush", &[("age", "1")]));
    let mut g = GriefGoal::EatBerries {
        walk: MoveTo::default(),
        waited: 0,
    };
    assert!(!can_use(&mut g, &mut e, &w));
    w.put([1, 1, 0], with("cave_vines_plant", &[("berries", "true")]));
    if let GriefGoal::EatBerries { walk, .. } = &mut g {
        walk.next_start = 0;
    }
    assert!(can_use(&mut g, &mut e, &w));
}

#[test]
fn an_end_crystal_lights_fire_only_in_the_end() {
    let mut w = World::new();
    let make = |dim: u8| {
        let mut c: Entity<()> = spawned(
            crate::thing::new_static(
                9,
                "minecraft:end_crystal",
                Vec3::new(0.5, 1.0, 0.5),
                Rng::new(1),
            )
            .unwrap(),
        );
        c.dim = dim;
        c
    };
    let mut fx = Vec::new();
    make(magnetite_data::dims::END).tick_thing(&w, &mut fx);
    assert_eq!(
        griefs(&fx),
        vec![Grief::Kindle {
            crystal: 9,
            pos: [0, 1, 0]
        }]
    );
    fx.clear();
    make(magnetite_data::dims::OVERWORLD).tick_thing(&w, &mut fx);
    assert!(griefs(&fx).is_empty(), "no dragon fight, no fire");
    w.put([0, 1, 0], state("fire"));
    make(magnetite_data::dims::END).tick_thing(&w, &mut fx);
    assert!(griefs(&fx).is_empty(), "the fire is lit already");
}

// Drops that name the block state as the item, so the test sees what the roll was given.
fn fake_block_drops(
    (dim, _): (u8, [i32; 3]),
    state: u32,
    tool: &ItemStack,
    holder: crate::loot::KillerGear,
    _: i64,
) -> Vec<ItemStack> {
    assert_eq!(holder.entity.kind, "minecraft:enderman");
    let silk = crate::item_info::enchantment_level(tool, "silk_touch");
    let item = magnetite_data::registries::ITEM.id("diamond_axe").unwrap() as i32;
    let mut out = vec![ItemStack::new(state as i32, 1 + silk)];
    if tool.item == item {
        out.push(ItemStack::new(i32::from(dim) + 1, 1));
    }
    out
}

#[test]
fn a_dead_enderman_drops_its_block() {
    set_block_drops(fake_block_drops);
    let mut e = mob("enderman", Vec3::new(0.5, 1.0, 0.5), 6);
    let mut drops = Vec::new();
    e.enderman_death_drop(&mut drops);
    assert!(drops.is_empty(), "empty hands drop nothing");
    let melon = state("melon");
    set_carried_block(&mut e, melon);
    let draws = e.rng.clone().next_long();
    e.enderman_death_drop(&mut drops);
    let want = vec![
        ItemStack::new(melon as i32, 2),
        ItemStack::new(i32::from(e.dim) + 1, 1),
    ];
    assert_eq!(
        drops, want,
        "the melon as mined with a silk touch diamond axe"
    );
    assert_eq!(e.rng.next_long(), draws, "the mob random is untouched");
    // With the mob drops rule off, as the enderman saw on its last tick, nothing comes.
    e.m().world_facts.no_mob_drops = true;
    drops.clear();
    e.enderman_death_drop(&mut drops);
    assert!(drops.is_empty(), "no mob drops");
}

#[test]
fn a_saved_rabbit_keeps_its_carrot_count() {
    let mut e = mob("rabbit", Vec3::new(0.5, 1.0, 0.5), 3);
    assert_eq!(e.more_carrot_ticks(), Some(0));
    assert!(e.set_more_carrot_ticks(40));
    // Five ticks later the count is down by up to two a tick, and reading draws nothing.
    e.age += 5;
    let left = e.more_carrot_ticks().unwrap();
    assert!((30..=40).contains(&left), "{left}");
    assert_eq!(e.more_carrot_ticks(), Some(left));
    let saved = crate::nbt::entity_to_nbt(&e).unwrap();
    assert_eq!(saved.get("MoreCarrotTicks"), Some(&Tag::Int(left)));
    let back = crate::nbt::entity_from_nbt("minecraft:rabbit", Vec3::ZERO, &saved, 8).unwrap();
    assert_eq!(
        back.more_carrot_ticks(),
        Some(left),
        "it counts on from the save"
    );
    // The goal later counts down the same way the reading did.
    let (mut more, mut counted) = e
        .mob()
        .unwrap()
        .goals
        .griefs()
        .find_map(|g| match g {
            GriefGoal::RaidGarden {
                more_carrots,
                counted,
                ..
            } => Some((*more_carrots, *counted)),
            _ => None,
        })
        .unwrap();
    assert!(!wants_more_food(&mut e, &mut more, &mut counted));
    assert_eq!(more, left);
    assert_eq!(mob("pig", Vec3::ZERO, 1).more_carrot_ticks(), None);
    assert!(!mob("pig", Vec3::ZERO, 1).set_more_carrot_ticks(5));
}
