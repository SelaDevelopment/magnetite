// In process checks of the server admin features.

use crate::game::test_server::TestServer;
use magnetite_command::lists::Profile;
use magnetite_command::{Difficulty, GameMode};
use magnetite_data::packets::play::serverbound as sb;
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::packets::play::{
    self, AcceptTeleportation, ChangeDifficulty, DebugSample, DebugSubscriptionRequest,
    LockDifficulty, MovePlayer, PlayerInfoUpdate, SystemChat, info_action,
};
use magnetite_protocol::types::VarInt;
use magnetite_protocol::{Decode, Packet};

// The entity id of a joined player by join order.
fn ids(s: &TestServer) -> Vec<i32> {
    let mut v: Vec<i32> = s.game.views.keys().copied().collect();
    v.sort_unstable();
    v
}

fn join(s: &mut TestServer, n: usize) -> Vec<i32> {
    s.join(0, n, false);
    s.tick();
    ids(s)
}

fn op(s: &mut TestServer, id: i32) {
    let link = s.game.views[&id].link.clone();
    s.game.lists.lock().op(Profile {
        uuid: link.uuid(),
        name: link.profile.name.clone(),
    });
}

fn send(s: &TestServer, id: i32, packet: play::Inbound) {
    s.game.views[&id].link.inbound.push(packet);
}

fn other(s: &TestServer, id: i32, packet: &impl Packet) {
    let bytes = packet.to_bytes();
    let mut r = bytes.as_slice();
    let pid = magnetite_protocol::read_varint(&mut r).unwrap();
    send(s, id, play::Inbound::Other(pid, r.to_vec()));
}

// Packets of one kind player i got.
fn got<P: Packet + Decode>(s: &mut TestServer, i: usize) -> Vec<P> {
    s.packets(i)
        .iter()
        .filter_map(|b| {
            let mut r = b.as_slice();
            let pid = magnetite_protocol::read_varint(&mut r).ok()?;
            (pid == P::ID).then(|| P::decode(&mut r).ok()).flatten()
        })
        .collect()
}

fn chat_texts(s: &mut TestServer, i: usize) -> Vec<String> {
    got::<SystemChat>(s, i)
        .into_iter()
        .map(|c| magnetite_command::lang::render(&c.message))
        .collect()
}

#[test]
fn force_gamemode_on_join_and_change() {
    let mut s = TestServer::new("admin-force");
    s.game.config.force_gamemode = true;
    s.game.world.default_game_mode = GameMode::Creative;
    let id = join(&mut s, 1)[0];
    let mode = |s: &mut TestServer| s.game.entities.get(id).unwrap().player().unwrap().game_mode;
    assert_eq!(mode(&mut s), GameMode::Creative);
    s.game.world.default_game_mode = GameMode::Adventure;
    let forced = s.game.forced_game_mode();
    assert_eq!(s.game.enforce_game_mode(forced), 1);
    assert_eq!(mode(&mut s), GameMode::Adventure);
    s.game.config.force_gamemode = false;
    assert_eq!(s.game.forced_game_mode(), None);
}

// Confirms the join teleport so moves count.
fn confirm_teleport(s: &mut TestServer, id: i32) {
    let tp = s
        .game
        .entities
        .get(id)
        .and_then(|e| e.player())
        .and_then(|p| p.awaiting_teleport);
    if let Some(tp) = tp {
        send(
            s,
            id,
            play::Inbound::AcceptTeleportation(AcceptTeleportation {
                id: tp,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                yaw: 0.0,
                pitch: 0.0,
            }),
        );
        s.tick();
    }
}

// Hovers a player high above the flat world for some ticks.
fn hover(allow_flight: bool, ticks: usize) -> bool {
    let mut s = TestServer::new(if allow_flight {
        "admin-fly-ok"
    } else {
        "admin-fly"
    });
    s.game.config.allow_flight = allow_flight;
    let id = join(&mut s, 1)[0];
    confirm_teleport(&mut s, id);
    let link = s.game.views[&id].link.clone();
    let e = s.game.entities.get_mut(id).unwrap();
    let base = e.pos.to_array();
    e.pos.y += 19.9;
    for t in 0..ticks {
        // Climbing a little each tick.
        let y = base[1] + 20.0 + t as f64 * 0.001;
        send(
            &s,
            id,
            play::Inbound::Move(MovePlayer {
                pos: Some([base[0], y.min(base[1] + 25.0), base[2]]),
                rot: None,
                on_ground: false,
                horizontal_collision: false,
            }),
        );
        s.tick();
        if link.is_closed() {
            return true;
        }
    }
    false
}

