use super::{mode, record};
use crate::game::test_server::TestServer;
use crate::host::GameHost;
use crate::world_access;
use magnetite_command::score::Change;
use magnetite_jvm::wire::{WireReader, WireWriter};

fn op(host: &GameHost, mode: i32, f: impl FnOnce(&mut WireWriter)) -> Vec<u8> {
    let (mut input, mut out) = (WireWriter::new(), WireWriter::new());
    input.int(mode);
    f(&mut input);
    let input = input.finish();
    host.board_op(&mut WireReader::new(&input), &mut out)
        .expect("board op");
    out.finish()
}

fn plugin<R>(s: &mut TestServer, f: impl FnOnce(&GameHost) -> R) -> R {
    let host = s.game.host.clone();
    world_access::open(&s.game.chunks);
    let out = world_access::plugin_code(&s.game, || f(&host));
    s.game.apply_host_ops();
    out
}

fn objective(w: &mut WireWriter, name: &str, criteria: &str) {
    w.int(record::OBJECTIVE_ADD)
        .str(name)
        .str(r#""Shown""#)
        .int(1);
    w.int(0).str("").str(criteria).int(1);
}

#[test]
fn plugins_change_the_scoreboard_of_the_server() {
    let mut s = TestServer::new("board-write");
    plugin(&mut s, |host| {
        op(host, mode::WRITE, |w| {
            objective(w, "kills", "dummy");
            w.int(record::DISPLAY).int(1).str("kills");
            w.int(record::SCORE_SET).str("Alex").str("kills").int(7);
            w.str(r#""A""#).int(1).str("").int(0);
            w.int(record::TEAM_ADD).str("red").str(r#""Red""#);
            w.str(r#""[R] ""#).str(r#""""#);
            w.int(1).int(2).int(12).int(2).int(3).int(1).str("Alex");
        })
    });
    let board = &s.game.world.cmd.scoreboard;
    assert_eq!(board.value("Alex", "kills"), 7);
    let score = board.get("Alex", "kills").expect("score");
    assert!(!score.locked && score.display.is_some() && score.format.is_some());
    assert_eq!(board.display[1].as_deref(), Some("kills"));
    let team = board.team_of("Alex").expect("team");
    assert!(!team.friendly_fire && team.see_invisible);
    assert_eq!(
        (team.name_tags, team.collision, team.death_messages),
        (1, 2, 3)
    );
    assert_eq!(team.color, Some(12));
}

#[test]
fn plugins_hear_what_the_server_changes() {
    let mut s = TestServer::new("board-sync");
    s.game.world.cmd.scoreboard.add_team("blue");
    let first = plugin(&mut s, |host| {
        op(host, mode::SYNC, |w| {
            w.int(0);
        })
    });
    let mut r = WireReader::new(&first);
    assert_eq!(r.int(), Some(1));
    // Every display slot comes before the teams at first.
    for slot in 0..19 {
        assert_eq!(
            (r.int(), r.int(), r.str()),
            (Some(record::DISPLAY), Some(slot), Some(""))
        );
    }
    assert_eq!((r.int(), r.str()), (Some(record::TEAM_ADD), Some("blue")));
    let again = plugin(&mut s, |host| {
        op(host, mode::SYNC, |w| {
            w.int(0);
        })
    });
    assert_eq!(first, again, "an answer that got lost comes again");
    let none = plugin(&mut s, |host| {
        op(host, mode::SYNC, |w| {
            w.int(1);
        })
    });
    assert!(none.is_empty());

    plugin(&mut s, |host| {
        op(host, mode::FOLLOW, |w| {
            w.int(1).str("deathCount");
        });
        op(host, mode::WRITE, |w| objective(w, "own", "dummy"))
    });
    let board = &mut s.game.world.cmd.scoreboard;
    board.remove_team("blue");
    board.for_criteria("deathCount", "Alex", Change::Add(1));
    let news = plugin(&mut s, |host| {
        op(host, mode::SYNC, |w| {
            w.int(1);
        })
    });
    let mut r = WireReader::new(&news);
    assert_eq!(r.int(), Some(2));
    assert_eq!(
        (r.int(), r.str()),
        (Some(record::TEAM_REMOVE), Some("blue")),
        "the objective of the plugin is no news"
    );
    assert_eq!(r.int(), Some(record::CRITERIA));
    assert_eq!((r.str(), r.str()), (Some("deathCount"), Some("Alex")));
    assert_eq!((r.int(), r.int()), (Some(0), Some(1)));
    assert!(r.is_empty());
}

#[test]
fn a_player_sees_one_scoreboard_at_a_time() {
    let mut s = TestServer::new("board-view");
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("player");
    s.game.world.cmd.scoreboard.add_team("blue");
    s.game.flush_board();
    s.drain();
    plugin(&mut s, |host| {
        op(host, mode::VIEW, |w| {
            w.int(id).int(0);
        });
        let mut records = WireWriter::new();
        records.int(record::TEAM_REMOVE).str("own");
        assert!(host.board_waits(id, &records.finish()));
    });
    assert!(!s.game.host.board_waits(id, &[]));
    assert_eq!(s.packets(0).len(), 2, "the team goes before the records");
    s.game.world.cmd.scoreboard.add_team("red");
    s.game.flush_board();
    assert!(s.packets(0).is_empty(), "changes stay away");
    plugin(&mut s, |host| {
        op(host, mode::VIEW, |w| {
            w.int(id).int(1);
        })
    });
    assert_eq!(s.packets(0).len(), 2, "both teams come back");
}
