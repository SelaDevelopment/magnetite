// In process checks of the player, client, statistic and server host calls.

use crate::game::test_server::TestServer;
use crate::plugin_player::{act, bit, rec, sub};
use magnetite_entity::DamageSource;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::Tag;
use magnetite_protocol::{Decode, Packet};

fn player_call(s: &TestServer, id: i32, op: i32, body: impl FnOnce(&mut WireWriter)) -> Vec<u8> {
    let mut w = WireWriter::new();
    w.int(id).int(op);
    body(&mut w);
    let bytes = w.finish();
    let mut out = WireWriter::new();
    s.game
        .host
        .plugin_player(&mut WireReader::new(&bytes), &mut out)
        .expect("player call");
    out.finish()
}

fn write(s: &TestServer, id: i32, field: i32, value: i64) {
    player_call(s, id, sub::WRITE, |w| {
        w.int(field).long(value);
    });
}

fn flag(s: &TestServer, id: i32, b: i64, on: bool) {
    write(s, id, rec::FLAGS, b << 1 | i64::from(on));
}

fn sent<P: Packet + Decode>(s: &mut TestServer) -> Vec<P> {
    s.packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == P::ID).then_some(())?;
            P::decode(&mut r).ok()
        })
        .collect()
}

fn joined(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.ingest();
    let id = *s.game.views.keys().next().expect("player");
    (s, id)
}

// Runs a closure as plugin code in the main window.
fn main_window<R>(s: &TestServer, f: impl FnOnce() -> R) -> R {
    crate::world_access::bind(&s.game);
    let r = f();
    crate::world_access::unbind();
    r
}

