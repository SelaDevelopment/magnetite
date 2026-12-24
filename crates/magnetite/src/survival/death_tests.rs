// In process checks of players who leave while they are dead.

use crate::game::test_server::TestServer;
use magnetite_command::GameMode;
use magnetite_protocol::packets::play::{ClientCommand, ClientCommandKind, Inbound, SetHealth};
use magnetite_protocol::{Decode, Packet};

fn run(s: &mut TestServer, line: &str) {
    let (_, said) = s.game.run_console_capture(line);
    assert!(!said.contains("<--"), "{line}: {said}");
}

// Joins player zero and returns its entity id.
fn join(s: &mut TestServer) -> i32 {
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    *s.game.views.keys().next().expect("a player")
}

// Joins, dies with thirty levels, leaves and joins again.
fn back_from_the_dead(s: &mut TestServer) -> i32 {
    let id = join(s);
    run(s, "gamemode survival @a");
    run(s, "xp set @a 30 levels");
    run(s, "effect give @a speed 100");
    run(s, "kill @a");
    s.tick();
    assert!(s.game.ent(id).expect("a player").dead);
    s.game.quit(id);
    let id = join(s);
    let e = s.game.ent(id).expect("a player");
    assert!(e.dead && crate::survival::is_dead(e));
    let health = s.packets(1).into_iter().filter_map(|p| {
        let mut r = p.as_slice();
        let id = magnetite_protocol::read_varint(&mut r).ok()?;
        (id == SetHealth::ID).then(|| SetHealth::decode(&mut r).expect("health").health)
    });
    assert_eq!(health.collect::<Vec<_>>(), [0.0], "the client shows it");
    id
}

fn respawn(s: &mut TestServer, id: i32) {
    let action = ClientCommandKind::PerformRespawn;
    let bytes = ClientCommand { action }.to_bytes();
    let mut rest = bytes.as_slice();
    let packet = magnetite_protocol::read_varint(&mut rest).expect("packet id");
    let link = &s.game.views[&id].link;
    link.inbound.push(Inbound::Other(packet, rest.to_vec()));
    s.tick();
    s.tick();
}

#[test]
fn a_dead_player_who_leaves_is_still_dead_when_it_comes_back() {
    let mut s = TestServer::new("death-rejoin");
    let id = back_from_the_dead(&mut s);
    respawn(&mut s, id);
    let e = s.game.ent(id).expect("a player");
    let p = e.player().expect("a player");
    assert!(!e.dead && !p.survival.dead);
    assert_eq!(p.survival.health, 20.0);
    assert!(p.survival.xp_level < 10, "only its own orbs lie there");
    assert!(p.survival.effects.is_empty());
    assert_eq!(p.game_mode, GameMode::Survival);
}

#[test]
fn a_hardcore_death_lasts_through_a_new_join() {
    let mut s = TestServer::new("death-hardcore");
    s.game.config.hardcore = true;
    let id = back_from_the_dead(&mut s);
    respawn(&mut s, id);
    let e = s.game.ent(id).expect("a player");
    let mode = e.player().expect("a player").game_mode;
    assert_eq!((e.dead, mode), (false, GameMode::Spectator));
}

#[test]
fn the_next_life_a_plugin_chose_is_saved() {
    use crate::survival::{NextLife, load, state};
    let mut s = TestServer::new("death-next-life");
    let id = join(&mut s);
    run(&mut s, "kill @a");
    s.tick();
    let next = NextLife {
        keep: false,
        points: 5,
        level: 7,
        total: 90,
    };
    let e = s.game.entities.get_mut(id).expect("a player");
    state(e).expect("state").next_life = Some(next);
    let tag = crate::storage::player_to_nbt(e).expect("player data");
    state(e).expect("state").next_life = None;
    load(e, &tag);
    assert_eq!(state(e).expect("state").next_life, Some(next));
}