#[test]
fn flying_kick_after_eighty_floating_ticks() {
    assert!(!hover(false, 60), "sixty ticks are allowed");
    assert!(hover(false, 100), "floating too long kicks");
    assert!(!hover(true, 100), "allow-flight turns the kick off");
}

#[test]
fn pause_when_empty_counts_seconds() {
    let mut s = TestServer::new("admin-pause");
    s.game.config.pause_when_empty_seconds = 1;
    let paused: Vec<bool> = (0..25).map(|_| s.game.paused_for_empty(false)).collect();
    assert!(!paused[18] && paused[19] && paused[24]);
    // Plugin tasks go on while paused.
    let (world, plugins) = (s.game.tick, s.game.plugin_tick());
    s.game.paused_tick();
    s.game.paused_tick();
    assert_eq!(s.game.tick, world);
    assert_eq!(s.game.plugin_tick(), plugins + 2);
    let seen = s.game.host.tick.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(seen, (plugins + 2) as i64, "plugins read the same tick");
    // Sprinting never pauses and resets the count.
    assert!(!s.game.paused_for_empty(true));
    assert!(!s.game.paused_for_empty(false));
    s.game.config.pause_when_empty_seconds = 0;
    assert!(!s.game.paused_for_empty(false));
    // A player resets the count.
    s.game.config.pause_when_empty_seconds = 1;
    let _ = join(&mut s, 1);
    assert!(!s.game.paused_for_empty(false));
}

#[test]
fn difficulty_packets_need_game_master() {
    let mut s = TestServer::new("admin-difficulty");
    let ids = join(&mut s, 2);
    op(&mut s, ids[0]);
    s.drain();
    other(&s, ids[1], &play::ChangeDifficultyIn { difficulty: 3 });
    s.tick();
    assert_eq!(
        s.game.world.difficulty,
        Difficulty::Easy,
        "a plain player cannot"
    );
    other(&s, ids[0], &play::ChangeDifficultyIn { difficulty: 3 });
    s.tick();
    assert_eq!(s.game.world.difficulty, Difficulty::Hard);
    other(&s, ids[0], &LockDifficulty { locked: true });
    s.tick();
    assert!(s.game.world.difficulty_locked);
    let seen = got::<ChangeDifficulty>(&mut s, 1);
    assert_eq!(
        seen.last().map(|c| (c.difficulty, c.locked)),
        Some((3, true))
    );
    // A locked difficulty ignores the menu.
    other(&s, ids[0], &play::ChangeDifficultyIn { difficulty: 1 });
    s.tick();
    assert_eq!(s.game.world.difficulty, Difficulty::Hard);
}

#[test]
fn client_information_updates_metadata_and_hat() {
    use magnetite_data::entity_data::avatar::{
        DATA_PLAYER_MAIN_HAND, DATA_PLAYER_MODE_CUSTOMISATION,
    };
    use magnetite_protocol::types::MetaValue;
    let mut s = TestServer::new("admin-info");
    let ids = join(&mut s, 2);
    s.drain();
    let info = ClientInformation {
        language: "de_de".into(),
        view_distance: 6,
        chat_visibility: 1,
        chat_colors: true,
        skin_parts: 0x3f,
        main_hand: 0,
        text_filtering: false,
        allows_listing: true,
        particle_status: 2,
    };
    send(&s, ids[0], play::Inbound::ClientInformation(info));
    s.tick();
    let e = s.game.entities.get(ids[0]).unwrap();
    assert_eq!(
        e.meta.get(DATA_PLAYER_MODE_CUSTOMISATION.index),
        Some(&MetaValue::Byte(0x3f))
    );
    assert_eq!(
        e.meta.get(DATA_PLAYER_MAIN_HAND.index),
        Some(&MetaValue::HumanoidArm(0))
    );
    assert!(!crate::admin::shows_hat(e));
    let hats = got::<PlayerInfoUpdate>(&mut s, 1);
    let hat = hats
        .iter()
        .find(|u| u.actions == info_action::UPDATE_HAT)
        .expect("hat update");
    assert!(!hat.entries[0].show_hat);
    assert_eq!(*s.game.views[&ids[0]].link.brand.lock(), "vanilla");
}

