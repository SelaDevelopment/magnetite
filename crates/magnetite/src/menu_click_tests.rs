// Clicks and packets the server answers without doing them.

use super::*;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, got, held, hold, put, run, send, server};
use magnetite_inventory::stack::make;
use magnetite_protocol::packets::play as p;
use magnetite_protocol::types::HashedStack;

// A shift click on a slot.
fn quick(container_id: i32, slot: i16) -> p::ContainerClick {
    p::ContainerClick {
        container_id,
        state_id: 0,
        slot,
        button: 0,
        input: 1,
        changed_slots: Vec::new(),
        carried: HashedStack::Empty,
    }
}

// A player with an open chest and dirt in the hand.
fn at_a_chest(name: &str) -> (TestServer, i32, i32) {
    let (mut s, id) = server(name);
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:chest", &[]);
    hold(&mut s, id, make("minecraft:dirt", 5));
    run(&mut s, id, &|| (), &|ctx| open_block(ctx, at));
    let window = got::<p::OpenScreen>(&mut s).pop().expect("a menu");
    (s, id, window.container_id)
}

// The slot of the first hotbar slot behind the rows of a chest.
const HOTBAR: i16 = 27 + 27;

#[test]
fn clicks_for_a_menu_that_is_not_open_do_nothing() {
    let (mut s, id, window) = at_a_chest("click-other");
    run(&mut s, id, &|| (), &|ctx| {
        send(ctx, &quick(0, 36));
        send(ctx, &quick(window + 1, HOTBAR));
    });
    assert_eq!(held(&mut s, id).count, 5);
    run(&mut s, id, &|| (), &|ctx| send(ctx, &quick(window, HOTBAR)));
    assert!(held(&mut s, id).is_empty(), "the open menu takes it");
}

#[test]
fn items_of_a_broken_block_cannot_be_taken_from_its_menu() {
    let (mut s, id) = server("click-broken");
    let at = beside(&mut s, id);
    let coal = magnetite_nbt::compound! {
        "Slot" => 1i8,
        "id" => "minecraft:coal",
        "count" => 7i32,
    };
    let items = Tag::List(vec![Tag::Compound(coal)]);
    put(&mut s, at, "minecraft:furnace", &[("Items", items)]);
    hold(&mut s, id, ItemStack::empty());
    run(&mut s, id, &|| (), &|ctx| open_block(ctx, at));
    let window = got::<p::OpenScreen>(&mut s).pop().expect("a menu");
    let own = &s
        .game
        .entities
        .get(id)
        .and_then(|e| e.player())
        .expect("a player")
        .menus;
    let own = &own.open.as_ref().expect("a menu").menu.own;
    assert_eq!(own[1].count, 7);
    run(&mut s, id, &|| (), &|ctx| {
        with_level(ctx, |l| {
            magnetite_block::set_block(l, at, 0, magnetite_block::flags::ALL);
            assert!(l.block_entity(at).is_none());
        });
        (0..3).for_each(|slot| send(ctx, &quick(window.container_id, slot)));
        let p = ctx.player.player().expect("a player");
        assert!(p.inventory.slots.iter().all(ItemStack::is_empty));
    });
}

#[test]
fn an_open_ender_chest_is_saved_with_its_items() {
    let (mut s, id) = server("click-ender");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:ender_chest", &[]);
    hold(&mut s, id, make("minecraft:dirt", 5));
    run(&mut s, id, &|| (), &|ctx| open_block(ctx, at));
    let window = got::<p::OpenScreen>(&mut s).pop().expect("a menu");
    run(&mut s, id, &|| (), &|ctx| {
        send(ctx, &quick(window.container_id, HOTBAR))
    });
    assert!(held(&mut s, id).is_empty());
    let e = s.game.entities.get_mut(id).expect("a player");
    let mut tag = Compound::new();
    save(e, &mut tag);
    let count = |t: &Compound| match t.get("EnderItems") {
        Some(Tag::List(l)) => l.len(),
        _ => 0,
    };
    assert_eq!(count(&tag), 1, "saved while open");
    release_viewers(e);
    let mut tag = Compound::new();
    save(e, &mut tag);
    assert_eq!(count(&tag), 1, "saved after leaving");
}

#[test]
fn clicks_on_slots_a_menu_lacks_are_not_answered() {
    let (mut s, id, window) = at_a_chest("click-nowhere");
    run(&mut s, id, &|| (), &|ctx| send(ctx, &quick(window, 400)));
    assert_eq!(got::<p::ContainerSetContent>(&mut s).len(), 0);
}

#[test]
fn spectators_that_drag_get_the_whole_menu_again() {
    let (mut s, id, window) = at_a_chest("click-watch");
    s.game.run_console_capture("gamemode spectator @a");
    s.tick();
    s.drain();
    run(&mut s, id, &|| (), &|ctx| {
        let drag = p::ContainerClick {
            input: DRAG,
            ..quick(window, HOTBAR)
        };
        send(ctx, &drag);
    });
    let sent = got::<p::ContainerSetContent>(&mut s);
    assert_eq!(sent.len(), 1);
    assert_eq!(held(&mut s, id).count, 5);
}

