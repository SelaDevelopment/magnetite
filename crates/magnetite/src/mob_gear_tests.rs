// In process checks of golems, gear clicks, sniffer eggs, the poppy gift and leads.

use crate::game::test_server::TestServer;
use crate::mob_gear::Held;
use magnetite_block::Level as _;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::Effect;
use magnetite_entity::mob::copper_golem::MobWork;
use magnetite_entity::mob::equip::{MAINHAND, SADDLE};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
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
