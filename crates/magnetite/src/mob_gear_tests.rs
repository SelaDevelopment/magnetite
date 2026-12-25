// In process checks of golems, gear clicks, sniffer eggs, the poppy gift and leads.

use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use crate::mob_gear::Held;
use magnetite_block::Level as _;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::mob::copper_golem::MobWork;
use magnetite_entity::mob::equip::{MAINHAND, SADDLE};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{Effect, Vec3};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

fn stack(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).expect("item");
    ItemStack::new(id as i32, count)
}

fn item_name(s: &ItemStack) -> &'static str {
    magnetite_data::registries::ITEM
        .name(s.item as u32)
        .unwrap_or("")
}

// A flat world with one player standing at spawn.
fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, id, y)
}

fn set(s: &mut TestServer, pos: [i32; 3], block: u32) {
    s.game
        .with_level(|l| magnetite_block::set_block(l, pos, block, 3));
}

fn of_kind(s: &mut TestServer, kind: &str) -> Vec<i32> {
    let ents = &mut s.game.entities;
    let mut out: Vec<i32> = ents
        .ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| e.kind.name == kind && !e.removed)
        })
        .collect();
    out.sort_unstable();
    out
}

fn dropped(fx: &[Effect]) -> Vec<&'static str> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Spawn(e) => e.item().map(|i| item_name(&i.stack)),
            _ => None,
        })
        .collect()
}

// A player clicks a mob with a held item.
fn click(
    s: &mut TestServer,
    pid: i32,
    target: i32,
    held: &ItemStack,
    creative: bool,
) -> (Option<Held>, Vec<Effect>) {
    let mut fx = Vec::new();
    // Safe because the test runs alone and the player and the mob are different entities.
    let p = unsafe { s.game.entities.get_shared(pid) }.expect("player");
    let e = unsafe { s.game.entities.get_unchecked(target) }.expect("mob");
    let h = crate::mob_gear::click((p, 0), e, held, false, creative, &mut fx);
    (h, fx)
}

#[test]
fn pumpkins_build_snow_iron_and_copper_golems() {
    let (mut s, _, y) = world("gear-build");
    // A snow golem from two snow blocks.
    set(&mut s, [10, y, 0], state("snow_block"));
    set(&mut s, [10, y + 1, 0], state("snow_block"));
    set(&mut s, [10, y + 2, 0], state("carved_pumpkin"));
    assert_eq!(of_kind(&mut s, "minecraft:snow_golem").len(), 1);
    assert!(magnetite_data::blocks::is_air_state(s.game.bs([10, y, 0])));
    // An iron golem from a T of iron blocks.
    let iron = state("iron_block");
    for p in [[20, y, 0], [20, y + 1, 0], [19, y + 1, 0], [21, y + 1, 0]] {
        set(&mut s, p, iron);
    }
    set(&mut s, [20, y + 2, 0], state("carved_pumpkin"));
    assert_eq!(of_kind(&mut s, "minecraft:iron_golem").len(), 1);
    // A copper golem from a weathered copper block.
    set(&mut s, [30, y, 0], state("weathered_copper"));
    let pumpkin = magnetite_block::state::with(state("carved_pumpkin"), "facing", "east");
    set(&mut s, [30, y + 1, 0], pumpkin);
    let golems = of_kind(&mut s, "minecraft:copper_golem");
    assert_eq!(golems.len(), 1);
    let g = s.game.entities.get_mut(golems[0]).expect("golem");
    assert_eq!(g.golem_weather(), 2, "weathered like its block");
    assert!(!g.golem_waxed());
    assert_eq!((g.pos.x, g.pos.z), (30.5, 0.5));
    let chest = s.game.bs([30, y, 0]);
    assert_eq!(
        magnetite_block::state::name(chest),
        "minecraft:weathered_copper_chest"
    );
    assert_eq!(magnetite_block::state::prop(chest, "facing"), Some("east"));
    assert!(magnetite_data::blocks::is_air_state(s.game.bs([
        30,
        y + 1,
        0
    ])));
    // Waxed copper makes a waxed chest.
    set(&mut s, [40, y, 0], state("waxed_exposed_copper"));
    set(&mut s, [40, y + 1, 0], state("carved_pumpkin"));
    assert_eq!(
        magnetite_block::state::name(s.game.bs([40, y, 0])),
        "minecraft:waxed_exposed_copper_chest"
    );
    // Plain blocks build nothing.
    set(&mut s, [50, y, 0], state("stone"));
    set(&mut s, [50, y + 1, 0], state("carved_pumpkin"));
    assert_eq!(of_kind(&mut s, "minecraft:copper_golem").len(), 2);
}

