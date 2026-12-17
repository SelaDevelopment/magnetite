// What plugins learn about moves, beds, armor and command lists of players.

use super::*;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{got, hold, server};
use crate::plugin_events::fake;
use magnetite_entity::plugin_hooks::{CANCELLED, fake as hooks, ids};
use magnetite_entity::{Effect, gameevent::GameEvent};
use magnetite_inventory::stack::make;
use magnetite_jvm::Host;
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::packets::play::{Commands, Cooldown, Inbound, SystemChat};
use std::cell::RefCell;
use std::rc::Rc;

/// The cause of a teleport, its worlds and the bits of what stays relative.
type Teleport = (i32, [i32; 2], i32);

fn teleports() -> Rc<RefCell<Vec<Teleport>>> {
    fake::forget();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let kept = seen.clone();
    fake::answer(ev::TELEPORT, move |p| {
        let mut r = WireReader::new(p);
        r.int();
        let cause = r.int().expect("a cause");
        let dims = [(); 2].map(|()| {
            let dim = r.int().expect("a world");
            for _ in 0..5 {
                r.long().expect("a coordinate");
            }
            dim
        });
        let bits = r.int().expect("the bits");
        kept.borrow_mut().push((cause, dims, bits));
        vec![0]
    });
    seen
}

#[test]
fn a_command_teleport_names_the_axes_that_stay_relative() {
    const X: i32 = 1 | 1 << 5;
    const Z: i32 = 1 << 2 | 1 << 7;
    let (mut s, _) = server("rules-teleport");
    let seen = teleports();
    s.game.run_console_capture("tp p0 ~ 70 ~1");
    s.game.run_console_capture("tp p0 1 70 1");
    s.game
        .run_console_capture("execute in the_nether run tp p0 ~ 70 ~");
    let cause = crate::plugin_events::cause::COMMAND;
    let nether = i32::from(crate::dimension::NETHER);
    assert_eq!(
        seen.take(),
        [
            (cause, [0, 0], X | Z),
            (cause, [0, 0], 0),
            (cause, [0, nether], (X | Z) & !7),
        ]
    );
    fake::forget();
}

#[test]
fn another_world_brings_a_new_command_list() {
    let (mut s, _) = server("rules-list");
    s.game
        .run_console_capture("execute in the_nether run tp p0 0 70 0");
    s.tick();
    assert!(!got::<Commands>(&mut s).is_empty());
    s.tick();
    assert!(got::<Commands>(&mut s).is_empty());
}

#[test]
fn a_command_list_java_finishes_later_still_arrives() {
    let (mut s, id) = server("rules-later");
    let host = s.game.host.clone();
    host.command_lists.lock().push((id, vec!["later".into()]));
    s.tick();
    let trees = got::<Commands>(&mut s);
    assert_eq!(trees.len(), 1);
    assert!(format!("{trees:?}").contains("later"));
    assert!(host.command_lists.lock().is_empty());
}

#[test]
fn the_dead_may_not_chat_or_run_commands() {
    let (mut s, id) = server("rules-dead");
    let say = |s: &mut TestServer| {
        let inbound = &s.game.views[&id].link.inbound;
        inbound.push(Inbound::ChatCommand("seed".into()));
        s.tick();
        let refused = |c: &SystemChat| format!("{c:?}").contains("chat.disabled.options");
        got::<SystemChat>(s).iter().any(refused)
    };
    assert!(!say(&mut s));
    s.game
        .run_console_capture("gamerule immediate_respawn false");
    s.game.run_console_capture("kill p0");
    assert!(!say(&mut s), "the body still falls");
    for _ in 0..20 {
        s.tick();
    }
    assert!(say(&mut s));
}

