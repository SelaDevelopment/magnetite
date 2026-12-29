// In process checks of logins and the places players enter at.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_entity::plugin_hooks::fake;
use magnetite_net::offline_uuid;
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::types::Property;

fn caller(name: &str) -> Caller {
    Caller {
        id: 5,
        profile: GameProfile {
            id: offline_uuid(name),
            name: name.into(),
            properties: vec![Property {
                name: "textures".into(),
                value: "v".into(),
                signature: None,
            }],
        },
        claimed: (name.into(), offline_uuid(name)),
        addr: "10.0.0.9:7".parse().unwrap(),
        socket: "127.0.0.1:8".parse().unwrap(),
        haproxy: None,
        virtual_host: "play.example:25565".into(),
        transferred: false,
        gone: Arc::default(),
        pipe: 0,
        route: Default::default(),
    }
}

fn gate(s: &TestServer) -> Gate {
    Gate {
        lists: s.game.lists.clone(),
        online: s.game.online.clone(),
        host: s.game.host.clone(),
        world_dir: s.game.store.root.clone(),
        prefetch: s.game.store.prefetch.clone(),
    }
}

fn why(reason: Option<Component>) -> String {
    reason.map_or_else(String::new, |r| r.to_json().to_string())
}

#[test]
fn checks_follow_the_vanilla_order() {
    let s = TestServer::new("login-checks");
    let (gate, p0) = (gate(&s), caller("p0"));
    assert_eq!(why(gate.admit(&p0)), "");
    assert!(gate.prefetch.knows(p0.profile.id));
    s.game.host.max_players.store(0, Ordering::Relaxed);
    let late = caller("late");
    assert!(gate.login(&late).is_ok());
    assert!(why(gate.admit(&late)).contains("server_full"));
    assert!(!gate.prefetch.knows(late.profile.id), "nothing is read");
    assert!(why(gate.admit(&p0)).contains("server_full"));
    s.game.lists.lock().whitelist_on = true;
    assert!(why(gate.admit(&p0)).contains("not_whitelisted"));
    s.game.lists.lock().op(magnetite_command::lists::Profile {
        uuid: p0.profile.id,
        name: "p0".into(),
    });
    assert!(why(gate.admit(&p0)).contains("server_full"));
}

#[test]
fn a_refused_player_leaves_before_the_world_shows() {
    let mut s = TestServer::new("login-refused");
    let refusal = || {
        let full = tr("multiplayer.disconnect.server_full", vec![]);
        Refusal::new("KICK_FULL", full)
    };
    assert!(refusal().told().starts_with("KICK_FULL\n{"));
    s.game.host.refused.lock().insert(0, refusal());
    s.join(0, 1, false);
    s.tick();
    assert!(s.game.views.is_empty());
    assert!(told(&mut s, 0, "server_full"));
    assert!(s.game.host.refused.lock().is_empty());
    // Each connection has a refusal of its own.
    let (first, second) = (caller("p1"), caller("p1"));
    let second = Caller { id: 6, ..second };
    s.game.host.refused.lock().insert(first.id, refusal());
    s.game.host.refused.lock().insert(second.id, refusal());
    s.game.net.lost.push(first);
    s.tick();
    let left: Vec<i32> = s.game.host.refused.lock().keys().copied().collect();
    assert_eq!(left, [second.id]);
}

#[test]
fn an_early_login_keeps_its_entity_id() {
    let mut s = TestServer::new("login-early");
    let early = |s: &TestServer, id: i32, over: Option<&str>| Early {
        id,
        over: over.map(Into::into),
        player: host_player(s),
        own_data: false,
    };
    let first = early(&s, 4242, None);
    let name = Component::text("shown");
    *first.player.list_name.lock() = Some(name.clone());
    first.player.held.store(4, Ordering::Relaxed);
    s.game.host.early.lock().insert(0, first);
    s.join(0, 1, false);
    s.tick();
    assert!(s.game.views.contains_key(&4242));
    let shown = s.game.host.players.read()[&4242].list_name.lock().clone();
    assert_eq!(shown, Some(name), "what a listener set stays");
    let p = s.game.entities.get(4242).and_then(|e| e.player());
    assert_eq!(p.expect("player").inventory.selected, 4);
    assert!(s.game.host.early.lock().is_empty());
    // A player who never joins is dropped with the connection.
    let late = early(&s, 4243, None);
    s.game.host.early.lock().insert(5, late);
    s.game.net.lost.push(caller("p1"));
    s.tick();
    assert!(s.game.host.early.lock().is_empty());
    assert!(!s.game.host.players.read().contains_key(&4243));
}

