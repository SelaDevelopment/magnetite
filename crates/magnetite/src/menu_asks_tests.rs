// Plugin events of menus on a running game.

use super::*;
use crate::containers;
use crate::entities::TileOut;
use crate::game::test_server::{TestServer, on_tile};
use crate::packets::{PlayerCtx, route};
use magnetite_block::{Level, flags};
use magnetite_entity::plugin_hooks::{Answer, CANCELLED, fake};
use magnetite_entity::{Effect, Entity};
use magnetite_inventory::stack::{item_name, make};
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::{
    ContainerButtonClick, OpenScreen, PlaceRecipe, SetActionBarText, SetCreativeModeSlot, UseItemOn,
};
use magnetite_protocol::types::{
    BlockPos, ComponentValue, Filterable, Holder, TypedComponent, UntrustedItemStack,
};
use magnetite_protocol::{Decode, Packet, read_varint};
use magnetite_world::BlockEntity;
use parking_lot::Mutex;

pub(crate) type Fired = Vec<(u16, Vec<u8>)>;

pub(crate) fn server(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.game.run_console_capture("gamemode survival @a");
    s.drain();
    let id = *s.game.views.keys().next().expect("a player");
    let e = s.game.entities.get_mut(id).expect("a player");
    e.player_mut().expect("a player").awaiting_teleport = None;
    (s, id)
}

// Runs work of the player while plugins answer. Returns the events and what the work left behind.
pub(crate) fn run(
    s: &mut TestServer,
    id: i32,
    answers: &(dyn Fn() + Sync),
    work: &(dyn Fn(&mut PlayerCtx<'_, '_, '_>) + Sync),
) -> (Fired, TileOut) {
    let done = Mutex::new(None);
    on_tile(s, id, &|lease, shared| {
        fake::listen();
        fake::fired();
        answers();
        let mut out = TileOut::new(2, lease.tile());
        // Safe because the test runs this one tile alone.
        let player = unsafe { shared.entities.get_unchecked(id) }.expect("a player");
        work(&mut PlayerCtx {
            lease,
            shared,
            id,
            player,
            out: &mut out,
        });
        fake::clear_answers();
        *done.lock() = Some((fake::fired(), out));
    });
    done.into_inner().expect("the tile ran")
}

pub(crate) fn send(ctx: &mut PlayerCtx<'_, '_, '_>, p: &impl Packet) {
    let bytes = p.to_bytes();
    let mut r = bytes.as_slice();
    let id = read_varint(&mut r).expect("a packet id");
    route(ctx, id, r);
}

pub(crate) fn got<P: Packet + Decode>(s: &mut TestServer) -> Vec<P> {
    let read = |p: std::sync::Arc<Vec<u8>>| {
        let mut r = p.as_slice();
        let id = read_varint(&mut r).ok()?;
        (id == P::ID).then(|| P::decode(&mut r).ok())?
    };
    s.packets(0).into_iter().filter_map(read).collect()
}

// The payload of one event after the world.
pub(crate) fn of(fired: &Fired, kind: u16) -> Option<Answer> {
    let (_, payload) = fired.iter().find(|f| f.0 == kind)?;
    Some(fake::read(payload))
}

pub(crate) fn put(s: &mut TestServer, at: [i32; 3], name: &str, data: &[(&str, Tag)]) {
    let state = magnetite_data::blocks::default_state(name).expect("a block");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, flags::ALL);
    });
    if let Some(chunk) = s
        .game
        .chunks
        .get_mut(&magnetite_world::ChunkPos::new(at[0] >> 4, at[2] >> 4))
    {
        let mut be = BlockEntity::new(name);
        for (key, value) in data {
            be.data.insert((*key).into(), value.clone());
        }
        chunk.inner_mut().set_block_entity(at[0], at[1], at[2], be);
    }
}

// A free place next to the player.
pub(crate) fn beside(s: &mut TestServer, id: i32) -> [i32; 3] {
    let p = s.game.entities.get(id).expect("a player").pos;
    [
        p.x.floor() as i32 + 1,
        p.y.floor() as i32,
        p.z.floor() as i32,
    ]
}

pub(crate) fn hold(s: &mut TestServer, id: i32, item: ItemStack) {
    let e = s.game.entities.get_mut(id).expect("a player");
    let p = e.player_mut().expect("a player");
    let slot = p.inventory.selected;
    p.inventory.slots[slot] = item;
}

pub(crate) fn held(s: &mut TestServer, id: i32) -> ItemStack {
    let p = s
        .game
        .entities
        .get(id)
        .and_then(Entity::player)
        .expect("a player");
    p.inventory.slots[p.inventory.selected].clone()
}