#[test]
fn a_listener_may_keep_a_shield_ready() {
    let (mut s, id) = server("rules-shield");
    hold(&mut s, id, make("minecraft:shield", 1));
    let disable = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(id).expect("a player");
        crate::interact::disable_shield(e, 5, 100, &mut Vec::new());
        got::<Cooldown>(s).len()
    };
    hooks::listen();
    hooks::fired();
    hooks::answer(ids::COOLDOWN, vec![CANCELLED]);
    assert_eq!(disable(&mut s), 0);
    hooks::clear_answers();
    assert_eq!(disable(&mut s), 1);
    let asked = hooks::fired();
    assert_eq!(asked.iter().filter(|f| f.0 == ids::COOLDOWN).count(), 2);
}

#[test]
fn only_armor_a_player_changes_makes_a_game_event() {
    let (mut s, id) = server("rules-armor");
    let wear = |s: &mut TestServer, slot: usize, item: &str| {
        let e = s.game.entities.get_mut(id).expect("a player");
        let slots = &mut e.player_mut().expect("a player").inventory.slots;
        slots[slot] = if item.is_empty() {
            ItemStack::empty()
        } else {
            make(item, 1)
        };
        changes(s, id)
    };
    assert_eq!(wear(&mut s, 40, "minecraft:shield"), []);
    assert_eq!(
        wear(&mut s, 39, "minecraft:iron_helmet"),
        [GameEvent::Equip]
    );
    assert_eq!(wear(&mut s, 39, ""), [GameEvent::Unequip]);
    assert_eq!(wear(&mut s, 36, "minecraft:iron_boots"), [GameEvent::Equip]);
    s.game.run_console_capture("clear p0");
    assert_eq!(changes(&mut s, id), []);
}

// The equip events of one look at the armor.
fn changes(s: &mut TestServer, id: i32) -> Vec<GameEvent> {
    let e = s.game.entities.get_mut(id).expect("a player");
    let mut fx = Vec::new();
    crate::gameevents::equip_events(e, &mut fx);
    let event = |e: Effect| match e {
        Effect::GameEvent(g) => Some(g.event),
        _ => None,
    };
    fx.into_iter().filter_map(event).collect()
}

#[test]
fn listeners_see_where_a_player_is_right_now() {
    let (mut s, id) = server("rules-where");
    s.tick();
    let e = s.game.entities.get_mut(id).expect("a player");
    e.pos.x += 3.0;
    let x = e.pos.x;
    crate::world_access::bind(&s.game);
    let seen = s.game.host.player_location(id).expect("a place");
    crate::world_access::unbind();
    assert_eq!(seen[0], x);
}

#[test]
fn clear_also_takes_the_crafting_grid() {
    let (mut s, id) = server("rules-clear");
    let grid = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(id).expect("a player");
        crate::containers::own_grid(e).expect("a grid").clone()
    };
    let e = s.game.entities.get_mut(id).expect("a player");
    let menu = crate::containers::own_grid(e).expect("a grid");
    menu.put(1, make("minecraft:oak_log", 2));
    menu.carried = make("minecraft:stick", 3);
    s.game.run_console_capture("clear p0 oak_log 1");
    assert_eq!(grid(&mut s).get(1).count, 1);
    s.game.run_console_capture("clear p0");
    let left = grid(&mut s);
    assert!(left.get(1).is_empty() && left.carried.is_empty());
}

#[test]
fn recipes_tell_whether_they_show_a_notice() {
    let (mut s, _) = server("rules-recipes");
    s.game.run_console_capture("recipe take p0 *");
    let asked = Rc::new(RefCell::new(Vec::new()));
    let kept = asked.clone();
    fake::answer(ev::RECIPE_DISCOVER, move |p| {
        let mut r = WireReader::new(p);
        r.int();
        let name = r.str().expect("a recipe").to_owned();
        kept.borrow_mut().push((name, r.int()));
        vec![0]
    });
    s.game.run_console_capture("recipe give p0 crafting_table");
    s.game.run_console_capture("recipe give p0 stick");
    fake::forget();
    let want = [("crafting_table", 0), ("stick", 1)];
    let want = want.map(|(name, n)| (format!("minecraft:{name}"), Some(n)));
    assert_eq!(asked.take(), want);
}