#[test]
fn plugin_flags_reach_the_player_and_its_save() {
    let (mut s, id) = joined("pp-flags");
    write(&s, id, rec::FIRE, 100);
    write(&s, id, rec::FREEZE, 50);
    write(&s, id, rec::MAX_AIR, 400);
    write(&s, id, rec::REGEN_SATURATED, 5);
    write(&s, id, rec::VISUAL_FIRE, 1);
    flag(&s, id, bit::INVULNERABLE, true);
    flag(&s, id, bit::GLOWING, true);
    flag(&s, id, bit::SILENT, true);
    flag(&s, id, bit::NO_GRAVITY, true);
    player_call(&s, id, sub::NAME_SET, |w| {
        w.str(r#"{"text":"Hero"}"#);
    });
    s.game.apply_player_ops();
    let e = s.game.entities.get(id).expect("player");
    let p = e.player().expect("player");
    assert_eq!(p.survival.fire_ticks, 100);
    assert_eq!(p.survival.frozen_ticks, 50);
    assert_eq!(p.plugin.max_air, 400);
    assert_eq!(p.plugin.regen[0], 5);
    assert!(p.plugin.invulnerable && p.plugin.glowing);
    assert!(e.no_gravity);
    let flags = match e.meta.get(0) {
        Some(magnetite_protocol::types::MetaValue::Byte(b)) => *b,
        _ => 0,
    };
    assert!(flags & (1 << 6) != 0, "the glowing outline shows");
    assert!(flags & 1 != 0, "the visual fire shows");
    let tag = crate::storage::player_to_nbt(e).expect("save");
    for key in [
        "Invulnerable",
        "Glowing",
        "Silent",
        "NoGravity",
        "HasVisualFire",
    ] {
        assert_eq!(tag.get(key).and_then(Tag::as_i64), Some(1), "{key} saved");
    }
    assert_eq!(
        tag.get("Bukkit.MaxAirSupply").and_then(Tag::as_i64),
        Some(400)
    );
    assert!(tag.get("CustomName").is_some());
    // A rejoin reads the flags back from the save.
    let e = s.game.entities.get_mut(id).expect("player");
    if let Some(p) = e.player_mut() {
        p.plugin = Default::default();
    }
    crate::plugin_player::load(e, &tag);
    let p = e.player().expect("player");
    assert!(p.plugin.invulnerable && p.plugin.glowing);
    assert_eq!(p.plugin.max_air, 400);
    assert_eq!(p.plugin.visual_fire, 1);
}

#[test]
fn reads_answer_live_and_show_queued_writes() {
    let (mut s, id) = joined("pp-reads");
    if let Some(st) = s.game.entities.get_mut(id).and_then(crate::survival::state) {
        st.air = 123;
        st.fire_ticks = 7;
    }
    let read = |s: &TestServer| -> Vec<i64> {
        let out = main_window(s, || player_call(s, id, sub::READ, |_| {}));
        let mut r = WireReader::new(&out);
        (0..rec::LEN).map(|_| r.long().unwrap_or(0)).collect()
    };
    let r = read(&s);
    assert_eq!(r[rec::AIR as usize], 123);
    assert_eq!(r[rec::FIRE as usize], 7);
    assert_eq!(r[rec::MAX_NO_DAMAGE as usize], 20);
    assert!(r[rec::FLAGS as usize] & bit::CAN_PICKUP != 0);
    write(&s, id, rec::ARROWS, 3);
    flag(&s, id, bit::INVISIBLE, true);
    let r = read(&s);
    assert_eq!(
        r[rec::ARROWS as usize],
        3,
        "a queued write shows before it applies"
    );
    assert!(r[rec::FLAGS as usize] & bit::SHOWS_INVISIBLE != 0);
    // Off the main window the last live answer comes back.
    let out = player_call(&s, id, sub::READ, |_| {});
    let mut rr = WireReader::new(&out);
    rr.long();
    rr.long();
    assert_eq!(rr.long(), Some(123));
    s.game.apply_player_ops();
    let e = s.game.entities.get(id).expect("player");
    assert!(matches!(
        e.meta
            .get(magnetite_data::entity_data::living_entity::DATA_ARROW_COUNT_ID.index),
        Some(magnetite_protocol::types::MetaValue::Int(3))
    ));
    s.drain();
}

#[test]
fn the_invulnerable_flag_stops_all_but_bypassing_damage() {
    let (mut s, id) = joined("pp-invul");
    flag(&s, id, bit::INVULNERABLE, true);
    s.game.apply_player_ops();
    let e = s.game.entities.get_mut(id).expect("player");
    let mut fx = Vec::new();
    let tick = 100;
    assert!(!crate::survival::damage::hurt_simple(
        e,
        &DamageSource::named("generic"),
        5.0,
        tick,
        &mut fx
    ));
    assert_eq!(e.player().expect("p").survival.health, 20.0);
    assert!(crate::survival::damage::hurt_simple(
        e,
        &DamageSource::out_of_world(),
        5.0,
        tick,
        &mut fx
    ));
    assert_eq!(e.player().expect("p").survival.health, 15.0);
    s.drain();
}

#[test]
fn cooldowns_work_by_item_and_by_group() {
    let (mut s, id) = joined("pp-cool");
    s.drain();
    for (group, ticks) in [("minecraft:ender_pearl", 40), ("plugin:dash", 10)] {
        player_call(&s, id, sub::COOLDOWN_SET, |w| {
            w.str(group).int(ticks);
        });
    }
    s.game.apply_player_ops();
    let left = |s: &TestServer, group: &str| {
        let out = main_window(s, || {
            player_call(s, id, sub::COOLDOWN_GET, |w| {
                w.str(group);
            })
        });
        WireReader::new(&out).int().unwrap_or(-1)
    };
    assert_eq!(left(&s, "minecraft:ender_pearl"), 40);
    assert_eq!(left(&s, "plugin:dash"), 10);
    assert_eq!(left(&s, "minecraft:snowball"), 0);
    let packets: Vec<magnetite_protocol::packets::play::Cooldown> = sent(&mut s);
    assert!(
        packets
            .iter()
            .any(|c| c.group == "minecraft:ender_pearl" && c.duration == 40)
    );
}

#[test]
fn statistics_change_online_and_in_the_stats_file() {
    let (s, id) = joined("pp-stats");
    let stat = |s: &TestServer, op: i32, target: &dyn Fn(&mut WireWriter), amount: Option<i32>| {
        let mut w = WireWriter::new();
        w.int(op);
        target(&mut w);
        w.str("minecraft:custom").str("minecraft:jump");
        if let Some(a) = amount {
            w.int(a);
        }
        let bytes = w.finish();
        let mut out = WireWriter::new();
        main_window(s, || {
            s.game
                .host
                .plugin_stat(&mut WireReader::new(&bytes), &mut out)
        })
        .expect("stat call");
        WireReader::new(&out.finish()).int()
    };
    let online = |w: &mut WireWriter| {
        w.int(0).int(id);
    };
    stat(&s, crate::plugin_stats::sub::SET, &online, Some(7));
    assert_eq!(
        stat(&s, crate::plugin_stats::sub::GET, &online, None),
        Some(7),
        "a queued write shows at once"
    );
    let mut s = s;
    s.game.apply_player_ops();
    let jump = magnetite_data::registries::CUSTOM_STAT
        .id("minecraft:jump")
        .expect("jump") as i32;
    let e = s.game.entities.get(id).expect("player");
    assert_eq!(
        e.player()
            .expect("p")
            .stats
            .get(crate::stats::Kind::Custom, jump),
        7
    );
    let far = uuid::Uuid::from_u128(0x1234_5678);
    let offline = |w: &mut WireWriter| {
        w.int(1)
            .long((far.as_u128() >> 64) as i64)
            .long(far.as_u128() as i64);
    };
    stat(&s, crate::plugin_stats::sub::SET, &offline, Some(11));
    crate::textsave::flush();
    assert_eq!(
        stat(&s, crate::plugin_stats::sub::GET, &offline, None),
        Some(11)
    );
}

// The bytes of the player file and the advancements and the statistics of the first player.
fn player_files(s: &TestServer) -> [Option<Vec<u8>>; 3] {
    let uuid = magnetite_net::offline_uuid("p0");
    [
        format!("data/{uuid}.dat"),
        format!("advancements/{uuid}.json"),
        format!("stats/{uuid}.json"),
    ]
    .map(|name| std::fs::read(s.game.store.root.join("players").join(name)).ok())
}

// Joins and changes everything about the first player and leaves.
fn visit(s: &mut TestServer, level: i32, advancement: &str) {
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("player");
    s.tick();
    s.game
        .run_command(None, &format!("experience set p0 {level} levels"));
    s.game
        .run_command(None, &format!("advancement grant p0 only {advancement}"));
    s.tick();
    let e = s.game.entities.get_mut(id).expect("player");
    crate::stats::custom(e, "minecraft:jump", level);
    s.game.save_player(id);
    s.game.quit(id);
    s.game.store.flush();
}

#[test]
fn each_kind_of_player_file_can_stay_unwritten() {
    use crate::config::SavingSettings;
    let mut s = TestServer::with_config("pp-unsaved", |c| {
        c.saving = SavingSettings {
            player_data: false,
            advancements: false,
            stats: false,
        };
    });
    visit(&mut s, 1, "minecraft:story/root");
    assert_eq!(player_files(&s), [None, None, None], "nothing is written");
    s.game.store.saving = SavingSettings::default();
    visit(&mut s, 2, "minecraft:story/root");
    let mut before = player_files(&s);
    assert!(before.iter().all(Option::is_some), "everything is written");
    for (off, advancement) in ["nether/root", "end/root", "adventure/root"]
        .into_iter()
        .enumerate()
    {
        s.game.store.saving = SavingSettings {
            player_data: off != 0,
            advancements: off != 1,
            stats: off != 2,
        };
        visit(&mut s, 3 + off as i32, &format!("minecraft:{advancement}"));
        let after = player_files(&s);
        for kind in 0..3 {
            let same = before[kind] == after[kind];
            assert_eq!(same, kind == off, "file {kind} with {off} turned off");
        }
        before = after;
    }
}

#[test]
fn plugins_leave_unsaved_statistics_alone() {
    let (mut s, _) = joined("pp-unsaved-stats");
    s.game.store.saving.stats = false;
    let far = uuid::Uuid::from_u128(0x1234_5679);
    let mut w = WireWriter::new();
    w.int(crate::plugin_stats::sub::SET)
        .int(1)
        .long((far.as_u128() >> 64) as i64)
        .long(far.as_u128() as i64)
        .str("minecraft:custom")
        .str("minecraft:jump")
        .int(11);
    let bytes = w.finish();
    main_window(&s, || {
        let mut out = WireWriter::new();
        s.game
            .host
            .plugin_stat(&mut WireReader::new(&bytes), &mut out)
    })
    .expect("stat call");
    crate::textsave::flush();
    let file = s.game.store.root.join(format!("players/stats/{far}.json"));
    assert!(!file.exists());
}

#[test]
fn client_packets_go_out_at_once() {
    let (mut s, id) = joined("pp-client");
    s.drain();
    let client = |s: &TestServer, op: i32, body: &dyn Fn(&mut WireWriter)| {
        let mut w = WireWriter::new();
        w.int(id).int(op);
        body(&mut w);
        let bytes = w.finish();
        s.game
            .host
            .plugin_client(&mut WireReader::new(&bytes))
            .expect("client call");
    };
    client(&s, crate::plugin_client::sub::SIGN, &|w| {
        w.int(1).int(64).int(2).str("minecraft:sign");
        for line in [r#"{"text":"a"}"#, "", "", ""] {
            w.str(line);
        }
        w.str("red").int(1);
    });
    client(&s, crate::plugin_client::sub::BLOCK_DAMAGE, &|w| {
        w.int(99).int(1).int(64).int(2).int(4);
    });
    let signs: Vec<magnetite_protocol::packets::play::BlockEntityData> = sent(&mut s);
    assert_eq!(signs.len(), 1);
    let Tag::Compound(c) = &signs[0].tag else {
        panic!("sign data");
    };
    let front = c
        .get("front_text")
        .and_then(Tag::as_compound)
        .expect("front");
    assert_eq!(front.get("color").and_then(Tag::as_str), Some("red"));
    client(&s, crate::plugin_client::sub::BLOCK_DAMAGE, &|w| {
        w.int(99).int(1).int(64).int(2).int(4);
    });
    let cracks: Vec<magnetite_protocol::packets::play::BlockDestruction> = sent(&mut s);
    assert_eq!(cracks.len(), 1);
    assert_eq!((cracks[0].id, cracks[0].progress), (99, 4));
}

#[test]
fn a_plugin_time_survives_the_world_clock() {
    let (mut s, id) = joined("pp-time");
    let mut w = WireWriter::new();
    w.int(id)
        .int(crate::plugin_client::sub::TIME)
        .int(0)
        .long(6000);
    let bytes = w.finish();
    s.game
        .host
        .plugin_client(&mut WireReader::new(&bytes))
        .expect("time");
    s.drain();
    s.game.world.changed |= magnetite_command::server::changed::TIME;
    s.game.apply_world_changes();
    let times: Vec<magnetite_protocol::packets::play::SetTime> = sent(&mut s);
    assert_eq!(times.len(), 1);
    assert_eq!(times[0].clocks[0].total_ticks, 6000);
    assert_eq!(times[0].clocks[0].rate, 0.0, "a fixed time does not run");
}

#[test]
fn station_menus_open_like_the_block_menus() {
    let (mut s, id) = joined("pp-menu");
    let mut w = WireWriter::new();
    w.int(200).str("").int(0).int(64).int(0).int(0);
    // The menu record a plugin sends.
    let p = s
        .game
        .entities
        .get_mut(id)
        .and_then(|e| e.player_mut())
        .expect("player");
    p.menus.queue_plugin(3, w.finish());
    s.tick();
    s.tick();
    let opened: Vec<magnetite_protocol::packets::play::OpenScreen> = sent(&mut s);
    let crafting = magnetite_inventory::Kind::Crafting.menu_id();
    assert!(
        opened.iter().any(|o| o.menu == crafting),
        "the crafting menu opened"
    );
}

#[test]
fn actions_swing_and_send_entity_events() {
    let (mut s, id) = joined("pp-act");
    s.drain();
    player_call(&s, id, sub::ACTION, |w| {
        w.int(act::ENTITY_EVENT).int(1).long(2).bytes(&[]);
    });
    s.game.apply_player_ops();
    let events: Vec<magnetite_protocol::packets::play::EntityEvent> = sent(&mut s);
    assert!(events.iter().any(|e| e.entity_id == id && e.event == 2));
}

#[test]
fn the_tick_manager_follows_plugin_writes() {
    let (mut s, _) = joined("pp-tick");
    let call = |s: &TestServer, body: &dyn Fn(&mut WireWriter)| {
        let mut w = WireWriter::new();
        body(&mut w);
        let bytes = w.finish();
        let mut out = WireWriter::new();
        main_window(s, || {
            s.game
                .host
                .plugin_server(&mut WireReader::new(&bytes), &mut out)
        })
        .expect("server call");
        out.finish()
    };
    call(&s, &|w| {
        w.int(crate::plugin_server::sub::TICK_SET)
            .int(crate::plugin_server::tick::RATE)
            .long(i64::from(10f32.to_bits()));
    });
    let out = call(&s, &|w| {
        w.int(crate::plugin_server::sub::TICK_GET);
    });
    let rate = WireReader::new(&out)
        .long()
        .map(|v| f32::from_bits(v as u32));
    assert_eq!(rate, Some(10.0), "the queued rate shows at once");
    s.game.apply_server_ops();
    assert_eq!(s.game.world.cmd.tick.rate, 10.0);
}

#[test]
fn plugin_advancements_join_the_registry_and_the_bukkit_pack() {
    let (s, _) = joined("pp-adv");
    let json = r#"{"criteria":{"go":{"trigger":"minecraft:impossible"}},"display":{"icon":{"id":"minecraft:stone"},"title":"Go","description":"Go"}}"#;
    let mut w = WireWriter::new();
    w.int(crate::plugin_server::sub::ADVANCEMENT_LOAD)
        .int(1)
        .int(1)
        .str("plugin:go")
        .str(json);
    let bytes = w.finish();
    // Other tests replace the shared registry at any time.
    let joined = (0..50).any(|_| {
        let mut out = WireWriter::new();
        main_window(&s, || {
            s.game
                .host
                .plugin_server(&mut WireReader::new(&bytes), &mut out)
        })
        .expect("load");
        let out = out.finish();
        let mut r = WireReader::new(&out);
        let loaded = r.int() == Some(1) && r.str() == Some("plugin:go");
        let map = &magnetite_command::advancement::registry().map;
        loaded && map.contains_key("plugin:go")
    });
    assert!(joined, "the registry has the advancement");
    let file = s
        .game
        .store
        .root
        .join("datapacks/bukkit/data/plugin/advancement/go.json");
    assert!(
        file.exists(),
        "a persisted advancement lands in the bukkit pack"
    );
    assert!(
        s.game
            .store
            .root
            .join("datapacks/bukkit/pack.mcmeta")
            .exists()
    );
}

#[test]
fn plugins_change_server_settings_and_read_registry_data() {
    use crate::plugin_server::{setting, sub};
    let mut s = TestServer::new("plugin-settings");
    let call = |s: &TestServer, request: WireWriter| {
        let mut out = WireWriter::new();
        s.game
            .host
            .plugin_server(&mut WireReader::new(&request.finish()), &mut out)
            .expect("an answer");
        out.finish()
    };
    let ask = |s: &TestServer, field: i32, value: i32| {
        let mut w = WireWriter::new();
        w.int(sub::SETTINGS).int(field).int(value);
        let out = call(s, w);
        let mut r = WireReader::new(&out);
        (r.int(), r.int(), r.int())
    };
    let before = ask(&s, setting::NONE, 0);
    assert_eq!((before.1, before.2), (Some(0), Some(0)));
    assert_eq!(ask(&s, setting::MAX_PLAYERS, 77).0, Some(77));
    ask(&s, setting::WHITELIST, 1);
    assert_eq!(
        ask(&s, setting::ENFORCE_WHITELIST, 1),
        (Some(77), Some(1), Some(1))
    );
    s.game.apply_server_ops();
    assert_eq!(s.game.config.max_players, 77);
    assert!(s.game.config.white_list && s.game.config.enforce_whitelist);
    assert_eq!(
        ask(&s, setting::NONE, 0),
        (Some(77), Some(1), Some(1)),
        "the game keeps the settings"
    );

    let mut w = WireWriter::new();
    w.int(sub::ENTRY).str("worldgen/structure");
    w.str("minecraft:igloo");
    let out = call(&s, w);
    let json = WireReader::new(&out).str().expect("a text").to_owned();
    assert!(json.contains("\"type\":\"minecraft:igloo\""));
}

#[test]
fn registry_entries_answer_with_their_vanilla_data() {
    use crate::plugin_server::sub;
    let s = TestServer::new("server-entries");
    let entry = |registry: &str, key: &str| {
        let mut w = WireWriter::new();
        w.int(sub::ENTRY).str(registry).str(key);
        let mut out = WireWriter::new();
        s.game
            .host
            .plugin_server(&mut WireReader::new(&w.finish()), &mut out)
            .expect("an answer");
        let out = out.finish();
        let text = WireReader::new(&out).str().expect("a text").to_owned();
        serde_json::from_str::<serde_json::Value>(&text).unwrap_or_default()
    };
    let speed = entry("mob_effect", "minecraft:speed");
    assert_eq!(speed["category"], "BENEFICIAL");
    assert_eq!(speed["instant"], false);
    assert_eq!(entry("attribute", "minecraft:max_health")["default"], 20.0);
    assert_eq!(
        entry("item", "minecraft:lava_bucket")["remainder"],
        "minecraft:bucket"
    );
    assert_eq!(
        entry("game_rule", "minecraft:max_entity_cramming")["default"],
        24
    );
    assert_eq!(
        entry("point_of_interest_type", "minecraft:meeting")["max_tickets"],
        32
    );
    let bell = magnetite_block::state::default_of("minecraft:bell");
    let states = &entry("point_of_interest_type", "minecraft:meeting")["states"];
    assert!(states.as_array().is_some_and(|s| s.contains(&bell.into())));
    assert_eq!(entry("enchantment", "minecraft:sharpness")["max_level"], 5);
    assert!(entry("mob_effect", "minecraft:nothing").is_null());
}

#[test]
fn state_facts_tell_support_light_and_map_colors() {
    use crate::plugin_server::sub;
    let s = TestServer::new("server-state-facts");
    let mut w = WireWriter::new();
    w.int(sub::STATES);
    let mut out = WireWriter::new();
    s.game
        .host
        .plugin_server(&mut WireReader::new(&w.finish()), &mut out)
        .expect("an answer");
    let out = out.finish();
    let mut r = WireReader::new(&out);
    let mut ints = || r.int().expect("int") as u32;
    let colors: Vec<u32> = (0..64).map(|_| ints()).collect();
    let states: Vec<u32> = (0..ints()).map(|_| ints()).collect();
    assert_eq!(states.len() as u32, magnetite_data::blocks::STATE_COUNT);
    let of = |name: &str| states[magnetite_block::state::default_of(name) as usize];
    let full_top = 1 << 3;
    assert!(of("minecraft:stone") & full_top != 0);
    assert!(of("minecraft:torch") & full_top == 0);
    assert_eq!(of("minecraft:glowstone") >> 20 & 15, 15);
    assert!(of("minecraft:grass_block") >> 19 & 1 == 1);
    assert!(of("minecraft:stone") >> 19 & 1 == 0);
    assert_eq!(
        colors[(of("minecraft:grass_block") >> 24) as usize] & 0xFF_FF_FF,
        0x7F_B2_38
    );
}