fn drops(out: &TileOut) -> Vec<(&'static str, i32)> {
    let item = |e: &Effect| match e {
        Effect::Spawn(e) => e.item().map(|d| (item_name(d.stack.item), d.stack.count)),
        _ => None,
    };
    out.effects.iter().filter_map(item).collect()
}

#[test]
fn plugins_decide_about_locked_containers() {
    let (mut s, id) = server("ask-lock");
    let at = beside(&mut s, id);
    let mut lock = magnetite_nbt::Compound::new();
    lock.insert("items".into(), Tag::String("minecraft:stick".into()));
    put(
        &mut s,
        at,
        "minecraft:chest",
        &[("lock", Tag::Compound(lock))],
    );
    let open = |ctx: &mut PlayerCtx<'_, '_, '_>| containers::open_block(ctx, at);
    let (fired, _) = run(&mut s, id, &|| {}, &open);
    let mut a = of(&fired, ids::LOCK_CHECK).expect("the event");
    assert_eq!(a.int(), Some(id));
    assert!(got::<OpenScreen>(&mut s).is_empty(), "the lock holds");
    let says = |result: i32, key: &'static str, text: &'static str| {
        move || {
            fake::answer_with(ids::LOCK_CHECK, 0, |p| {
                let key = if key.is_empty() {
                    ItemStack::empty()
                } else {
                    make(key, 1)
                };
                p.int(result).int(i32::from(!key.is_empty())).item(&key);
                p.str(text).str("").double(1.0).double(1.0);
            });
        }
    };
    run(&mut s, id, &says(0, "", "{\"text\":\"No\"}"), &open);
    let shown = got::<SetActionBarText>(&mut s);
    assert_eq!(shown[0].text, Component::text("No"));
    run(&mut s, id, &says(0, "minecraft:stick", ""), &open);
    assert_eq!(got::<OpenScreen>(&mut s).len(), 1, "a key of a plugin");
    run(&mut s, id, &says(1, "", ""), &open);
    assert_eq!(got::<OpenScreen>(&mut s).len(), 1);
    put(&mut s, at, "minecraft:chest", &[]);
    run(&mut s, id, &says(2, "", ""), &open);
    assert!(got::<OpenScreen>(&mut s).is_empty());
    run(&mut s, id, &|| {}, &open);
    assert_eq!(got::<OpenScreen>(&mut s).len(), 1);
}

fn book(pages: usize) -> ItemStack {
    let page = |i| Filterable {
        raw: format!("page {i}"),
        filtered: None,
    };
    let mut book = make("minecraft:writable_book", 1);
    let pages = ComponentValue::WritableBook((0..pages).map(page).collect());
    magnetite_inventory::stack::set_component(&mut book, "writable_book_content", pages);
    book
}

#[test]
fn plugins_follow_lectern_buttons() {
    let (mut s, id) = server("ask-lectern");
    let at = beside(&mut s, id);
    let item = Tag::Compound(magnetite_entity::item_to_nbt(&book(5)));
    put(&mut s, at, "minecraft:lectern", &[("Book", item)]);
    run(&mut s, id, &|| {}, &|ctx| containers::open_block(ctx, at));
    let window = got::<OpenScreen>(&mut s)
        .pop()
        .expect("a menu")
        .container_id;
    let press = |button_id: i32| {
        move |ctx: &mut PlayerCtx<'_, '_, '_>| {
            let p = ContainerButtonClick {
                container_id: window,
                button_id,
            };
            send(ctx, &p);
        }
    };
    let page = |s: &mut TestServer| {
        s.game.with_level(|l| {
            let be = l.block_entity(at).expect("a lectern");
            let page = be.data.get("Page").and_then(Tag::as_i64).unwrap_or(0);
            (page, be.data.contains_key("Book"))
        })
    };
    let (fired, _) = run(&mut s, id, &|| {}, &press(2));
    let mut a = of(&fired, ids::LECTERN_PAGE).expect("the event");
    assert_eq!((a.int(), a.int(), a.int()), (Some(id), Some(123), Some(1)));
    assert_eq!(
        a.item().map(|s| item_name(s.item)),
        Some("minecraft:writable_book")
    );
    assert_eq!([a.int(), a.int(), a.int()], at.map(Some));
    assert_eq!((a.int(), a.int()), (Some(0), Some(1)));
    assert_eq!(page(&mut s), (1, true));
    let far = || {
        fake::answer_with(ids::LECTERN_PAGE, 0, |p| {
            p.int(4);
        });
    };
    run(&mut s, id, &far, &press(2));
    assert_eq!(page(&mut s), (4, true));
    let stay = || {
        fake::answer(ids::LECTERN_PAGE, vec![CANCELLED]);
        fake::answer(ids::LECTERN_TAKE, vec![CANCELLED]);
    };
    run(&mut s, id, &stay, &|ctx| {
        press(1)(ctx);
        press(3)(ctx);
    });
    assert_eq!(page(&mut s), (4, true));
    run(&mut s, id, &|| {}, &press(3));
    assert!(!page(&mut s).1);
}