#[test]
fn debug_tick_time_goes_to_subscribed_operators() {
    let mut s = TestServer::new("admin-debug");
    let ids = join(&mut s, 2);
    op(&mut s, ids[0]);
    let request = DebugSubscriptionRequest {
        subscriptions: vec![VarInt(0)],
    };
    other(&s, ids[0], &request);
    other(&s, ids[1], &request);
    s.tick();
    s.drain();
    s.game.debug_tick_sample([50, 10, 1, 39]);
    let samples = got::<DebugSample>(&mut s, 0);
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].sample, vec![50, 10, 1, 39]);
    assert!(got::<DebugSample>(&mut s, 1).is_empty(), "not an operator");
    let sample = crate::admin::tick_sample(
        std::time::Duration::from_millis(50),
        std::time::Duration::from_millis(10),
        std::time::Duration::from_millis(39),
    );
    assert_eq!(sample, [50_000_000, 10_000_000, 1_000_000, 39_000_000]);
}

#[test]
fn only_operators_get_debug_values() {
    let mut s = TestServer::new("admin-debug-set");
    let ids = join(&mut s, 2);
    op(&mut s, ids[0]);
    let mut ask = |list: Vec<i32>| {
        let request = DebugSubscriptionRequest {
            subscriptions: list.into_iter().map(VarInt).collect(),
        };
        ids.iter().for_each(|&id| other(&s, id, &request));
        s.tick();
        let asked = s.game.admin.debug.clone();
        assert_eq!(asked.get(&ids[0]), asked.get(&ids[1]));
        let watch: Vec<i32> = s.game.debug_subscribers().iter().map(|w| w.id).collect();
        assert!(!watch.contains(&ids[1]), "no operator");
        assert_eq!(watch.contains(&ids[0]), !asked.is_empty());
        asked.get(&ids[0]).copied()
    };
    assert_eq!(ask(vec![1, 3, 3, 1]), Some(0b1010));
    // Ids without a subscription count as none.
    assert_eq!(ask(vec![2, -1, 31, 5000]), Some(0b100));
    // A list that is too long changes nothing.
    assert_eq!(ask(vec![1; 33]), Some(0b100));
    assert_eq!(ask(vec![]), None);
    // Who becomes an operator later has them at once.
    assert_eq!(ask(vec![2]), Some(0b100));
    op(&mut s, ids[1]);
    assert_eq!(s.game.debug_subscribers().len(), 2);
}

#[test]
fn rcon_runs_commands_and_tells_operators() {
    let mut s = TestServer::new("admin-rcon");
    let ids = join(&mut s, 1);
    op(&mut s, ids[0]);
    s.drain();
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    s.game.admin.rcon.push(crate::remote::RconCommand {
        line: "/time set 1000".into(),
        peer: ([127, 0, 0, 1], 25575).into(),
        reply,
    });
    s.game.rcon_tick();
    let out = rx.try_recv().expect("reply");
    assert_eq!(out, "Set minecraft:overworld to 1000 tick(s)");
    let seen = chat_texts(&mut s, 0);
    assert!(
        seen.iter()
            .any(|t| t == "[Rcon: Set minecraft:overworld to 1000 tick(s)]"),
        "{seen:?}"
    );
    // With broadcast-rcon-to-ops off the operators hear nothing.
    s.game.config.broadcast_rcon_to_ops = false;
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    s.game.admin.rcon.push(crate::remote::RconCommand {
        line: "time set 2000".into(),
        peer: ([127, 0, 0, 1], 25575).into(),
        reply,
    });
    s.game.rcon_tick();
    assert_eq!(
        rx.try_recv().unwrap(),
        "Set minecraft:overworld to 2000 tick(s)"
    );
    assert!(chat_texts(&mut s, 0).is_empty());
}

#[test]
fn console_broadcast_follows_the_property() {
    let mut s = TestServer::new("admin-console");
    let ids = join(&mut s, 1);
    op(&mut s, ids[0]);
    s.drain();
    s.game.console_line("time set 1000");
    assert!(
        chat_texts(&mut s, 0)
            .iter()
            .any(|t| t == "[Server: Set minecraft:overworld to 1000 tick(s)]")
    );
    s.game.config.broadcast_console_to_ops = false;
    s.game.console_line("time set 2000");
    assert!(chat_texts(&mut s, 0).is_empty());
}

#[test]
fn console_completion_offers_commands() {
    let mut s = TestServer::new("admin-complete");
    let (start, list) = s.game.console_suggest("tim");
    assert_eq!(start, 0);
    assert!(list.iter().any(|c| c == "time"), "{list:?}");
    let (start, list) = s.game.console_suggest("time ");
    assert_eq!(start, 5);
    assert!(list.iter().any(|c| c == "set"), "{list:?}");
}

