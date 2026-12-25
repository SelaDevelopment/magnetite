// What plugins learn about moves, beds, armor and command lists of players.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{got, hold, server};
use magnetite_entity::plugin_hooks::{CANCELLED, fake as hooks, ids};
use magnetite_inventory::stack::make;
use magnetite_jvm::Host;
use magnetite_protocol::packets::play::{Commands, Cooldown, Inbound, SystemChat};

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