#[test]
fn plugins_change_what_creative_players_take() {
    let (mut s, id) = server("ask-creative");
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    let take = |slot: i16| {
        move |ctx: &mut PlayerCtx<'_, '_, '_>| {
            let p = SetCreativeModeSlot {
                slot,
                item: UntrustedItemStack(make("minecraft:stone", 3)),
            };
            send(ctx, &p);
        }
    };
    let (fired, _) = run(&mut s, id, &|| {}, &take(36));
    let mut a = of(&fired, ids::CREATIVE_SLOT).expect("the event");
    assert_eq!((a.int(), a.int(), a.int()), (Some(id), Some(0), Some(5)));
    for _ in 0..5 {
        a.item();
    }
    assert_eq!(a.int(), Some(36));
    assert_eq!(held(&mut s, id), make("minecraft:stone", 3));
    let other = || {
        fake::answer_with(ids::CREATIVE_SLOT, 0, |p| {
            p.item(&make("minecraft:dirt", 1)).int(0);
        });
    };
    let (_, out) = run(&mut s, id, &other, &|ctx| {
        take(36)(ctx);
        take(-999)(ctx);
    });
    assert_eq!(
        held(&mut s, id),
        make("minecraft:stone", 3),
        "nothing changed"
    );
    assert_eq!(drops(&out), [("minecraft:dirt", 1)]);
    run(&mut s, id, &other, &take(37));
    run(
        &mut s,
        id,
        &|| fake::answer(ids::CREATIVE_SLOT, vec![CANCELLED]),
        &take(38),
    );
    let p = s
        .game
        .entities
        .get(id)
        .and_then(Entity::player)
        .expect("a player");
    assert_eq!(p.inventory.slots[1], make("minecraft:dirt", 1));
    assert!(p.inventory.slots[2].is_empty());
}

#[test]
fn creative_items_keep_only_what_registries_know() {
    let (mut s, id) = server("creative-unknown");
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    let mut item = make("minecraft:stone", 3);
    let unknown = ComponentValue::Instrument(Holder::Reference(1_000_000));
    let part = TypedComponent::named("minecraft:instrument", unknown);
    item.components.added.push(part);
    run(&mut s, id, &|| {}, &|ctx| {
        let p = SetCreativeModeSlot {
            slot: 36,
            item: UntrustedItemStack(item.clone()),
        };
        send(ctx, &p);
    });
    assert_eq!(held(&mut s, id), make("minecraft:stone", 3));
}

#[test]
fn thrown_creative_items_have_a_limit() {
    let (mut s, id) = server("creative-limit");
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    let (_, out) = run(&mut s, id, &|| {}, &|ctx| {
        for _ in 0..100 {
            let p = SetCreativeModeSlot {
                slot: -999,
                item: UntrustedItemStack(make("minecraft:stone", 1)),
            };
            send(ctx, &p);
        }
    });
    assert_eq!(drops(&out).len(), 74);
}

#[test]
fn plugins_change_recipe_book_clicks() {
    let (mut s, id) = server("ask-recipe");
    s.game.run_console_capture("recipe give @a *");
    hold(&mut s, id, make("minecraft:oak_planks", 64));
    let recipe = |key: &str| inv::recipes().get(key).expect("a recipe").display_id;
    let sticks = recipe("minecraft:stick");
    let click = |ctx: &mut PlayerCtx<'_, '_, '_>| {
        let p = PlaceRecipe {
            container_id: 0,
            recipe: sticks,
            use_max_items: false,
        };
        send(ctx, &p);
    };
    let grid = |s: &mut TestServer| {
        let p = s
            .game
            .entities
            .get(id)
            .and_then(Entity::player)
            .expect("a player");
        (0..4)
            .map(|i| containers::craft_slot(p, i).count)
            .collect::<Vec<_>>()
    };
    let stop = || fake::answer(ids::RECIPE_CLICK, vec![CANCELLED]);
    let (fired, _) = run(&mut s, id, &stop, &click);
    let mut a = of(&fired, ids::RECIPE_CLICK).expect("the event");
    assert_eq!(a.int(), Some(id));
    assert_eq!(a.str().as_deref(), Some("minecraft:stick"));
    assert_eq!(grid(&mut s), [0; 4]);
    run(&mut s, id, &|| {}, &click);
    assert_eq!(grid(&mut s), [1, 0, 1, 0]);
    let table = || {
        fake::answer_with(ids::RECIPE_CLICK, 0, |p| {
            p.str("minecraft:crafting_table").int(1);
        });
    };
    run(&mut s, id, &table, &click);
    assert_eq!(grid(&mut s), [16; 4]);
}