#[test]
fn enforced_whitelist_kicks_unlisted_players() {
    let mut s = TestServer::new("admin-whitelist");
    let ids = join(&mut s, 2);
    let listed = s.game.views[&ids[0]].link.clone();
    s.game.lists.lock().whitelist_add(Profile {
        uuid: listed.uuid(),
        name: listed.profile.name.clone(),
    });
    // Turning the whitelist on without enforcement keeps everyone.
    s.game.config.enforce_whitelist = false;
    s.game.console_line("whitelist on");
    assert!(ids.iter().all(|id| !s.game.views[id].link.is_closed()));
    s.game.console_line("whitelist off");
    s.game.config.enforce_whitelist = true;
    s.game.console_line("whitelist on");
    assert!(!s.game.views[&ids[0]].link.is_closed());
    assert!(s.game.views[&ids[1]].link.is_closed());
}

#[test]
fn entity_broadcast_range_scales_tracking() {
    // A cow fifty blocks away is tracked at its vanilla range of ten chunks.
    for (percent, tracked) in [(100, true), (25, false)] {
        let mut s = TestServer::new(if tracked {
            "admin-range"
        } else {
            "admin-range-short"
        });
        s.game.config.entity_broadcast_range_percentage = percent;
        let id = join(&mut s, 1)[0];
        let pos = s.game.entities.get(id).unwrap().pos;
        let cow = magnetite_entity::new_mob(
            0,
            magnetite_data::entities::by_name("minecraft:cow").unwrap(),
            magnetite_entity::Vec3::new(pos.x + 50.0, pos.y, pos.z),
            magnetite_entity::entity_rng(),
        )
        .expect("a cow");
        let cow_id = s.game.add_entity(magnetite_entity::spawned(cow));
        for _ in 0..40 {
            s.tick();
        }
        let spawned = got::<play::AddEntity>(&mut s, 0)
            .iter()
            .any(|a| a.id == cow_id);
        assert_eq!(spawned, tracked, "range {percent}");
    }
}

#[test]
fn rcon_reply_bytes_split_like_vanilla() {
    let packet = crate::remote::rcon_packet(3, 0, "hi");
    assert_eq!(
        packet,
        vec![12, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, b'h', b'i', 0, 0]
    );
}

#[test]
fn hat_bit_reads_from_metadata() {
    let mut s = TestServer::new("admin-hat");
    let id = join(&mut s, 1)[0];
    let e = s.game.entities.get_mut(id).unwrap();
    assert!(crate::admin::shows_hat(e));
    assert!(crate::admin::apply_client_options(e, 0, 1));
    assert!(!crate::admin::apply_client_options(e, 0, 1));
}

#[test]
fn level_info_sends_the_lock() {
    let mut s = TestServer::new("admin-lock");
    s.game.world.difficulty_locked = true;
    let _ = join(&mut s, 1);
    let seen = got::<ChangeDifficulty>(&mut s, 0);
    assert!(seen.iter().all(|c| c.locked));
    assert!(!seen.is_empty());
    assert_eq!(sb::LOCK_DIFFICULTY, LockDifficulty::ID);
}

#[test]
fn rcon_capture_takes_what_plugins_tell_the_remote_console() {
    use magnetite_jvm::wire::{WireReader, WireWriter};
    let call = |build: &dyn Fn(&mut WireWriter)| {
        let mut input = WireWriter::new();
        build(&mut input);
        let input = input.finish();
        let mut out = WireWriter::new();
        crate::admin::remote_console_op(&mut WireReader::new(&input), &mut out)
            .map(|_| out.finish())
    };
    // Outside an RCON command the state says no and output is refused.
    assert_eq!(
        call(&|w| {
            w.int(0);
        }),
        Ok(vec![0, 0, 0, 0])
    );
    assert_eq!(
        call(&|w| {
            w.int(1).str("lost");
        }),
        Err(-2)
    );
    let peer = ([10, 0, 0, 1], 4000).into();
    let java = crate::admin::with_rcon(peer, || {
        let state = call(&|w| {
            w.int(0);
        })
        .unwrap();
        let mut r = WireReader::new(&state);
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str(), Some("10.0.0.1:4000"));
        call(&|w| {
            w.int(1).str("Hello\n");
        })
        .unwrap();
        // A vanilla command a plugin runs as the remote console replies where it ran.
        assert!(crate::admin::rcon_defer("time query daytime"));
        call(&|w| {
            w.int(1).str("World\n");
        })
        .unwrap();
        true
    });
    assert!(java.handled);
    assert_eq!(java.said, "Hello\nWorld\n");
    assert_eq!(java.queued, [(6, "time query daytime".to_owned())]);
    assert_eq!(
        java.reply(|line| format!("[{line}]")),
        "Hello\n[time query daytime]World\n"
    );
    assert!(!crate::admin::rcon_defer("lost"));
    assert_eq!(
        call(&|w| {
            w.int(1).str("late");
        }),
        Err(-2)
    );
}

