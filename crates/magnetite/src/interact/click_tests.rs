// What plugins and statistics learn from clicks on blocks.

use crate::entities::TileOut;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, held, hold, of, put, run, send, server};
use crate::plugin_events::fake;
use crate::stats::{Kind, value_id};
use magnetite_entity::Effect;
use magnetite_entity::plugin_hooks::ids;
use magnetite_inventory::stack::make;
use magnetite_jvm::events::{INVENTORY_CLICK, PLAYER_INTERACT};
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::packets::play::{EntityHand, UseItem, UseItemOn};
use magnetite_protocol::types::{BlockPos, ItemStack};
use parking_lot::Mutex;
use std::sync::Arc;

/// One interact event.
#[derive(Debug, PartialEq)]
struct Click {
    action: i32,
    pos: [i32; 3],
    face: i32,
    denied: i32,
    point: Option<[f64; 3]>,
}

impl Click {
    fn read(payload: &[u8]) -> Self {
        let mut r = WireReader::new(payload);
        let mut int = || r.int().expect("a number");
        let (_, action, _) = (int(), int(), int());
        let (pos, face) = ([int(), int(), int()], int());
        r.bytes();
        let known = r.int().expect("flags");
        let mut double = || f64::from_bits(r.long().expect("a point") as u64);
        Self {
            action,
            pos,
            face,
            denied: known & 3,
            point: (known & 4 != 0).then(|| [double(), double(), double()]),
        }
    }
}

// Runs work while a listener answers every click with one flag byte.
fn heard(
    s: &mut TestServer,
    id: i32,
    flags: u8,
    packets: &(dyn Fn(&mut crate::packets::PlayerCtx<'_, '_, '_>) + Sync),
) -> (Vec<Click>, TileOut) {
    let clicks = Arc::new(Mutex::new(Vec::new()));
    let (_, out) = run(
        s,
        id,
        &|| {
            let clicks = clicks.clone();
            fake::answer(PLAYER_INTERACT, move |p| {
                clicks.lock().push(Click::read(p));
                vec![flags]
            });
        },
        &|ctx| {
            packets(ctx);
            fake::forget();
        },
    );
    let clicks = std::mem::take(&mut *clicks.lock());
    (clicks, out)
}

fn on([x, y, z]: [i32; 3], click_y: f32) -> UseItemOn {
    UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face: 1,
        click_x: 0.25,
        click_y,
        click_z: 0.75,
        inside: false,
        world_border: false,
        sequence: 1,
    }
}

fn used(yaw: f32, pitch: f32) -> UseItem {
    UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw,
        pitch,
    }
}

fn count(s: &mut TestServer, id: i32, kind: Kind, name: &str) -> i32 {
    let e = s.game.entities.get(id).expect("a player");
    let p = e.player().expect("a player");
    p.stats
        .get(kind, value_id(kind, name).expect("a statistic"))
}

#[test]
fn listeners_learn_where_a_block_was_clicked() {
    let (mut s, id) = server("click-point");
    hold(&mut s, id, make("minecraft:stick", 1));
    let [x, y, z] = beside(&mut s, id);
    let floor = [x, y - 1, z];
    let (clicks, _) = heard(&mut s, id, 0, &|ctx| send(ctx, &on(floor, 1.0)));
    let at = [f64::from(x) + 0.25, f64::from(y), f64::from(z) + 0.75];
    let want = Click {
        action: 3,
        pos: floor,
        face: 1,
        denied: 0,
        point: Some(at),
    };
    assert_eq!(clicks, [want]);
    // Using the item while looking at a block can't use the block.
    let (clicks, _) = heard(&mut s, id, 0, &|ctx| send(ctx, &used(0.0, 90.0)));
    let c = &clicks[0];
    assert_eq!((c.action, c.face, c.denied), (3, 1, 1));
    assert_eq!(c.point.expect("a point")[1], f64::from(y));
    let (clicks, _) = heard(&mut s, id, 0, &|ctx| send(ctx, &used(0.0, -90.0)));
    let south = magnetite_block::Dir::South.id() as i32;
    let c = &clicks[0];
    assert_eq!((c.action, c.face, c.point), (2, south, None));
}

#[test]
fn a_resting_item_is_denied_before_listeners_decide() {
    let (mut s, id) = server("click-rests");
    hold(&mut s, id, make("minecraft:ender_pearl", 2));
    let [x, y, z] = beside(&mut s, id);
    let (clicks, _) = heard(&mut s, id, 0, &|ctx| {
        send(ctx, &used(0.0, -90.0));
        send(ctx, &on([x, y - 1, z], 1.0));
    });
    let denied: Vec<i32> = clicks.iter().map(|c| c.denied).collect();
    assert_eq!(denied, [0, 2]);
}

