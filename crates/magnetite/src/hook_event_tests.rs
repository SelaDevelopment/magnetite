// World hook events through the Java bridge on tile workers and the Server thread.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_entity::DamageSource;
use magnetite_protocol::packets::play::{self, Inbound, SystemChat, UseItemOn};
use magnetite_protocol::types::BlockPos;
use magnetite_protocol::{Decode, Packet};
use magnetite_world::ChunkPos;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type Pos = [i32; 3];

// System chat texts player i got since the last look.
fn chat(s: &mut TestServer, i: usize) -> Vec<String> {
    let mut out = Vec::new();
    for b in s.packets(i) {
        let mut r = b.as_slice();
        if magnetite_protocol::read_varint(&mut r).ok() == Some(SystemChat::ID)
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            out.push(magnetite_command::lang::render(&c.message));
        }
    }
    out
}

// Runs a player command and ticks until a reply starts with the prefix.
pub(super) fn command(s: &mut TestServer, id: i32, line: &str, prefix: &str) -> String {
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand(line.into()));
    let start = Instant::now();
    let mut heard = Vec::new();
    while start.elapsed() < Duration::from_secs(20) {
        s.tick();
        for l in chat(s, 0) {
            if l.starts_with(prefix) {
                return l;
            }
            heard.push(l);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no reply to {line}, heard {heard:?}");
}

fn state_at(s: &TestServer, pos: Pos) -> u32 {
    let Some(cell) = s.game.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4)) else {
        return 0;
    };
    // Safe because this runs on the tick thread outside the stages.
    let c = unsafe { cell.get() };
    c.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize)
}

fn name_at(s: &TestServer, pos: Pos) -> &'static str {
    magnetite_block::state::name(state_at(s, pos))
}

pub(super) fn ticks(s: &mut TestServer, n: usize) {
    for _ in 0..n {
        s.tick();
    }
}

pub(super) fn spot(p: Pos) -> String {
    format!("{} {} {}", p[0], p[1], p[2])
}

// Right clicks the top face of a block with the main hand, like a client, then runs a tick.
pub(super) fn click(s: &mut TestServer, pid: i32, at: Pos) {
    let p = UseItemOn {
        hand: 0,
        pos: BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = p.to_bytes();
    let mut r = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut r).expect("packet id");
    s.game.views[&pid]
        .link
        .inbound
        .push(Inbound::Other(id, r.to_vec()));
    s.tick();
}