#[test]
fn a_golem_chest_joins_a_neighbour_of_another_stage() {
    let (mut s, _, y) = world("gear-join");
    // An oxidized chest facing north waits to the east of the copper block.
    let old = magnetite_block::state::with(state("oxidized_copper_chest"), "facing", "north");
    set(&mut s, [11, y, 0], old);
    set(&mut s, [10, y, 0], state("copper_block"));
    let pumpkin = magnetite_block::state::with(state("carved_pumpkin"), "facing", "north");
    set(&mut s, [10, y + 1, 0], pumpkin);
    let new = s.game.bs([10, y, 0]);
    let other = s.game.bs([11, y, 0]);
    assert_eq!(magnetite_block::state::prop(new, "type"), Some("left"));
    assert_eq!(magnetite_block::state::prop(other, "type"), Some("right"));
    // The pair takes the least oxidized stage.
    assert_eq!(magnetite_block::state::name(new), "minecraft:copper_chest");
}

fn chest_items(s: &mut TestServer, pos: [i32; 3]) -> Vec<ItemStack> {
    s.game.with_level(|l| {
        let d = l
            .block_entity(pos)
            .map(|be| be.data.clone())
            .unwrap_or_default();
        magnetite_inventory::furnace::read_items(&d, 27)
    })
}

fn put_items(s: &mut TestServer, pos: [i32; 3], items: &[ItemStack]) {
    s.game.with_level(|l| {
        let be = l.block_entity_mut(pos).expect("chest");
        let mut all = items.to_vec();
        all.resize(27, ItemStack::empty());
        magnetite_inventory::furnace::write_items(&mut be.data, &all);
    });
}