#[test]
fn a_boat_asks_about_the_block_and_the_way_it_faces() {
    let (mut s, id) = server("click-boat");
    hold(&mut s, id, make("minecraft:oak_boat", 1));
    let boats = |out: &TileOut| {
        let boat = |e: &&Effect| matches!(e, Effect::Spawn(e) if e.kind.name.ends_with("boat"));
        out.effects.iter().filter(boat).count()
    };
    // Looks down to the east.
    let place = |ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>| send(ctx, &used(-90.0, 35.0));
    let (clicks, out) = heard(&mut s, id, 2, &place);
    let denied: Vec<i32> = clicks.iter().map(|c| c.denied).collect();
    assert_eq!((denied, boats(&out)), (vec![1, 0], 0));
    let (fired, out) = run(&mut s, id, &|| {}, &place);
    let mut a = of(&fired, ids::ENTITY_PLACE).expect("the event");
    a.int();
    a.str();
    for _ in 0..3 {
        a.double();
    }
    let rest: Vec<i32> = std::iter::from_fn(|| a.int()).collect();
    assert_eq!(rest[rest.len() - 2], magnetite_block::Dir::East.id() as i32);
    assert_eq!(boats(&out), 1);
}

#[test]
fn a_block_that_takes_the_click_does_not_use_the_item() {
    let (mut s, id) = server("click-stats");
    let at = beside(&mut s, id);
    let click = |s: &mut TestServer| {
        run(s, id, &|| {}, &|ctx| send(ctx, &on(at, 0.5)));
    };
    put(&mut s, at, "minecraft:crafting_table", &[]);
    hold(&mut s, id, make("minecraft:iron_ingot", 1));
    click(&mut s);
    assert_eq!(count(&mut s, id, Kind::Used, "minecraft:iron_ingot"), 0);
    let table = "minecraft:interact_with_crafting_table";
    assert_eq!(count(&mut s, id, Kind::Custom, table), 1);
    s.game.run_console_capture("clear @a");
    put(&mut s, at, "minecraft:note_block", &[]);
    hold(&mut s, id, ItemStack::empty());
    click(&mut s);
    assert_eq!(
        count(&mut s, id, Kind::Custom, "minecraft:tune_noteblock"),
        1
    );
    put(&mut s, at, "minecraft:composter", &[]);
    hold(&mut s, id, make("minecraft:wheat_seeds", 3));
    click(&mut s);
    assert_eq!(count(&mut s, id, Kind::Used, "minecraft:wheat_seeds"), 1);
    put(&mut s, at, "minecraft:cauldron", &[]);
    hold(&mut s, id, make("minecraft:water_bucket", 1));
    click(&mut s);
    for (kind, name) in [
        (Kind::Used, "minecraft:water_bucket"),
        (Kind::Custom, "minecraft:fill_cauldron"),
    ] {
        assert_eq!(count(&mut s, id, kind, name), 1);
    }
    put(&mut s, at, "minecraft:stone", &[]);
    hold(&mut s, id, make("minecraft:dirt", 3));
    click(&mut s);
    assert_eq!(held(&mut s, id).count, 2);
    assert_eq!(count(&mut s, id, Kind::Used, "minecraft:dirt"), 1);
}

#[test]
fn a_listener_may_let_a_spectator_take_items() {
    use magnetite_protocol::packets::play::ContainerClick;
    use magnetite_protocol::types::HashedStack;
    let (mut s, id) = server("click-spectator");
    s.game.run_console_capture("gamemode spectator @a");
    s.tick();
    hold(&mut s, id, make("minecraft:stone", 5));
    let take = ContainerClick {
        container_id: 0,
        state_id: 0,
        slot: 36,
        button: 0,
        input: 0,
        changed_slots: Vec::new(),
        carried: HashedStack::Empty,
    };
    run(&mut s, id, &|| {}, &|ctx| send(ctx, &take));
    assert_eq!(held(&mut s, id).count, 5, "a spectator only looks");
    run(
        &mut s,
        id,
        &|| fake::answer(INVENTORY_CLICK, |_| vec![0]),
        &|ctx| {
            send(ctx, &take);
            fake::forget();
        },
    );
    assert!(held(&mut s, id).is_empty());
}