#[test]
fn plugins_hear_of_changed_inventory_slots_once() {
    let (mut s, id) = server("ask-slots");
    let tick = |ctx: &mut PlayerCtx<'_, '_, '_>| containers::tick_player(ctx);
    let both = |ctx: &mut PlayerCtx<'_, '_, '_>| {
        tick(ctx);
        fake::fired();
        let p = ctx.player.player_mut().expect("a player");
        p.inventory.slots[0] = make("minecraft:stone", 2);
        p.inventory.slots[39] = make("minecraft:iron_helmet", 1);
        tick(ctx);
        tick(ctx);
    };
    let (fired, _) = run(&mut s, id, &|| {}, &both);
    let seen: Vec<_> = fired
        .iter()
        .filter(|f| f.0 == ids::SLOT_CHANGE)
        .map(|(_, payload)| {
            let mut a = fake::read(payload);
            let (_, slot) = (a.int(), a.int());
            let count = |s: Option<ItemStack>| s.map_or(0, |s| s.count);
            (slot, count(a.item()), count(a.item()))
        })
        .collect();
    assert_eq!(seen, [(Some(36), 0, 2), (Some(5), 0, 1)]);
}

#[test]
fn plugins_refuse_placed_entities() {
    let (mut s, id) = server("ask-place");
    hold(&mut s, id, make("minecraft:armor_stand", 2));
    let [x, y, z] = beside(&mut s, id);
    let place = |ctx: &mut PlayerCtx<'_, '_, '_>| {
        let p = UseItemOn {
            hand: 0,
            pos: BlockPos { x, y: y - 1, z },
            face: 1,
            click_x: 0.5,
            click_y: 1.0,
            click_z: 0.5,
            inside: false,
            world_border: false,
            sequence: 1,
        };
        send(ctx, &p);
    };
    let stop = || fake::answer(ids::ENTITY_PLACE, vec![CANCELLED]);
    let stands = |out: &TileOut| {
        let stand =
            |e: &&Effect| matches!(e, Effect::Spawn(e) if e.kind.name == "minecraft:armor_stand");
        out.effects.iter().filter(stand).count()
    };
    let (fired, out) = run(&mut s, id, &stop, &place);
    let mut a = of(&fired, ids::ENTITY_PLACE).expect("the event");
    a.int();
    let kind = a.str();
    assert_eq!(kind.as_deref(), Some("minecraft:armor_stand"));
    assert_eq!((stands(&out), held(&mut s, id).count), (0, 2));
    let (_, out) = run(&mut s, id, &|| {}, &place);
    assert_eq!((stands(&out), held(&mut s, id).count), (1, 1));
}

#[test]
fn bundles_pour_out_while_they_are_used() {
    use magnetite_protocol::packets::play::{EntityHand, Inbound, UseItem};
    let (mut s, id) = server("bundle-use");
    let mut bundle = make("minecraft:bundle", 1);
    let mut inside = inv::Bundle::open(&bundle).expect("a bundle");
    for name in ["minecraft:stone", "minecraft:dirt", "minecraft:sand"] {
        inside.insert(&mut make(name, 2));
    }
    inside.close(&mut bundle);
    hold(&mut s, id, bundle);
    let bytes = UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 0.0,
    }
    .to_bytes();
    let mut r = bytes.as_slice();
    let packet = read_varint(&mut r).expect("a packet id");
    let inbound = &s.game.views[&id].link.inbound;
    inbound.push(Inbound::Other(packet, r.to_vec()));
    let left = |s: &mut TestServer| inv::Bundle::open(&held(s, id)).map(|b| b.items.len());
    s.tick();
    assert_eq!(left(&mut s), Some(2), "the first stack falls at once");
    for _ in 0..11 {
        s.tick();
    }
    assert_eq!(left(&mut s), Some(2), "the next one takes a moment");
    for _ in 0..3 {
        s.tick();
    }
    assert_eq!(left(&mut s), Some(0));
}