// Sound ids of the sound packets player zero was sent.
fn heard(s: &mut TestServer) -> Vec<i32> {
    use magnetite_protocol::packets::play::Sound;
    use magnetite_protocol::{Decode, Packet};
    s.packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == Sound::ID).then_some(())?;
            match Sound::decode(&mut r).ok()?.sound {
                magnetite_protocol::types::Holder::Reference(i) => Some(i),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn copper_golems_carry_items_from_copper_chests_to_chests() {
    let (mut s, pid, y) = world("gear-chests");
    let at = s.game.entities.get_mut(pid).expect("player").pos;
    // Viewers count for the whole process so no other test may use this place.
    let (bx, bz) = (at.x.floor() as i32 + 5, at.z.floor() as i32 + 7);
    let from = [bx, y, bz];
    let to = [bx + 3, y, bz];
    set(&mut s, from, state("weathered_copper_chest"));
    set(&mut s, to, state("chest"));
    put_items(
        &mut s,
        from,
        &[ItemStack::empty(), stack("cobblestone", 40)],
    );
    let golem = s
        .game
        .summon(
            "minecraft:copper_golem",
            [f64::from(bx) + 1.5, f64::from(y), f64::from(bz) + 0.5],
        )
        .expect("golem");
    s.tick();
    s.drain();
    crate::mob_gear::mob_work(
        &mut s.game,
        MobWork::ChestLid {
            golem,
            pos: from,
            open: true,
        },
    );
    assert_eq!(
        crate::containers::viewer_count("minecraft:overworld", from),
        1
    );
    s.tick();
    let open =
        magnetite_entity::sound_id("minecraft:block.copper_chest_weathered.open").expect("sound");
    assert!(heard(&mut s).contains(&open), "the weathered hinge");
    crate::mob_gear::mob_work(&mut s.game, MobWork::ChestTake { golem, pos: from });
    let held = s
        .game
        .entities
        .get_mut(golem)
        .expect("golem")
        .equipment(MAINHAND);
    assert_eq!(
        (item_name(&held), held.count),
        ("minecraft:cobblestone", 16)
    );
    assert_eq!(chest_items(&mut s, from)[1].count, 24, "sixteen taken");
    crate::mob_gear::mob_work(
        &mut s.game,
        MobWork::ChestLid {
            golem,
            pos: from,
            open: false,
        },
    );
    assert_eq!(
        crate::containers::viewer_count("minecraft:overworld", from),
        0
    );
    crate::mob_gear::mob_work(&mut s.game, MobWork::ChestPut { golem, pos: to });
    let e = s.game.entities.get_mut(golem).expect("golem");
    assert!(e.equipment(MAINHAND).is_empty(), "all put down");
    let put = chest_items(&mut s, to);
    assert_eq!(
        (item_name(&put[0]), put[0].count),
        ("minecraft:cobblestone", 16)
    );
    // Work at a block that is no chest does nothing.
    crate::mob_gear::mob_work(
        &mut s.game,
        MobWork::ChestTake {
            golem,
            pos: [bx, y + 3, bz],
        },
    );
    let e = s.game.entities.get_mut(golem).expect("golem");
    assert!(e.equipment(MAINHAND).is_empty());
}

#[test]
fn golems_leave_the_other_stacks_of_a_double_chest_alone() {
    let (mut s, _, y) = world("gear-double");
    let [west, east] = [[4, y, 7], [5, y, 7]];
    let half = |kind| magnetite_block::state::with(state("chest"), "type", kind);
    set(&mut s, west, half("left"));
    set(&mut s, east, half("right"));
    let halves = s
        .game
        .with_level(|l| crate::containers::chest_halves(l.block(west), west));
    assert!(halves.contains(&east));
    // One slot holds an item this version does not know.
    let mut full = vec![stack("dirt", 64); 27];
    full[3] = stack("cobblestone", 60);
    put_items(&mut s, halves[0], &full);
    put_items(&mut s, halves[1], &[stack("dirt", 1)]);
    let kinds = |s: &mut TestServer, new: Option<&str>| {
        s.game.with_level(|l| {
            let be = l.block_entity_mut(halves[0]).expect("chest");
            let Some(Tag::List(list)) = be.data.get_mut("Items") else {
                return Vec::new();
            };
            if let (Some(new), Some(Tag::Compound(c))) = (new, list.get_mut(5)) {
                c.insert("id".into(), new.into());
            }
            let ids = list.iter().filter_map(Tag::as_compound);
            ids.filter_map(|c| c.get("id")?.as_str().map(str::to_owned))
                .collect()
        })
    };
    let mut before = kinds(&mut s, Some("other:thing"));
    before.sort();
    let same = |s: &mut TestServer| {
        let mut now = kinds(s, None);
        now.sort();
        now == before
    };
    let at = [4.5, f64::from(y), 5.5];
    let golem = s.game.summon("minecraft:copper_golem", at).expect("golem");
    let hold = |s: &mut TestServer, item| {
        let e = s.game.entities.get_mut(golem).expect("golem");
        e.set_equipment(MAINHAND, item);
    };
    hold(&mut s, stack("cobblestone", 16));
    let pos = halves[1];
    crate::mob_gear::mob_work(&mut s.game, MobWork::ChestPut { golem, pos });
    let first = chest_items(&mut s, halves[0]);
    let second = chest_items(&mut s, halves[1]);
    assert_eq!((first[3].count, first[4].count), (64, 64));
    assert_eq!((second[0].count, second[1].count), (1, 12));
    assert_eq!(item_name(&second[1]), "minecraft:cobblestone");
    assert!(same(&mut s), "the unknown stack stays");
    hold(&mut s, ItemStack::empty());
    crate::mob_gear::mob_work(&mut s.game, MobWork::ChestTake { golem, pos });
    assert_eq!(chest_items(&mut s, halves[0])[0].count, 48);
    assert!(same(&mut s), "the unknown stack stays");
}

#[test]
fn shears_take_off_saddles_and_golem_poppies() {
    let (mut s, pid, y) = world("gear-shears");
    let shears = stack("shears", 1);
    let horse = s
        .game
        .summon("minecraft:horse", [3.5, f64::from(y), 0.5])
        .expect("horse");
    s.game
        .entities
        .get_mut(horse)
        .expect("horse")
        .set_equipment(SADDLE, stack("saddle", 1));
    let (h, fx) = click(&mut s, pid, horse, &shears, false);
    assert_eq!(h, Some(Held::Wear));
    assert_eq!(dropped(&fx), ["minecraft:saddle"]);
    assert!(
        s.game
            .entities
            .get_mut(horse)
            .expect("horse")
            .equipment(SADDLE)
            .is_empty()
    );
    // Nothing left to shear.
    assert_eq!(click(&mut s, pid, horse, &shears, false).0, None);
    // A copper golem wearing a poppy loses it.
    let golem = s
        .game
        .summon("minecraft:copper_golem", [6.5, f64::from(y), 0.5])
        .expect("golem");
    s.game
        .entities
        .get_mut(golem)
        .expect("golem")
        .set_equipment(SADDLE, stack("poppy", 1));
    let (h, fx) = click(&mut s, pid, golem, &shears, true);
    assert_eq!(h, Some(Held::Wear));
    assert_eq!(dropped(&fx), ["minecraft:poppy"]);
    assert!(
        s.game
            .entities
            .get_mut(golem)
            .expect("golem")
            .equipment(SADDLE)
            .is_empty()
    );
}

#[test]
fn honeycomb_waxes_a_copper_golem_and_axes_scrape_it() {
    let (mut s, pid, y) = world("gear-wax");
    let golem = s
        .game
        .summon("minecraft:copper_golem", [3.5, f64::from(y), 0.5])
        .expect("golem");
    s.game
        .entities
        .get_mut(golem)
        .expect("golem")
        .set_golem_weather(2);
    let (h, _) = click(&mut s, pid, golem, &stack("honeycomb", 4), false);
    assert_eq!(h, Some(Held::Consume));
    assert!(s.game.entities.get_mut(golem).expect("golem").golem_waxed());
    assert_eq!(
        click(&mut s, pid, golem, &stack("honeycomb", 4), false).0,
        None,
        "already waxed"
    );
    let axe = stack("iron_axe", 1);
    let (h, _) = click(&mut s, pid, golem, &axe, false);
    assert_eq!(h, Some(Held::Wear));
    let g = s.game.entities.get_mut(golem).expect("golem");
    assert!(!g.golem_waxed(), "the wax came off first");
    assert_eq!(g.golem_weather(), 2);
    click(&mut s, pid, golem, &axe, false);
    assert_eq!(
        s.game
            .entities
            .get_mut(golem)
            .expect("golem")
            .golem_weather(),
        1,
        "then a stage of rust"
    );
}

#[test]
fn bred_sniffers_lay_an_egg() {
    let (mut s, _, y) = world("gear-egg");
    let at = Vec3::new(2.5, f64::from(y), 0.5);
    crate::mob_gear::lay_sniffer_egg(&mut s.game, at);
    let eggs: Vec<i32> = of_kind(&mut s, "minecraft:item")
        .into_iter()
        .filter(|&id| {
            s.game
                .entities
                .get_mut(id)
                .and_then(|e| e.item().map(|i| item_name(&i.stack)))
                == Some("minecraft:sniffer_egg")
        })
        .collect();
    assert_eq!(eggs.len(), 1);
    let e = s.game.entities.get_mut(eggs[0]).expect("egg");
    assert_eq!(e.pos, at);
}

#[test]
fn an_iron_golem_gives_a_copper_golem_without_a_flower_its_poppy() {
    let (mut s, _, y) = world("gear-gift");
    let iron = s
        .game
        .summon("minecraft:iron_golem", [0.5, f64::from(y), 0.5])
        .expect("iron golem");
    let near = s
        .game
        .summon("minecraft:copper_golem", [3.5, f64::from(y), 0.5])
        .expect("golem");
    let far = s
        .game
        .summon("minecraft:copper_golem", [12.5, f64::from(y), 0.5])
        .expect("golem");
    let villager = s
        .game
        .summon("minecraft:villager", [-3.5, f64::from(y), 0.5])
        .expect("villager");
    for target in [near, far, villager] {
        crate::mob_gear::mob_work(
            &mut s.game,
            MobWork::GiftFlower {
                golem: iron,
                target,
            },
        );
    }
    let antenna = |s: &mut TestServer, id: i32| {
        let e: &mut GameEntity = s.game.entities.get_mut(id).expect("mob");
        e.equipment(SADDLE)
    };
    assert_eq!(item_name(&antenna(&mut s, near)), "minecraft:poppy");
    assert!(antenna(&mut s, far).is_empty(), "out of reach");
    assert!(antenna(&mut s, villager).is_empty(), "villagers only look");
    // A golem that already wears something keeps it.
    s.game
        .entities
        .get_mut(near)
        .expect("golem")
        .set_equipment(SADDLE, stack("dandelion", 1));
    crate::mob_gear::mob_work(
        &mut s.game,
        MobWork::GiftFlower {
            golem: iron,
            target: near,
        },
    );
    assert_eq!(item_name(&antenna(&mut s, near)), "minecraft:dandelion");
}

// The pull a lead gives a cow from a holder eight blocks away moving one way.
fn pulled(s: &mut TestServer, cow: i32, motion: Vec3) -> Vec3 {
    let info = s.game.world_info();
    let view = crate::settled::Settled::new(&s.game.chunks, info, s.game.tick);
    let e = s.game.entities.get_mut(cow).expect("cow");
    e.vel = Vec3::ZERO;
    e.yaw = 0.0;
    let at = e.pos;
    let holder = magnetite_entity::Holder {
        pos: at + Vec3::new(8.0, 0.0, 0.0),
        yaw: 0.0,
        width: 0.6,
        height: 1.8,
        knot: false,
        id: -5,
        quad: false,
        motion,
    };
    let mut fx = Vec::new();
    e.leash = Some(-5);
    e.tick_leash(Some(holder), &view, &mut fx);
    assert_eq!(e.leash, Some(-5), "still tied");
    e.vel
}

#[test]
fn a_lead_pulls_harder_toward_a_holder_that_moves_away() {
    let (mut s, _, y) = world("gear-lead");
    let cow = s
        .game
        .summon("minecraft:cow", [0.5, f64::from(y), 0.5])
        .expect("cow");
    let still = pulled(&mut s, cow, Vec3::ZERO);
    assert!(still.x > 0.0, "toward the holder");
    let away = pulled(&mut s, cow, Vec3::new(0.5, 0.0, 0.0));
    let diff = away - still;
    assert!(
        (diff.x - 0.5 * 0.11).abs() < 1.0e-9,
        "eleven hundredths of {diff:?}"
    );
    assert!(diff.y.abs() < 1.0e-12 && diff.z.abs() < 1.0e-12);
}

#[test]
fn a_statue_leaves_the_gear_and_the_lead_of_its_golem() {
    let (mut s, pid, y) = world("gear-statue");
    let at = [10.5, f64::from(y), 0.5];
    let golem = s
        .game
        .summon("minecraft:copper_golem", at)
        .expect("a golem");
    s.tick();
    let e = s.game.entities.get_mut(golem).expect("a golem");
    e.hold(MAINHAND, stack("dirt", 1));
    e.hold(SADDLE, stack("poppy", 1));
    e.set_equipment(magnetite_entity::mob::equip::OFFHAND, stack("stick", 1));
    e.leash = Some(pid);
    super::turn_to_statue(&mut s.game, golem, 1, 0);
    s.tick();
    let mut left: Vec<_> = of_kind(&mut s, "minecraft:item")
        .into_iter()
        .filter_map(|id| s.game.entities.get(id)?.item().map(|i| item_name(&i.stack)))
        .collect();
    left.sort_unstable();
    assert_eq!(
        left,
        ["minecraft:dirt", "minecraft:lead", "minecraft:poppy"]
    );
    assert!(of_kind(&mut s, "minecraft:copper_golem").is_empty());
}

#[test]
fn plugins_keep_the_poppy_of_a_copper_golem() {
    let (mut s, pid, y) = world("gear-refused");
    let at = [3.5, f64::from(y), 0.5];
    let golem = s.game.summon("minecraft:copper_golem", at).expect("golem");
    let e = s.game.entities.get_mut(golem).expect("golem");
    e.set_equipment(SADDLE, stack("poppy", 1));
    let shears = stack("shears", 1);
    fake::listen();
    fake::answer(ids::SHEAR, vec![CANCELLED]);
    let (_, fx) = click(&mut s, pid, golem, &shears, false);
    assert!(dropped(&fx).is_empty());
    fake::clear_answers();
    let (_, fx) = click(&mut s, pid, golem, &shears, false);
    assert_eq!(dropped(&fx), ["minecraft:poppy"]);
}