#[test]
fn the_dead_and_the_sleeping_do_nothing_in_menus() {
    let (mut s, id, _) = at_a_chest("click-still");
    let ignored = |s: &TestServer| {
        let e = s.game.ent(id).expect("a player");
        [
            sb::CONTAINER_CLICK,
            sb::CONTAINER_CLOSE,
            sb::CONTAINER_BUTTON_CLICK,
            sb::SIGN_UPDATE,
            sb::USE_ITEM,
        ]
        .map(|packet| crate::packets::dropped(e, packet))
    };
    assert_eq!(ignored(&s), [false; 5]);
    let sleep = |s: &mut TestServer, bed| {
        let e = s.game.entities.get_mut(id).expect("a player");
        e.player_mut().expect("a player").survival.sleeping = bed;
    };
    sleep(&mut s, Some([0, 0, 0]));
    assert_eq!(ignored(&s), [true; 5]);
    sleep(&mut s, None);
    s.game.entities.get_mut(id).expect("a player").dead = true;
    assert_eq!(ignored(&s), [true; 5]);
}

#[test]
fn recipes_stay_marked_until_the_player_looks_at_them() {
    let (mut s, id) = server("recipe-marks");
    let name = "minecraft:stick".to_owned();
    let e = s.game.entities.get_mut(id).expect("a player");
    let known = recipe_book(e).known;
    set_recipes(e, false, &known);
    assert_eq!(set_recipes(e, true, std::slice::from_ref(&name)), 1);
    assert_eq!(recipe_book(e).fresh, [name.as_str()]);
    let mut tag = Compound::new();
    save(e, &mut tag);
    let Some(Tag::Compound(book)) = tag.get("recipeBook") else {
        panic!("a recipe book");
    };
    let marked = Tag::List(vec![Tag::String(name.clone())]);
    assert_eq!(book.get("toBeDisplayed"), Some(&marked));
    let recipe = inv::recipes().get(&name).expect("a recipe").display_id;
    run(&mut s, id, &|| (), &|ctx| {
        send(ctx, &p::RecipeBookSeenRecipe { recipe });
    });
    let e = s.game.entities.get_mut(id).expect("a player");
    let now = recipe_book(e);
    assert!(now.fresh.is_empty() && now.known == [name.as_str()]);
    // Saved marks come back.
    load(e, &tag);
    assert_eq!(recipe_book(e).fresh, [name.as_str()]);
}

// Whether a menu still takes the held stack after a block next to the player became another one.
fn takes_after(name: &str, half: bool, next: &'static str) -> bool {
    let (mut s, id) = server(name);
    let at = beside(&mut s, id);
    let other = magnetite_block::offset(at, Dir::East);
    if half {
        for (pos, part) in [(at, "left"), (other, "right")] {
            put(&mut s, pos, "minecraft:chest", &[]);
            let state = bs::with(bs::default_of("minecraft:chest"), "type", part);
            s.game.with_level(|l| {
                magnetite_block::set_block(l, pos, state, flags::KNOWN_SHAPE);
            });
        }
    } else {
        put(&mut s, at, "minecraft:chest", &[]);
    }
    hold(&mut s, id, make("minecraft:shulker_box", 1));
    run(&mut s, id, &|| (), &|ctx| open_block(ctx, at));
    let window = got::<p::OpenScreen>(&mut s).pop().expect("a menu");
    let gone = if half { other } else { at };
    let hotbar = if half { HOTBAR + 27 } else { HOTBAR };
    run(&mut s, id, &|| (), &|ctx| {
        with_level(ctx, |l| {
            magnetite_block::set_block(l, gone, 0, flags::ALL);
            if !next.is_empty() {
                magnetite_block::set_block(l, gone, bs::default_of(next), flags::ALL);
                l.set_block_entity(gone, magnetite_world::BlockEntity::new(next));
            }
        });
        send(ctx, &quick(window.container_id, hotbar));
    });
    held(&mut s, id).is_empty()
}

#[test]
fn a_menu_ends_with_the_block_entities_it_opened() {
    assert!(takes_after("ends-same", false, "minecraft:chest"));
    assert!(!takes_after("ends-box", false, "minecraft:shulker_box"));
    assert!(!takes_after("ends-hopper", false, "minecraft:hopper"));
    assert!(!takes_after("ends-half", true, ""));
    assert!(!takes_after("ends-other-half", true, "minecraft:barrel"));
}

#[test]
fn a_refused_chest_keeps_its_lid_shut() {
    use crate::plugin_events::fake as answers;
    let (mut s, id) = server("click-refused");
    let at = beside(&mut s, id).map(|c| c + 2);
    put(&mut s, at, "minecraft:chest", &[]);
    let open = |s: &mut TestServer, refused: bool| {
        run(s, id, &|| (), &|ctx| {
            if refused {
                answers::answer(magnetite_jvm::events::INVENTORY_OPEN, |_| vec![1]);
            }
            open_block(ctx, at);
            answers::forget();
        });
        let shown = got::<p::OpenScreen>(s).len();
        (shown, viewer_count("minecraft:overworld", at))
    };
    assert_eq!(open(&mut s, true), (0, 0));
    assert_eq!(open(&mut s, false), (1, 1));
    // The new menu takes the place of the open one.
    assert_eq!(open(&mut s, false), (1, 1));
    run(&mut s, id, &|| (), &|ctx| close_open(ctx, true, 0));
    assert_eq!(viewer_count("minecraft:overworld", at), 0);
}