fn configuring(caller: Caller) -> Configuring {
    Configuring {
        caller,
        info: ClientInformation {
            language: "en_us".into(),
            view_distance: 8,
            chat_visibility: 0,
            chat_colors: true,
            skin_parts: 127,
            main_hand: 1,
            text_filtering: false,
            allows_listing: true,
            particle_status: 0,
        },
        brand: "vanilla".into(),
        channels: Default::default(),
    }
}

fn host_player(s: &TestServer) -> Arc<HostPlayer> {
    let link = Link::of_caller(&caller("p0"));
    let inbox = s.game.host.inbox.clone();
    let mode = magnetite_command::GameMode::Survival;
    Arc::new(HostPlayer::new(link, mode, 8, "en_us", inbox))
}

#[test]
fn a_login_event_only_overrules_the_refusal_it_saw() {
    let s = TestServer::new("login-overruled");
    let (gate, c) = (gate(&s), configuring(caller("p0")));
    let over = |kind: Option<&str>| {
        let early = Early {
            id: 4242,
            over: kind.map(Into::into),
            player: host_player(&s),
            own_data: false,
        };
        s.game.host.early.lock().insert(c.caller.id, early);
    };
    s.game.host.max_players.store(0, Ordering::Relaxed);
    over(Some("KICK_FULL"));
    assert_eq!(why(gate.enter(&c)), "");
    // The whitelist came on after the event.
    s.game.lists.lock().whitelist_on = true;
    assert!(why(gate.enter(&c)).contains("not_whitelisted"));
    over(None);
    s.game.lists.lock().whitelist_on = false;
    assert!(why(gate.enter(&c)).contains("server_full"));
}

#[test]
fn a_connection_that_is_gone_fires_no_login_event() {
    let mut s = TestServer::new("login-gone");
    let c = caller("p0");
    c.gone.store(true, Ordering::Relaxed);
    assert!(s.game.early_login(&c, None).is_some());
    assert!(s.game.host.early.lock().is_empty());
    c.gone.store(false, Ordering::Relaxed);
    assert!(s.game.early_login(&c, None).is_none());
    assert!(s.game.host.early.lock().contains_key(&c.id));
    assert!(s.game.host.players.read().is_empty());
}