#[test]
fn debug_chunk_values_go_to_subscribed_operators() {
    use magnetite_nbt::{Compound, Tag};
    use magnetite_protocol::packets::play::{DebugChunkValue, DebugUpdate, DebugValue};
    let mut s = TestServer::new("admin-debug-chunks");
    let ids = join(&mut s, 2);
    op(&mut s, ids[0]);
    for _ in 0..5 {
        s.tick();
    }
    let pos = s.game.entities.get(ids[0]).unwrap().pos;
    let cp =
        magnetite_world::ChunkPos::new((pos.x.floor() as i32) >> 4, (pos.z.floor() as i32) >> 4);
    let mut start = Compound::new();
    let mut piece = Compound::new();
    piece.insert("BB".into(), Tag::IntArray(vec![0, 60, 0, 8, 70, 8]));
    start.insert("Children".into(), Tag::List(vec![Tag::Compound(piece)]));
    let mut starts = Compound::new();
    starts.insert("minecraft:igloo".into(), Tag::Compound(start));
    // Safe because the test owns the server and no stage runs now.
    unsafe { s.game.chunks.get(&cp).expect("loaded").get_mut() }
        .meta
        .structures
        .insert("starts".into(), Tag::Compound(starts));
    let request = DebugSubscriptionRequest {
        subscriptions: vec![VarInt(11), VarInt(12)],
    };
    other(&s, ids[0], &request);
    other(&s, ids[1], &request);
    s.tick();
    s.drain();
    s.game.debug_tick_sample([0; 4]);
    let values = got::<DebugChunkValue>(&mut s, 0);
    let here = |v: &&DebugChunkValue| v.chunk.x == cp.x && v.chunk.z == cp.z;
    assert!(
        values.iter().filter(here).any(
            |v| matches!(&v.update, DebugUpdate::Set(DebugValue::Structures(l)) if l.len() == 1)
        )
    );
    assert!(
        values
            .iter()
            .filter(here)
            .any(|v| matches!(&v.update, DebugUpdate::Set(DebugValue::Raids(l)) if l.is_empty()))
    );
    // Every tracked chunk gets its raid centers once.
    let raids = values
        .iter()
        .filter(|v| matches!(v.update, DebugUpdate::Set(DebugValue::Raids(_))))
        .count();
    let structures = values.len() - raids;
    assert!(raids > 1 && structures == 1, "{raids} {structures}");
    assert!(
        got::<DebugChunkValue>(&mut s, 1).is_empty(),
        "not an operator"
    );
    s.game.debug_tick_sample([0; 4]);
    assert!(
        got::<DebugChunkValue>(&mut s, 0).is_empty(),
        "nothing changed"
    );
}

// Drives a boat high above the flat world.
fn hover_boat(allow_flight: bool, ticks: usize) -> bool {
    use magnetite_protocol::packets::play::{EntityPosRot, EntityVec3, MoveVehicleIn};
    let mut s = TestServer::new(if allow_flight {
        "admin-boat-ok"
    } else {
        "admin-boat"
    });
    s.game.config.allow_flight = allow_flight;
    let id = join(&mut s, 1)[0];
    confirm_teleport(&mut s, id);
    let name = s.game.views[&id].link.profile.name.clone();
    let base = s.game.entities.get(id).unwrap().pos.to_array();
    let (x, y, z) = (base[0], base[1] + 20.0, base[2]);
    s.game
        .console_line(&format!("summon minecraft:oak_boat {x} {y} {z}"));
    s.tick();
    s.game.console_line(&format!(
        "ride {name} mount @e[type=minecraft:oak_boat,limit=1]"
    ));
    s.tick();
    assert!(s.game.entities.get(id).unwrap().vehicle.is_some(), "riding");
    let link = s.game.views[&id].link.clone();
    for t in 0..ticks {
        let pos = EntityVec3 {
            x,
            y: y + t as f64 * 0.001,
            z,
        };
        other(
            &s,
            id,
            &MoveVehicleIn {
                to: EntityPosRot {
                    pos,
                    yaw: 0.0,
                    pitch: 0.0,
                },
                on_ground: false,
            },
        );
        s.tick();
        if link.is_closed() {
            return true;
        }
    }
    false
}

