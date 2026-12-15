// Players who are dead or still loading the world.

use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::{Inbound, MovePlayer};

fn joined(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.tick();
    s.game.run_console_capture("gamemode survival @a");
    let id = *s.game.views.keys().next().expect("the player");
    (s, id)
}

fn loading(s: &mut TestServer, id: i32, ticks: u8) {
    let e = s.game.entities.get_mut(id).expect("the player");
    e.player_mut().expect("a player").loading = ticks;
}

// Whether the server ignores block clicks and menu clicks of the player.
fn dropped(s: &mut TestServer, id: i32) -> (bool, bool) {
    use magnetite_data::packets::play::serverbound as sb;
    let e = s.game.entities.get(id).expect("the player");
    (
        crate::packets::dropped(e, sb::USE_ITEM_ON),
        crate::packets::dropped(e, sb::CONTAINER_CLICK),
    )
}

// Steps one block east and tells how far the player got.
fn step(s: &mut TestServer, id: i32) -> f64 {
    let e = s.game.entities.get_mut(id).expect("the player");
    e.player_mut().expect("a player").awaiting_teleport = None;
    let from = e.pos.to_array();
    let to = Inbound::Move(MovePlayer {
        pos: Some([from[0] + 1.0, from[1], from[2]]),
        rot: None,
        on_ground: true,
        horizontal_collision: false,
    });
    s.game.views[&id].link.inbound.push(to);
    s.tick();
    s.game.entities.get(id).expect("the player").pos.x - from[0]
}

#[test]
fn actions_count_only_from_living_players_who_see_the_world() {
    let (mut s, id) = joined("ready");
    loading(&mut s, id, 10);
    assert_eq!(dropped(&mut s, id), (true, false));
    assert_eq!(step(&mut s, id), 0.0);
    loading(&mut s, id, 0);
    assert_eq!(dropped(&mut s, id), (false, false));
    assert_eq!(step(&mut s, id), 1.0);
    s.game
        .run_console_capture("gamerule immediate_respawn false");
    s.game.run_console_capture("kill p0");
    s.tick();
    assert_eq!(dropped(&mut s, id), (true, true));
    assert_eq!(step(&mut s, id), 0.0, "the dead do not walk");
}

#[test]
fn commands_find_players_on_the_death_screen_by_name() {
    let (mut s, _) = joined("dead-target");
    s.game
        .run_console_capture("gamerule immediate_respawn false");
    s.game.run_console_capture("kill p0");
    s.tick();
    let mut run = |line: &str| s.game.run_console_capture(line).1;
    let none = "No entity was found";
    assert!(!run("gamemode creative p0").contains(none));
    assert!(!run("data get entity p0 Health").contains(none));
    assert!(!run("execute as @a run say hi").contains(none));
    assert!(run("data get entity @e[type=player,limit=1] Health").contains(none));
}