#[test]
fn world_hook_events_reach_plugins() {
    if !crate::game::test_server::own_jvm_process(module_path!(), "world_hook_events_reach_plugins")
    {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("hook event");
    let mut s = TestServer::with_config("hook-events", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    let Some(bridge) = s.game.bridge else {
        panic!("the bridge did not start");
    };
    s.join(0, 1, false);
    ticks(&mut s, 5);
    let id = *s.game.views.keys().next().expect("p0 joined");
    // The client confirmed the join teleport, so its clicks count.
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    s.drain();
    command(&mut s, id, "mt hooks on", "hooks on");
    let feet = s
        .game
        .entities
        .get(id)
        .map(|e| e.pos)
        .expect("player position");
    let f = [
        feet.x.floor() as i32,
        feet.y.floor() as i32,
        feet.z.floor() as i32,
    ];

    // An old fire on stone goes out in its block tick on a tile worker, unless a listener cancels.
    let stone = [f[0] + 2, f[1] + 4, f[2]];
    let fire = [stone[0], stone[1] + 1, stone[2]];
    s.game
        .run_command(None, &format!("setblock {} minecraft:stone", spot(stone)));
    s.game.run_command(
        None,
        &format!("setblock {} minecraft:fire[age=5]", spot(fire)),
    );
    ticks(&mut s, 80);
    assert_eq!(
        name_at(&s, fire),
        "minecraft:fire",
        "the fade was cancelled"
    );

    // A monitor listener only watches, so lamp updates queue and reach Java in the tick batch.
    let lamp = [f[0] - 2, f[1] + 4, f[2]];
    let power = [lamp[0] - 1, lamp[1], lamp[2]];
    s.game.run_command(
        None,
        &format!("setblock {} minecraft:redstone_lamp", spot(lamp)),
    );
    s.game.run_command(
        None,
        &format!("setblock {} minecraft:redstone_block", spot(power)),
    );
    ticks(&mut s, 2);
    let lit = state_at(&s, lamp);
    assert!(
        magnetite_block::state::flag(lit, "lit"),
        "watching cancels nothing"
    );

    // Flint and steel on the ground asks the ignite event in the player stage, and a cancel stays.
    s.game.run_command(
        None,
        "item replace entity p0 weapon.mainhand with minecraft:flint_and_steel",
    );
    let ground = [f[0] + 1, f[1] - 1, f[2] + 1];
    let above = [ground[0], ground[1] + 1, ground[2]];
    click(&mut s, id, ground);
    assert_eq!(
        name_at(&s, above),
        "minecraft:air",
        "the ignite was cancelled"
    );

    // The weather command asks the weather event on the Server thread, and a cancel keeps it clear.
    assert!(!s.game.world.weather.raining);
    s.game.run_command(None, "weather rain");
    ticks(&mut s, 1);
    assert!(!s.game.world.weather.raining, "the cancel keeps the flag");
    assert!(s.game.world.weather.rain_time > 0, "the timers still apply");

    // Effect commands ask the potion effect event, which stops speed and lets haste through.
    s.game
        .run_command(None, "effect give p0 minecraft:speed 30");
    s.game
        .run_command(None, "effect give p0 minecraft:haste 30");
    let me = s.game.entities.get_mut(id).expect("player");
    assert!(!crate::survival::effects::has_effect(me, "minecraft:speed"));
    assert!(crate::survival::effects::has_effect(me, "minecraft:haste"));

    // A summoned item asks the item spawn event, and the listener turns dirt into diamonds.
    let drop_at = [f[0] + 3, f[1] + 2, f[2] - 3];
    s.game.run_command(
        None,
        &format!(
            "summon minecraft:item {} {{Item:{{id:\"minecraft:dirt\",count:2}}}}",
            spot(drop_at)
        ),
    );
    let mut items = Vec::new();
    for e in s.game.entities.ids() {
        if let Some(i) = s.game.entities.get_mut(e).and_then(|e| e.item()) {
            items.push((
                magnetite_block::items::stack::item_name(i.stack.item),
                i.stack.count,
            ));
        }
    }
    assert!(
        items.contains(&("minecraft:diamond", 2)),
        "the changed stack spawned, {items:?}"
    );

    // A cancelled vehicle create leaves no boat behind.
    let boat_at = [f[0] as f64 - 3.5, f64::from(f[1]), f[2] as f64 + 3.5];
    assert_eq!(s.game.summon("minecraft:oak_boat", boat_at), None);

    // A bolt on normal difficulty asks the strike event, then the ignite event for its fire.
    s.game.run_command(None, "difficulty normal");
    let struck = [f[0] - 5, f[1], f[2] - 5];
    s.game.run_command(
        None,
        &format!(
            "summon minecraft:lightning_bolt {} {} {}",
            f64::from(struck[0]) + 0.5,
            struck[1],
            f64::from(struck[2]) + 0.5
        ),
    );
    assert_eq!(
        name_at(&s, struck),
        "minecraft:air",
        "the bolt fire was cancelled"
    );

    let dump = command(&mut s, id, "mt hooks", "hooks ");
    let seen: Vec<&str> = dump.trim_start_matches("hooks ").split(" | ").collect();
    for want in [
        format!("fade fire {} to AIR", spot(fire)),
        format!("physics lamp {} from {}", spot(lamp), spot(power)),
        format!("ignite FLINT_AND_STEEL {}", spot(above)),
        "weather true COMMAND".to_owned(),
        "item DIRT".to_owned(),
        "effect ADDED COMMAND speed".to_owned(),
        "effect ADDED COMMAND haste".to_owned(),
        "vehicle create OAK_BOAT".to_owned(),
        "lightning COMMAND".to_owned(),
        format!("ignite LIGHTNING {}", spot(struck)),
    ] {
        assert!(seen.iter().any(|l| *l == want), "{want} in {seen:?}");
    }

    bridge.shutdown();
    drop(alive);
}

// Sends a play packet like a client would, the id first.
fn send(s: &mut TestServer, pid: i32, bytes: Vec<u8>) {
    let mut r = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut r).expect("packet id");
    s.game.views[&pid]
        .link
        .inbound
        .push(Inbound::Other(id, r.to_vec()));
}

pub(super) fn alive(s: &mut TestServer, kind: &str) -> Vec<i32> {
    let ids = s.game.entities.ids();
    ids.into_iter()
        .filter(|&id| {
            s.game
                .entities
                .get(id)
                .is_some_and(|e| e.kind.name == kind && e.is_alive() && !e.removed)
        })
        .collect()
}

fn arrows(s: &mut TestServer, pid: i32) -> i32 {
    let e = s.game.entities.get_mut(pid).expect("player");
    let p = e.player().expect("player state");
    p.inventory
        .slots
        .iter()
        .filter(|i| magnetite_block::items::stack::item_name(i.item) == "minecraft:arrow")
        .map(|i| i.count)
        .sum()
}

#[test]
fn life_hook_events_reach_plugins() {
    if !crate::game::test_server::own_jvm_process(module_path!(), "life_hook_events_reach_plugins")
    {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive_tx = watchdog("life hook");
    let mut s = TestServer::with_config("life-hooks", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    let Some(bridge) = s.game.bridge else {
        panic!("the bridge did not start");
    };
    s.join(0, 1, false);
    ticks(&mut s, 5);
    let id = *s.game.views.keys().next().expect("p0 joined");
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    s.drain();
    command(&mut s, id, "mt hooks life", "hooks life");
    // Natural spawns would muddle the counts below.
    s.game.run_command(None, "gamerule spawn_mobs false");
    let feet = s.game.entities.get(id).map(|e| e.pos).expect("feet");
    let at = |dx: f64, dz: f64| [feet.x + dx, feet.y, feet.z + dz];

    // Breeding fires on the Server thread, and removing experience still lets the calf come.
    let herd = alive(&mut s, "minecraft:cow").len();
    let a = s.game.summon("minecraft:cow", at(4.0, 4.0)).unwrap();
    let b = s.game.summon("minecraft:cow", at(4.5, 4.0)).unwrap();
    for cow in [a, b] {
        if let Some(m) = s.game.entities.get_mut(cow).and_then(|e| e.mob_mut()) {
            m.x.love = 600;
        }
    }
    s.game.breed(a, b);
    assert_eq!(
        alive(&mut s, "minecraft:cow").len(),
        herd + 3,
        "the calf came"
    );
    assert!(alive(&mut s, "minecraft:experience_orb").is_empty());

    // A cancelled tame keeps the wolf wild.
    let w = s.game.summon("minecraft:wolf", at(-4.0, 4.0)).unwrap();
    let wolf = s.game.entities.get(w).unwrap();
    assert!(crate::mobs::tame_cancelled(wolf, id));

    // Primed tnt asks on a tile worker, and the cancel leaves the floor whole.
    let floor = [
        feet.x.floor() as i32 + 6,
        feet.y.floor() as i32 - 1,
        feet.z.floor() as i32 - 6,
    ];
    s.game
        .run_command(None, &format!("setblock {} minecraft:stone", spot(floor)));
    s.game.run_command(
        None,
        &format!(
            "summon minecraft:tnt {} {} {} {{fuse:2}}",
            f64::from(floor[0]) + 0.5,
            floor[1] + 1,
            f64::from(floor[2]) + 0.5
        ),
    );
    ticks(&mut s, 5);
    assert!(
        alive(&mut s, "minecraft:tnt").is_empty(),
        "the tnt is used up"
    );
    assert_eq!(
        name_at(&s, floor),
        "minecraft:stone",
        "the blast was cancelled"
    );

    // A cod on land keeps its air while the listener cancels.
    let cod = s.game.summon("minecraft:cod", at(-6.0, -6.0)).unwrap();
    ticks(&mut s, 3);
    let air = s.game.entities.get(cod).map(|e| e.air_supply()).unwrap();
    assert_eq!(air, 300, "the air stayed");

    // New offers of a farmer ask the acquire event, which stops them all.
    let v = s.game.summon("minecraft:villager", at(6.0, 0.0)).unwrap();
    let e = s.game.entities.get_mut(v).unwrap();
    e.mob_mut().unwrap().x.trading.as_mut().unwrap().profession = "farmer".into();
    let (offers, _, _) = e.trade_offers().unwrap();
    assert!(offers.is_empty(), "every offer was cancelled");

    // A dying slime splits into the one cube the listener asks for.
    let slimes = alive(&mut s, "minecraft:slime").len();
    s.game.run_command(
        None,
        &format!(
            "summon minecraft:slime {} {} {} {{Size:1,Tags:[\"split\"]}}",
            feet.x - 6.0,
            feet.y,
            feet.z + 6.0
        ),
    );
    ticks(&mut s, 2);
    s.game
        .run_command(None, "kill @e[type=minecraft:slime,tag=split]");
    ticks(&mut s, 30);
    assert_eq!(
        alive(&mut s, "minecraft:slime").len(),
        slimes + 1,
        "one small slime"
    );

    // A move to another world asks the teleport event, which keeps the zombie home.
    let z = s.game.summon("minecraft:zombie", at(0.0, 6.0)).unwrap();
    let cause = crate::plugin_events::cause::COMMAND;
    assert_eq!(
        s.game.teleport_event(z, cause, 1, [0.5, 80.0, 0.5], None),
        None
    );

    // A door a zombie would break is its own event, and the listener keeps the door.
    let low = [floor[0], floor[1] + 1, floor[2] + 3];
    let high = [low[0], low[1] + 1, low[2]];
    for (p, half) in [(low, "lower"), (high, "upper")] {
        let line = format!("setblock {} minecraft:oak_door[half={half}]", spot(p));
        s.game.run_command(None, &line);
    }
    let from = state_at(&s, high);
    s.game
        .grief(magnetite_entity::mob::grief::Grief::BreakDoor {
            mob: z,
            pos: high,
            from,
        });
    assert_eq!(state_at(&s, high), from, "the door stands");

    // The damager is the entity that dealt the hit, and the source still knows who is behind it.
    let cow = s.game.summon("minecraft:cow", at(-4.0, -4.0)).unwrap();
    let archer = s.game.summon("minecraft:skeleton", at(-6.0, -4.0)).unwrap();
    let arrow = s
        .game
        .summon("minecraft:spectral_arrow", at(-5.0, -4.0))
        .unwrap();
    let tnt = s.game.summon("minecraft:tnt", at(-5.0, -5.0)).unwrap();
    let t = s.game.entities.get_mut(arrow).and_then(|e| e.thing_mut());
    t.expect("arrow data").owner = Some(archer);
    let here = magnetite_entity::Vec3::from_array(at(-5.0, -4.0));
    let shot = DamageSource::projectile("minecraft:arrow", Some(archer), false, here);
    let blast = DamageSource::explosion(
        DamageSource::kind_of("minecraft:explosion"),
        None,
        false,
        here,
    );
    s.game.hurt_entity(cow, blast.dealt_by(tnt), 0.5);
    s.game.hurt_entity(cow, shot.dealt_by(arrow), 1000.0);
    s.game
        .apply_effects(vec![magnetite_entity::Effect::HurtPlayer {
            id,
            src: DamageSource::mob_attack(archer, here),
            amount: 1.0,
        }]);
    for gone in [arrow, tnt, archer] {
        s.game.remove_entity(gone);
    }

    // Client options fire on the player stage, then the plugin reads every option back.
    let info = magnetite_protocol::packets::config::ClientInformation {
        language: "en_us".into(),
        view_distance: 9,
        chat_visibility: 1,
        chat_colors: true,
        skin_parts: 0x41,
        main_hand: 0,
        text_filtering: true,
        allows_listing: true,
        particle_status: 2,
    };
    s.game.views[&id]
        .link
        .inbound
        .push(Inbound::ClientInformation(info));
    ticks(&mut s, 2);
    let options = command(&mut s, id, "mt hooks options", "options ");
    assert_eq!(options, "options LEFT MINIMAL 9 65 SYSTEM true");

    // A plugin cooldown goes through the event with the plugin reason, read before more ticks pass.
    let reply = command(&mut s, id, "mt hooks cooldown", "cooldown ");
    assert_eq!(reply, "cooldown 9", "the listener raised it");
    let delay = s
        .game
        .entities
        .get_mut(id)
        .and_then(|e| crate::survival::state(e).map(|st| st.xp_delay));
    assert_eq!(delay, Some(9));

    // A cancelled arrow launch keeps the arrow in the inventory.
    s.game.run_command(
        None,
        "item replace entity p0 weapon.mainhand with minecraft:bow",
    );
    s.game.run_command(
        None,
        "item replace entity p0 hotbar.5 with minecraft:arrow 5",
    );
    let use_bow = play::UseItem {
        hand: play::EntityHand::Main,
        sequence: 2,
        yaw: 0.0,
        pitch: 0.0,
    };
    send(&mut s, id, use_bow.to_bytes());
    ticks(&mut s, 25);
    // Releasing fires the bow, dropping would throw it.
    let release = play::PlayerAction {
        action: play::player_action_kind::RELEASE_USE_ITEM,
        pos: BlockPos { x: 0, y: 0, z: 0 },
        face: 0,
        sequence: 3,
    };
    send(&mut s, id, release.to_bytes());
    ticks(&mut s, 2);
    assert_eq!(arrows(&mut s, id), 5, "the arrow stayed");
    assert!(alive(&mut s, "minecraft:arrow").is_empty());

    let dump = command(&mut s, id, "mt hooks", "hooks ");
    let seen: Vec<&str> = dump.trim_start_matches("hooks ").split(" | ").collect();
    for want in [
        "breed COW exp true",
        "tame WOLF by p0",
        "prime TNT 4.0 false",
        "air COD 299",
        "acquire VILLAGER",
        "split SLIME",
        "transform SPLIT 1",
        "teleport ZOMBIE to world_nether",
        "options en_us 9 LEFT MINIMAL 65 changed true",
        "cooldown PLUGIN 7",
        "launch ARROW",
        "door OAK_DOOR to AIR by ZOMBIE",
        "hit COW by TNT BLOCK_EXPLOSION behind none shot by none",
        "hit COW by SPECTRAL_ARROW PROJECTILE behind SKELETON shot by SKELETON",
        "death COW by SPECTRAL_ARROW",
        "hit PLAYER by SKELETON ENTITY_ATTACK behind SKELETON shot by none",
    ] {
        assert!(seen.contains(&want), "{want} in {seen:?}");
    }
    bridge.shutdown();
    drop(alive_tx);
}