#[test]
fn vehicle_flying_kick_after_its_floating_ticks() {
    assert!(
        !hover_boat(false, 150),
        "a boat may float twice as long as a player"
    );
    assert!(hover_boat(false, 200), "floating a boat too long kicks");
    assert!(!hover_boat(true, 200), "allow-flight turns the kick off");
}

#[test]
fn a_joining_player_sees_its_own_skin_layers() {
    use magnetite_data::entity_data::avatar::DATA_PLAYER_MODE_CUSTOMISATION;
    use magnetite_protocol::packets::play::SetEntityData;
    use magnetite_protocol::types::MetaValue;
    let mut s = TestServer::new("skin-self");
    let id = join(&mut s, 1)[0];
    s.tick();
    // The test client shows every outer layer.
    let own: Vec<SetEntityData> = got::<SetEntityData>(&mut s, 0)
        .into_iter()
        .filter(|d| d.id == id)
        .collect();
    assert!(
        own.iter().any(|d| d.values.iter().any(|v| {
            v.index == DATA_PLAYER_MODE_CUSTOMISATION.index && v.value == MetaValue::Byte(0x7f)
        })),
        "own skin parts in {own:?}"
    );
}

// Living mobs of one type.
fn living(s: &mut TestServer, kind: &str) -> usize {
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| e.kind.name == kind && !e.removed && e.is_alive())
        })
        .count()
}

#[test]
fn peaceful_removes_hostile_mobs_and_keeps_the_rest() {
    let mut s = TestServer::new("peaceful");
    join(&mut s, 1);
    s.game.run_command(None, "difficulty easy");
    let rules = |s: &TestServer| s.game.world_info().rules.map(|r| r.difficulty);
    assert_eq!(rules(&s), Some(1), "game rules follow");
    // An iron golem is allowed in peaceful and never comes with new chunks.
    s.game.run_command(None, "summon minecraft:zombie ~ ~ ~");
    s.game
        .run_command(None, "summon minecraft:iron_golem ~ ~ ~");
    s.tick();
    let golem = "minecraft:iron_golem";
    assert_eq!(
        (living(&mut s, "minecraft:zombie"), living(&mut s, golem)),
        (1, 1)
    );
    s.game.run_command(None, "difficulty peaceful");
    assert_eq!(rules(&s), Some(0));
    for _ in 0..3 {
        s.tick();
    }
    assert_eq!(living(&mut s, "minecraft:zombie"), 0, "the zombie is gone");
    assert_eq!(living(&mut s, golem), 1, "the golem stays");
    // Monsters cannot be summoned in peaceful.
    s.game.run_command(None, "summon minecraft:zombie ~ ~ ~");
    s.tick();
    assert_eq!(living(&mut s, "minecraft:zombie"), 0, "the summon fails");
}

#[test]
fn operators_change_game_rules_by_id() {
    let mut s = TestServer::new("admin-rule-ids");
    let [boss, guest] = join(&mut s, 2)[..] else {
        panic!("two players");
    };
    op(&mut s, boss);
    s.tick();
    let rules = &magnetite_data::registries::GAME_RULE;
    let id = |name: &str| rules.id(name).expect("a rule") as i32;
    let change = |rule: i32, value: &str| play::SetGameRule {
        entries: vec![play::RuleChange {
            rule,
            value: value.into(),
        }],
    };
    let drops = |s: &TestServer| {
        let rule = magnetite_command::rules::id::MOB_DROPS;
        s.game.world.cmd.rules.bool(rule)
    };
    assert!(drops(&s));
    let off = change(id("minecraft:mob_drops"), "false");
    other(&s, guest, &off);
    s.tick();
    assert!(drops(&s), "only operators change rules");
    other(&s, boss, &off);
    s.tick();
    assert!(!drops(&s));
}

#[test]
fn joining_clients_hear_the_plugin_channels_of_the_server() {
    let mut s = TestServer::new("admin-channels");
    s.game.net.live.set_channels(["shop:main", "shop:side"]);
    join(&mut s, 1);
    let told = got::<play::CustomPayloadPlay>(&mut s, 0);
    let list = told.iter().find(|p| p.channel == "minecraft:register");
    assert_eq!(list.expect("a list").data, b"shop:main\0shop:side\0");
}