#[test]
fn a_second_login_replaces_the_player_that_is_still_online() {
    let mut s = TestServer::new("login-double");
    s.join(0, 1, false);
    s.tick();
    assert_eq!(s.game.views.len(), 1);
    let gate = gate(&s);
    let login = std::thread::spawn(move || why(gate.admit(&caller("p0"))));
    for _ in 0..400 {
        s.tick();
        if login.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(login.join().unwrap(), "");
    assert!(s.game.views.is_empty(), "the old connection is gone");
    assert!(told(&mut s, 0, "duplicate_login"));
}

fn told(s: &mut TestServer, player: usize, words: &str) -> bool {
    let packets = s.packets(player);
    packets
        .iter()
        .any(|p| String::from_utf8_lossy(p).contains(words))
}

#[test]
fn plugins_may_stop_a_kick_or_change_its_reason() {
    let mut s = TestServer::new("login-kick");
    s.join(0, 1, false);
    s.tick();
    let (&id, view) = s.game.views.iter().next().expect("player");
    let link = view.link.clone();
    s.packets(0);
    fake::listen();
    fake::answer(ids::KICK, vec![1, 0, 0, 0, 0]);
    let idle = || Component::translate("multiplayer.disconnect.idling", vec![]);
    // Network threads leave the kick to the game once plugins listen.
    let kicks = s.game.net.kicks.clone();
    let idling = (id, idle(), "IDLING", Arc::default());
    kicks.waiting.push(idling);
    s.game.run_errands();
    assert!(kicks.heard.load(Ordering::Relaxed));
    assert!(!link.is_closed());
    assert_eq!(fake::fired().iter().filter(|f| f.0 == ids::KICK).count(), 1);
    fake::answer(ids::KICK, [&[0][..], &text("\"Sleep well\"")].concat());
    assert!(kick(id, &link, idle(), "TIMEOUT"));
    assert!(link.is_closed());
    assert_eq!(link.quit_reason(), Link::QUIT_TIMED_OUT);
    assert!(told(&mut s, 0, "Sleep well"));
}

#[test]
fn errands_that_come_while_others_run_wait_for_the_next_tick() {
    // Every errand leaves two more.
    fn split(g: &mut Game) {
        g.host.errands.push(Box::new(split));
        g.host.errands.push(Box::new(split));
    }
    let mut s = TestServer::new("login-errands");
    s.game.host.errands.push(Box::new(split));
    for want in [2, 4, 8] {
        s.game.run_errands();
        assert_eq!(s.game.host.errands.len(), want);
    }
}

#[test]
fn ended_connections_are_reported() {
    let mut s = TestServer::new("login-close");
    s.join(0, 1, false);
    s.tick();
    fake::listen();
    let closes = || {
        let fired = fake::fired();
        fired
            .iter()
            .filter(|f| f.0 == ids::CONNECTION_CLOSE)
            .count()
    };
    s.game.net.lost.push(caller("p5"));
    s.game.run_errands();
    assert_eq!(closes(), 1);
    let link = s.game.views.values().next().expect("player").link.clone();
    link.disconnect(Component::text("Bye"));
    s.tick();
    assert!(s.game.views.is_empty());
    assert_eq!(closes(), 1, "only the quit since the last look");
}

#[test]
fn a_player_who_goes_back_to_configuration_quits_and_keeps_the_connection() {
    let mut s = TestServer::new("login-back");
    s.join(0, 1, false);
    s.tick();
    fake::listen();
    let (&id, view) = s.game.views.iter().next().expect("player");
    let link = view.link.clone();
    let mut w = WireWriter::new();
    w.int(id).int(5);
    let mut out = WireWriter::new();
    let call = w.finish();
    let host = s.game.host.clone();
    host.plugin_connection(&mut WireReader::new(&call), &mut out)
        .expect("the call works");
    assert_eq!(WireReader::new(&out.finish()).int(), Some(1));
    assert!(link.is_leaving());
    s.tick();
    assert!(s.game.views.is_empty());
    let closes = fake::fired().iter().any(|f| f.0 == ids::CONNECTION_CLOSE);
    assert!(!closes, "the connection stays open");
    assert_eq!(link.quit_reason(), Link::QUIT_DISCONNECTED);
}

#[test]
fn a_plugin_that_sends_a_player_back_sees_them_gone_at_once() {
    let mut s = TestServer::new("login-back-now");
    s.join(0, 1, false);
    s.tick();
    let (&id, view) = s.game.views.iter().next().expect("player");
    let link = view.link.clone();
    let mut w = WireWriter::new();
    w.int(id).int(5);
    let call = w.finish();
    let host = s.game.host.clone();
    crate::world_access::plugin_code(&s.game, || {
        let mut out = WireWriter::new();
        host.plugin_connection(&mut WireReader::new(&call), &mut out)
            .expect("the call works");
        assert!(host.player(id).is_none());
    });
    assert!(link.is_leaving() && s.game.views.is_empty());
}

#[test]
fn players_enter_where_plugins_want_them() {
    let mut s = TestServer::new("login-place");
    fake::listen();
    let home = s.game.saved_place(None);
    assert_eq!(home.pos, s.game.spawn);
    // A listener of the join wins over the place of the network thread.
    s.join(0, 1, false);
    let mut join = s.game.net.joins.pop().expect("a join");
    let chosen = Place {
        world: 1,
        pos: [20.5, 80.0, -4.5],
        turn: [90.0, 10.0],
    };
    join.place = Some(chosen);
    s.game.net.joins.push(join);
    s.ingest();
    let (&id, view) = s.game.views.iter().next().expect("player");
    assert_eq!(view.dim, 1);
    s.game.enter(1);
    let e = s.game.entities.get(id).expect("entity");
    assert_eq!([e.pos.x, e.pos.y, e.pos.z], chosen.pos);
    assert_eq!([e.yaw, e.pitch], chosen.turn);
}

#[test]
fn an_account_question_is_three_texts() {
    let mut claim = Claim {
        name: "p0".into(),
        digest: "ABC".into(),
        ip: Some([10, 0, 0, 9].into()),
    };
    for ip in ["10.0.0.9", ""] {
        let bytes = pack_claim(&claim);
        let mut r = WireReader::new(&bytes);
        assert_eq!(
            [r.str(), r.str(), r.str()],
            [Some("p0"), Some("ABC"), Some(ip)]
        );
        assert!(r.is_empty());
        claim.ip = None;
    }
}

#[test]
fn accounts_read_back() {
    let mut w = WireWriter::new();
    w.int(1).str("Owner");
    write_uuid(&mut w, Uuid::from_u128(3));
    write_properties(&mut w, &caller("p0").profile.properties);
    let Some(Account::Known(profile)) = read_account(&w.finish()) else {
        panic!("no account");
    };
    assert_eq!(
        (profile.name.as_str(), profile.id),
        ("Owner", Uuid::from_u128(3))
    );
    assert_eq!(profile.properties.len(), 1);
    for (code, account) in [(2, Account::Refused), (3, Account::Unreachable)] {
        let mut w = WireWriter::new();
        w.int(code);
        assert_eq!(read_account(&w.finish()), Some(account));
    }
}

#[test]
fn payloads_read_back() {
    let mut w = WireWriter::new();
    write_caller(&mut w, &caller("p0"));
    let bytes = w.finish();
    let mut r = WireReader::new(&bytes);
    assert_eq!((r.int(), r.str()), (Some(5), Some("p0")));
    let mut w = WireWriter::new();
    w.str("Renamed");
    write_uuid(&mut w, Uuid::from_u128(3));
    write_properties(&mut w, &caller("p0").profile.properties);
    w.str("KICK_OTHER").str("\"No\"");
    let (profile, verdict) = read_pre_login(&w.finish()).expect("an answer");
    assert_eq!(
        (profile.name.as_str(), profile.id),
        ("Renamed", Uuid::from_u128(3))
    );
    assert_eq!(profile.properties.len(), 1);
    assert_eq!(verdict.result, "KICK_OTHER");
    assert_eq!(verdict.reason.unwrap().plain_text(), "No");
    let place = Place {
        world: 2,
        pos: [1.0, 2.0, 3.0],
        turn: [4.0, 5.0],
    };
    let mut w = WireWriter::new();
    write_place(w.int(place.world), place);
    let bytes = w.finish();
    assert_eq!(read_place(&mut WireReader::new(&bytes)), Some(place));
}

#[test]
fn handshakes_are_left_to_the_server_or_settled_by_a_plugin() {
    assert!(read_shaken(&[1]).is_none());
    let failed = [&[0, 1, 0, 0, 0][..], &text("\"Go away\"")].concat();
    let reason = read_shaken(&failed).expect("settled").expect_err("refused");
    assert_eq!(reason.plain_text(), "Go away");
    let mut w = WireWriter::new();
    w.int(0).int(1).str("play.example").int(0).str("");
    w.int(1)
        .str(&Uuid::from_u128(4).to_string())
        .int(1)
        .str("[]");
    let answer = [&[0][..], &w.finish()].concat();
    let shaken = read_shaken(&answer).expect("settled").expect("accepted");
    assert_eq!(shaken.host.as_deref(), Some("play.example"));
    assert_eq!(
        (shaken.address, shaken.id),
        (None, Some(Uuid::from_u128(4)))
    );
    assert_eq!(shaken.properties.as_deref(), Some("[]"));
}

fn text(s: &str) -> Vec<u8> {
    let mut w = WireWriter::new();
    w.str(s);
    w.finish()
}
