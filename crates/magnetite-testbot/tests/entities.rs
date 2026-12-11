// Entity tests against an in process server, summon, tracking, combat, drops, projectiles, dispensers, pistons and mounts.

use magnetite::Config;
use magnetite_data::blocks::by_name;
use magnetite_data::entity_data::sheep;
use magnetite_data::registries::{ENTITY_TYPE, ITEM};
use magnetite_protocol::types::MetaValue;
use magnetite_testbot::Bot;
use std::path::Path;
use std::time::{Duration, Instant};

// The advancement registry is shared by the process, so every server here loads the same pack.
const TRIGGERS: [&str; 1] = ["used_ender_eye"];

fn server_in(dir: &Path, flat: bool) -> magnetite::Handle {
    let pack = dir.join("world/datapacks/t");
    std::fs::create_dir_all(pack.join("data/t/advancement")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        r#"{"pack":{"description":"t","pack_format":99}}"#,
    )
    .unwrap();
    for t in TRIGGERS {
        let json = format!(
            r#"{{"criteria":{{"c":{{"trigger":"minecraft:{t}"}}}},"display":{{"icon":{{"id":"minecraft:stone"}},"title":"{t}","description":"d","background":"minecraft:gui/advancements/backgrounds/stone"}}}}"#
        );
        std::fs::write(pack.join(format!("data/t/advancement/{t}.json")), json).unwrap();
    }
    let level_type = if flat {
        "minecraft:flat"
    } else {
        "minecraft:normal"
    };
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: if flat { 4 } else { 2 },
        workers: 4,
        worldgen_threads: 2,
        plugins: false,
        level_seed: "12345".into(),
        server_dir: dir.to_owned(),
        level_type: level_type.into(),
        ..Config::default()
    })
    .expect("server starts")
}

fn server(name: &str) -> magnetite::Handle {
    server_in(&magnetite_testbot::temp_server_dir(name), true)
}

/// Connects a bot and makes it an operator, since summon and kill need level 2.
async fn op_bot(handle: &magnetite::Handle, name: &str) -> Bot {
    let mut bot = Bot::connect(handle.addr, name).await.unwrap();
    handle.command(&format!("op {name}"));
    bot.poll_for(Duration::from_millis(300)).await.unwrap();
    bot
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn item_id(name: &str) -> i32 {
    ITEM.id(name).unwrap() as i32
}

/// Item entities the bot has seen with a given item, removed or not.
fn items_seen(bot: &Bot, item: i32) -> Vec<i32> {
    let kind = ENTITY_TYPE.id("minecraft:item").unwrap() as i32;
    let mut ids: Vec<i32> = bot
        .kinds
        .iter()
        .filter(|&(id, &k)| k == kind && bot.item_of(*id).is_some_and(|s| s.item == item))
        .map(|(&id, _)| id)
        .collect();
    ids.sort_unstable();
    ids
}

/// Summons a mob next to the bot and hits it until the server removes it.
async fn hunt(bot: &mut Bot, kind: &str, height: f64) -> i32 {
    let before: Vec<i32> = bot.kinds.keys().copied().collect();
    bot.command(&format!("summon {kind} ~2 ~ ~")).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mob = loop {
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
        let ty = ENTITY_TYPE.id(&format!("minecraft:{kind}")).unwrap() as i32;
        let found = bot
            .kinds
            .iter()
            .find(|&(id, &k)| k == ty && !before.contains(id))
            .map(|(&id, _)| id);
        if let Some(id) = found {
            break id;
        }
        assert!(
            Instant::now() < deadline,
            "no AddEntity for the summoned {kind}"
        );
    };
    let deadline = Instant::now() + Duration::from_secs(45);
    while !bot.removed.contains(&mob) {
        assert!(Instant::now() < deadline, "{kind} never died");
        if let Some(p) = bot.others.get(&mob).copied() {
            bot.walk_near(p, 1.2, 0.8).await.unwrap();
            if bot.others.contains_key(&mob) {
                bot.attack(mob, height).await.unwrap();
            }
        }
        // Hits closer than ten ticks are absorbed by the hurt cooldown.
        bot.poll_for(Duration::from_millis(600)).await.unwrap();
    }
    mob
}

fn kind_id(name: &str) -> i32 {
    ENTITY_TYPE.id(&format!("minecraft:{name}")).unwrap() as i32
}

// Any entity of a kind the bot was ever told about, removed ones included.
fn seen(bot: &Bot, name: &str) -> Option<i32> {
    let k = kind_id(name);
    bot.kinds
        .iter()
        .filter(|&(_, &kind)| kind == k)
        .map(|(&id, _)| id)
        .min()
}

async fn wait_seen(bot: &mut Bot, names: &[&str], secs: u64) -> Option<i32> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(id) = names.iter().find_map(|n| seen(bot, n)) {
            return Some(id);
        }
        if Instant::now() > deadline {
            return None;
        }
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
    }
}

async fn settle(bot: &mut Bot, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
    }
}

fn meta_byte(bot: &Bot, id: i32, index: u8) -> Option<i8> {
    bot.meta.get(&id)?.iter().rev().find_map(|d| match d {
        magnetite_protocol::types::DataValue {
            index: i,
            value: magnetite_protocol::types::MetaValue::Byte(b),
        } if *i == index => Some(*b),
        _ => None,
    })
}

fn meta_int(bot: &Bot, id: i32, index: u8) -> Option<i32> {
    bot.meta.get(&id)?.iter().rev().find_map(|d| match d {
        magnetite_protocol::types::DataValue {
            index: i,
            value: magnetite_protocol::types::MetaValue::Int(v),
        } if *i == index => Some(*v),
        _ => None,
    })
}

// A cell three blocks east of the bot on the ground.
fn base(bot: &Bot) -> [i32; 3] {
    [
        bot.pos[0].floor() as i32 + 3,
        bot.pos[1].floor() as i32,
        bot.pos[2].floor() as i32,
    ]
}

async fn wait_for_entity(bot: &mut Bot, kind: &str) -> i32 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
        if let Some(id) = bot.entity_of_type(kind) {
            return id;
        }
        assert!(Instant::now() < deadline, "no {kind} was tracked");
    }
}

// Sets a dispenser facing east at a cell holding one stack.
async fn dispenser(bot: &mut Bot, at: [i32; 3], item: &str) {
    let [x, y, z] = at;
    bot.command(&format!("setblock {x} {y} {z} dispenser[facing=east]"))
        .await
        .unwrap();
    let cmd = format!(
        "data merge block {x} {y} {z} {{Items:[{{Slot:0b,id:\"minecraft:{item}\",count:1}}]}}"
    );
    bot.command(&cmd).await.unwrap();
}

async fn power(bot: &mut Bot, at: [i32; 3]) {
    let cmd = format!("setblock {} {} {} redstone_block", at[0], at[1], at[2] - 1);
    bot.command(&cmd).await.unwrap();
}

async fn until(bot: &mut Bot, secs: u64, mut done: impl FnMut(&Bot) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
        if done(bot) {
            return true;
        }
    }
    false
}

fn worn(bot: &Bot, id: i32, slot: u8) -> bool {
    bot.equipment
        .get(&id)
        .is_some_and(|l| l.iter().any(|(s, i)| *s == slot && !i.is_empty()))
}

async fn sneak(bot: &mut Bot, on: bool) {
    let mut v = Vec::new();
    magnetite_protocol::write_varint(
        &mut v,
        magnetite_data::packets::play::serverbound::PLAYER_INPUT,
    );
    v.push(if on { 0x20 } else { 0 });
    bot.send_raw(&v).await.unwrap();
}

// Feet block of the bot.
fn feet(bot: &Bot) -> [i32; 3] {
    [
        bot.pos[0].floor() as i32,
        bot.pos[1].floor() as i32,
        bot.pos[2].floor() as i32,
    ]
}

async fn run(bot: &mut Bot, cmd: &str) {
    bot.command(cmd).await.unwrap();
    bot.poll_for(Duration::from_millis(150)).await.unwrap();
}

fn heard(bot: &Bot, sound: &str) -> bool {
    bot.observed.sounds.iter().any(|s| s == sound)
}

// Items of a kind lying around, counted over the live item entities.
fn items_of(bot: &Bot, item: &str) -> i32 {
    let want = ITEM.id(item).unwrap() as i32;
    let kind = ENTITY_TYPE.id("minecraft:item").unwrap() as i32;
    bot.kinds
        .iter()
        .filter(|&(id, &k)| k == kind && !bot.removed.contains(id))
        .filter_map(|(&id, _)| bot.item_of(id).filter(|s| s.item == want))
        .map(|s| s.count)
        .sum()
}

fn state_with(block: &str, props: &[(&str, &str)]) -> i32 {
    by_name(block).unwrap().state_with(props).unwrap() as i32
}

fn kind(name: &str) -> i32 {
    ENTITY_TYPE.id(name).unwrap() as i32
}

fn all_of(bot: &Bot, name: &str) -> Vec<i32> {
    let k = kind(name);
    let mut v: Vec<i32> = bot
        .kinds
        .iter()
        .filter(|&(id, &t)| t == k && bot.others.contains_key(id))
        .map(|(&id, _)| id)
        .collect();
    v.sort_unstable();
    v
}

async fn wait_for(bot: &mut Bot, secs: u64, what: &str, mut ok: impl FnMut(&Bot) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !ok(bot) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}, chat {:?}",
            bot.chat
        );
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
    }
}

fn stat_used(bot: &Bot, item: &str) -> i32 {
    let t = magnetite_data::registries::STAT_TYPE
        .id("minecraft:used")
        .unwrap() as i32;
    let i = ITEM.id(item).unwrap() as i32;
    bot.observed.stats.get(&(t, i)).copied().unwrap_or(0)
}

#[test]
fn summoned_cow_moves_dies_and_drops_beef() {
    let handle = server("hunt");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Hunter").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let ground = bot.pos[1];

        // A cow summoned three blocks up falls and lands, so position updates must arrive.
        bot.command("summon cow ~2 ~3 ~").await.unwrap();
        bot.poll_for(Duration::from_secs(2)).await.unwrap();
        assert!(
            bot.chat.iter().any(|l| l == "Summoned new Cow"),
            "chat {:?}",
            bot.chat
        );
        let cow = bot
            .entity_of_type("minecraft:cow")
            .expect("AddEntity with the cow type");
        assert!(
            bot.moves.get(&cow).copied().unwrap_or(0) >= 2,
            "movement updates for the cow"
        );
        let landed = bot.others[&cow];
        assert!(
            (landed[1] - ground).abs() < 1e-6,
            "cow landed at {landed:?}, ground is {ground}"
        );
        let health = bot.meta[&cow]
            .iter()
            .find(|v| v.index == 9)
            .map(|v| v.value.clone());
        assert_eq!(
            health,
            Some(magnetite_protocol::types::MetaValue::Float(10.0))
        );

        // Ten hits of one damage kill it, each with a damage event.
        bot.removed.clear();
        let deadline = Instant::now() + Duration::from_secs(45);
        while !bot.removed.contains(&cow) {
            assert!(Instant::now() < deadline, "the cow never died");
            if let Some(p) = bot.others.get(&cow).copied() {
                bot.walk_near(p, 1.2, 0.8).await.unwrap();
                if bot.others.contains_key(&cow) {
                    bot.attack(cow, 1.4).await.unwrap();
                }
            }
            bot.poll_for(Duration::from_millis(600)).await.unwrap();
        }
        let hits = bot.damaged.iter().filter(|&&d| d == cow).count();
        assert_eq!(hits, 10, "damage events");
        assert!(
            bot.events.contains(&(cow, 3)),
            "death event, got {:?}",
            bot.events
        );
        assert!(bot.events.contains(&(cow, 60)), "death poof event");
        let dead = bot.meta[&cow]
            .iter()
            .find(|v| v.index == 9)
            .map(|v| v.value.clone());
        assert_eq!(dead, Some(magnetite_protocol::types::MetaValue::Float(0.0)));

        // Raw beef drops as an item entity and the bot collects it.
        let beef = item_id("beef");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let seen = items_seen(&bot, beef);
            assert!(
                !seen.is_empty() || Instant::now() < deadline,
                "no beef item entity"
            );
            if let Some(&item) = seen
                .iter()
                .find(|id| bot.taken.iter().any(|t| t.item_id == **id))
            {
                let t = bot.taken.iter().find(|t| t.item_id == item).unwrap();
                assert_eq!(t.collector_id, bot.entity_id);
                break;
            }
            assert!(Instant::now() < deadline, "beef was never picked up");
            if let Some(p) = seen.iter().find_map(|id| bot.others.get(id).copied()) {
                bot.walk_near(p, 0.2, 0.5).await.unwrap();
            }
            bot.poll_for(Duration::from_millis(300)).await.unwrap();
        }
        assert!(
            bot.inventory
                .values()
                .any(|s| s.item == beef && s.count >= 1),
            "beef in the inventory, got {:?}",
            bot.inventory
        );
    });
    handle.shutdown();
}

#[test]
fn pig_sheep_and_chicken_die_and_drop_loot() {
    let handle = server("farm");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Farmer").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        for (kind, height, health, drop) in [
            ("pig", 0.9, 10, "porkchop"),
            ("sheep", 1.3, 8, "mutton"),
            ("chicken", 0.7, 4, "chicken"),
        ] {
            let mob = hunt(&mut bot, kind, height).await;
            let hits = bot.damaged.iter().filter(|&&d| d == mob).count();
            assert_eq!(hits, health, "{kind} damage events");
            assert!(bot.events.contains(&(mob, 3)), "{kind} death event");
            bot.poll_for(Duration::from_millis(500)).await.unwrap();
            let id = item_id(drop);
            assert!(!items_seen(&bot, id).is_empty(), "{kind} dropped no {drop}");
        }
    });
    handle.shutdown();
}

#[test]
fn kill_command_removes_mobs_after_the_death_animation() {
    let handle = server("judge");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Judge").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        for kind in ["cow", "pig", "sheep", "chicken"] {
            bot.command(&format!("summon {kind} ~3 ~ ~3"))
                .await
                .unwrap();
        }
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let mobs: Vec<i32> = ["cow", "pig", "sheep", "chicken"]
            .iter()
            .map(|k| bot.entity_of_type(&format!("minecraft:{k}")).expect(k))
            .collect();
        bot.command("kill @e[type=pig]").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        assert!(
            bot.chat.iter().any(|l| l == "Killed Pig"),
            "chat {:?}",
            bot.chat
        );
        // The body stays for the twenty tick death animation before it is removed.
        assert!(!bot.removed.contains(&mobs[1]));
        bot.poll_for(Duration::from_millis(1500)).await.unwrap();
        assert!(bot.removed.contains(&mobs[1]));
        bot.command("kill @e").await.unwrap();
        bot.poll_for(Duration::from_secs(2)).await.unwrap();
        for m in &mobs {
            assert!(bot.removed.contains(m), "{m} removed");
        }
        // Killed mobs drop loot, which the kill at e then clears too.
        bot.command("kill @e").await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert!(bot.others.keys().all(|id| {
            bot.kinds.get(id)
                == ENTITY_TYPE
                    .id("minecraft:player")
                    .map(|v| v as i32)
                    .as_ref()
        }));
    });
    handle.shutdown();
}

#[test]
fn wind_charges_burst_open_doors_and_players_throw_them() {
    let handle = server("entity-ef-wind");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Gust").await;
        let p = bot.pos.map(|v| v.floor() as i32);
        let door = [p[0] + 3, p[1], p[2]];
        bot.command(&format!(
            "setblock {} {} {} minecraft:oak_door[half=upper]",
            door[0],
            door[1] + 1,
            door[2]
        ))
        .await
        .unwrap();
        bot.command(&format!(
            "setblock {} {} {} minecraft:oak_door[half=lower]",
            door[0], door[1], door[2]
        ))
        .await
        .unwrap();
        settle(&mut bot, 600).await;
        let closed = bot.blocks.get(&door).copied();
        assert!(closed.is_some(), "the door was placed");
        bot.command(&format!(
            "summon minecraft:wind_charge {} {} {} {{Motion:[0.0d,-0.5d,0.0d]}}",
            door[0] as f64 + 0.5,
            door[1] as f64 + 4.0,
            door[2] as f64 + 0.9
        ))
        .await
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while bot.blocks.get(&door).copied() == closed {
            assert!(
                Instant::now() < deadline,
                "the wind burst never toggled the door"
            );
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
        // A player throws one along the view.
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Gust minecraft:wind_charge 4")
            .await
            .unwrap();
        settle(&mut bot, 500).await;
        bot.pitch = 0.0;
        bot.yaw = 90.0;
        bot.use_item().await.unwrap();
        assert!(
            wait_seen(&mut bot, &["wind_charge"], 3).await.is_some(),
            "a thrown wind charge appears"
        );
        settle(&mut bot, 300).await;
        let left = bot.inventory.get(&0).map_or(0, |s| s.count);
        assert_eq!(left, 3, "one charge was used");
    });
    handle.shutdown();
}

#[test]
fn sulfur_cubes_spawn_swallow_and_explode() {
    let handle = server("entity-ef-sulfur");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Cube").await;
        bot.command("summon minecraft:sulfur_cube ~3 ~ ~").await.unwrap();
        let id = wait_seen(&mut bot, &["sulfur_cube"], 4).await.expect("a sulfur cube");
        settle(&mut bot, 300).await;
        assert_eq!(meta_int(&bot, id, 18), Some(2), "an adult cube is size two");
        // A lit tnt cube blows up after its fuse.
        bot.command("summon minecraft:sulfur_cube ~-4 ~ ~ {equipment:{body:{id:\"minecraft:tnt\",count:1}},NoAI:1b}")
            .await
            .unwrap();
        bot.command("give Cube minecraft:flint_and_steel").await.unwrap();
        settle(&mut bot, 800).await;
        let k = kind_id("sulfur_cube");
        let tnt_cube = *bot
            .kinds
            .iter()
            .filter(|&(&i, &kind)| kind == k && i != id)
            .map(|(i, _)| i)
            .next()
            .expect("the tnt cube");
        bot.interact_entity(tnt_cube).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        while meta_int(&bot, tnt_cube, 19).is_none_or(|f| f < 0) {
            assert!(Instant::now() < deadline, "the flint and steel never lit the cube");
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while !bot.removed.contains(&tnt_cube) {
            assert!(Instant::now() < deadline, "the lit cube never exploded");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn a_saved_sulfur_fuse_burns_on_after_a_restart() {
    let dir = magnetite_testbot::temp_server_dir("entity-ef-sulfur-fuse");
    let handle = server_in(&dir, true);
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Fuse").await;
        bot.command("summon minecraft:sulfur_cube ~5 ~ ~ {equipment:{body:{id:\"minecraft:tnt\",count:1}},NoAI:1b}")
            .await
            .unwrap();
        bot.command("give Fuse minecraft:flint_and_steel").await.unwrap();
        let id = wait_seen(&mut bot, &["sulfur_cube"], 4).await.expect("a sulfur cube");
        settle(&mut bot, 500).await;
        bot.interact_entity(id).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while meta_int(&bot, id, 19).is_none_or(|f| f < 0) {
            assert!(Instant::now() < deadline, "the cube was never lit");
            bot.poll_for(Duration::from_millis(50)).await.unwrap();
        }
    });
    handle.shutdown();
    let handle = server_in(&dir, true);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Fuse").await.unwrap();
        let id = wait_seen(&mut bot, &["sulfur_cube"], 6)
            .await
            .expect("the saved cube loads");
        let deadline = Instant::now() + Duration::from_secs(12);
        while !bot.removed.contains(&id) {
            assert!(Instant::now() < deadline, "the saved fuse never finished");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn nautiluses_mannequins_and_cushions_exist() {
    let handle = server("entity-ef-misc");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Sit").await;
        for kind in ["nautilus", "zombie_nautilus", "mannequin"] {
            bot.command(&format!("summon minecraft:{kind} ~2 ~ ~2"))
                .await
                .unwrap();
            assert!(
                wait_seen(&mut bot, &[kind], 4).await.is_some(),
                "{kind} can be summoned"
            );
        }
        bot.command("give Sit minecraft:white_cushion")
            .await
            .unwrap();
        settle(&mut bot, 500).await;
        let p = bot.pos.map(|v| v.floor() as i32);
        bot.use_item_on([p[0] + 2, p[1] - 1, p[2] - 2], 1, [0.5, 1.0, 0.5])
            .await
            .unwrap();
        let cushion = wait_seen(&mut bot, &["cushion"], 4)
            .await
            .expect("a placed cushion");
        bot.interact_entity(cushion).await.unwrap();
        settle(&mut bot, 500).await;
        assert!(!bot.removed.contains(&cushion));
    });
    handle.shutdown();
}

#[test]
fn elytra_glides_only_with_a_worn_glider_and_wears_it() {
    let handle = server("entity-ef-elytra");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Wing").await;
        bot.command("gamemode survival").await.unwrap();
        let start = bot.pos;
        let me = bot.entity_id;
        let air = [start[0], start[1] + 30.0, start[2]];
        let glide_cmd = |id: i32| {
            let mut v = Vec::new();
            magnetite_protocol::write_varint(
                &mut v,
                magnetite_data::packets::play::serverbound::PLAYER_COMMAND,
            );
            magnetite_protocol::write_varint(&mut v, id);
            magnetite_protocol::write_varint(&mut v, 6);
            magnetite_protocol::write_varint(&mut v, 0);
            v
        };
        // Without a glider nothing happens.
        bot.move_to(air, false).await.unwrap();
        bot.send_raw(&glide_cmd(me)).await.unwrap();
        settle(&mut bot, 500).await;
        assert!(
            meta_byte(&bot, me, 0).is_none_or(|b| b as u8 & 0x80 == 0),
            "gliding started without an elytra"
        );
        bot.command("item replace entity Wing armor.chest with minecraft:elytra")
            .await
            .unwrap();
        settle(&mut bot, 300).await;
        bot.move_to(air, false).await.unwrap();
        bot.send_raw(&glide_cmd(me)).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while meta_byte(&bot, me, 0).is_none_or(|b| b as u8 & 0x80 == 0) {
            assert!(
                Instant::now() < deadline,
                "the elytra never started gliding"
            );
            bot.move_to(air, false).await.unwrap();
        }
        let elytra = ITEM.id("minecraft:elytra").unwrap() as i32;
        let fresh = bot.inventory.get(&38).cloned();
        assert_eq!(fresh.as_ref().map(|s| s.item), Some(elytra));
        let deadline = Instant::now() + Duration::from_secs(5);
        while bot.inventory.get(&38) == fresh.as_ref() {
            assert!(Instant::now() < deadline, "gliding never wore the elytra");
            bot.move_to(air, false).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn a_mount_menu_closes_when_the_mount_dies() {
    let handle = server("entity-ef-mount-menu");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Rider").await;
        bot.command("summon minecraft:horse ~1 ~ ~ {Tame:1b,equipment:{saddle:{id:\"minecraft:saddle\",count:1}}}")
            .await
            .unwrap();
        let horse = wait_seen(&mut bot, &["horse"], 4).await.expect("a horse");
        settle(&mut bot, 300).await;
        bot.interact_entity(horse).await.unwrap();
        settle(&mut bot, 500).await;
        let mut v = Vec::new();
        magnetite_protocol::write_varint(&mut v, magnetite_data::packets::play::serverbound::PLAYER_COMMAND);
        magnetite_protocol::write_varint(&mut v, bot.entity_id);
        magnetite_protocol::write_varint(&mut v, 5);
        magnetite_protocol::write_varint(&mut v, 0);
        bot.send_raw(&v).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let window = loop {
            if let Some((w, _)) = bot.containers.open {
                break w;
            }
            assert!(Instant::now() < deadline, "the horse inventory never opened");
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        };
        bot.command("kill @e[type=minecraft:horse]").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        while !bot.containers.closed.contains(&window) {
            assert!(Instant::now() < deadline, "the menu stayed open after the horse died");
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn dispenser_shears_a_sheep() {
    let handle = server("entity-block-shear");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Shearer").await;
        let b = base(&bot);
        dispenser(&mut bot, b, "shears").await;
        let cmd = format!(
            "summon sheep {}.5 {} {}.5 {{NoAI:1b}}",
            b[0] + 1,
            b[1],
            b[2]
        );
        bot.command(&cmd).await.unwrap();
        let sheep_id = wait_for_entity(&mut bot, "minecraft:sheep").await;
        power(&mut bot, b).await;
        let sheared = until(&mut bot, 10, |bot| {
            bot.meta.get(&sheep_id).is_some_and(|m| {
                m.iter().any(|d| {
                    d.index == sheep::DATA_WOOL_ID.index
                        && matches!(d.value, MetaValue::Byte(v) if v & 0x10 != 0)
                })
            })
        })
        .await;
        assert!(sheared, "the dispenser sheared the sheep");
        assert!(
            bot.entity_of_type("minecraft:item").is_some(),
            "wool dropped"
        );
        // A copper golem loses the poppy on its antenna.
        let p = [b[0], b[1], b[2] + 4];
        dispenser(&mut bot, p, "shears").await;
        let cmd = format!(
            "summon copper_golem {}.5 {} {}.5 {{NoAI:1b,equipment:{{saddle:{{id:\"minecraft:poppy\",count:1}}}}}}",
            p[0] + 1,
            p[1],
            p[2]
        );
        bot.command(&cmd).await.unwrap();
        let golem = wait_for_entity(&mut bot, "minecraft:copper_golem").await;
        assert!(
            until(&mut bot, 5, |bot| worn(bot, golem, 7)).await,
            "the golem wears a poppy"
        );
        power(&mut bot, p).await;
        assert!(
            until(&mut bot, 10, |bot| !worn(bot, golem, 7)).await,
            "the dispenser sheared the poppy off"
        );
    });
    handle.shutdown();
}

#[test]
fn dispenser_equips_a_stand_and_saddles_a_pig() {
    let handle = server("entity-block-equip");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Outfitter").await;
        let b = base(&bot);
        dispenser(&mut bot, b, "iron_helmet").await;
        let cmd = format!("summon armor_stand {}.5 {} {}.5", b[0] + 1, b[1], b[2]);
        bot.command(&cmd).await.unwrap();
        let stand = wait_for_entity(&mut bot, "minecraft:armor_stand").await;
        power(&mut bot, b).await;
        assert!(
            until(&mut bot, 10, |bot| worn(bot, stand, 5)).await,
            "the stand wears the helmet"
        );
        let p = [b[0], b[1], b[2] + 4];
        dispenser(&mut bot, p, "saddle").await;
        let cmd = format!("summon pig {}.5 {} {}.5 {{NoAI:1b}}", p[0] + 1, p[1], p[2]);
        bot.command(&cmd).await.unwrap();
        let pig = wait_for_entity(&mut bot, "minecraft:pig").await;
        power(&mut bot, p).await;
        assert!(
            until(&mut bot, 10, |bot| worn(bot, pig, 7)).await,
            "the pig wears the saddle"
        );
    });
    handle.shutdown();
}

#[test]
fn piston_pushes_an_entity_in_front() {
    let handle = server("entity-block-piston");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Pusher").await;
        let b = base(&bot);
        let cmd = format!("setblock {} {} {} piston[facing=east]", b[0], b[1], b[2]);
        bot.command(&cmd).await.unwrap();
        let cmd = format!(
            "summon armor_stand {}.5 {} {}.5 {{NoGravity:1b}}",
            b[0] + 1,
            b[1],
            b[2]
        );
        bot.command(&cmd).await.unwrap();
        let stand = wait_for_entity(&mut bot, "minecraft:armor_stand").await;
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let start = bot.others.get(&stand).copied().expect("stand position")[0];
        power(&mut bot, b).await;
        let moved = until(&mut bot, 10, |bot| {
            bot.others.get(&stand).is_some_and(|p| p[0] > start + 0.7)
        })
        .await;
        assert!(moved, "the piston head pushed the stand a block east");
    });
    handle.shutdown();
}

#[test]
fn tnt_rule_off_keeps_the_ground() {
    let handle = server("entity-block-tnt-rule");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Safe").await;
        bot.command("gamerule tnt_explodes false").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.command("summon tnt ~6 ~ ~").await.unwrap();
        let tnt = wait_for_entity(&mut bot, "minecraft:tnt").await;
        assert!(
            until(&mut bot, 12, |bot| bot.removed.contains(&tnt)).await,
            "the primed tnt goes away"
        );
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let air = bot.blocks.values().filter(|&&s| s == 0).count();
        assert_eq!(air, 0, "no crater with tnt_explodes off");
    });
    handle.shutdown();
}

#[test]
fn respawn_anchor_blows_up_outside_the_nether() {
    let handle = server("entity-block-anchor");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Anchor").await;
        bot.command("gamemode creative").await.unwrap();
        let b = base(&bot);
        let cmd = format!(
            "setblock {} {} {} respawn_anchor[charges=1]",
            b[0], b[1], b[2]
        );
        bot.command(&cmd).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.use_on(b, 1, 0).await.unwrap();
        let boom = until(&mut bot, 10, |bot| {
            bot.blocks.values().filter(|&&s| s == 0).count() > 5
        })
        .await;
        assert!(boom, "the anchor explosion broke the ground around it");
        assert!(
            bot.entity_of_type("minecraft:tnt").is_none(),
            "a real explosion, not primed tnt"
        );
    });
    handle.shutdown();
}

#[test]
fn a_tamed_donkey_opens_its_chest_inventory() {
    let handle = server("entity-block-donkey");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Packer").await;
        let b = base(&bot);
        let cmd = format!(
            "summon donkey {}.5 {} {}.5 {{Tame:1b,ChestedHorse:1b,NoAI:1b,Items:[{{Slot:2b,id:\"minecraft:apple\",count:3}}]}}",
            b[0] - 1,
            b[1],
            b[2]
        );
        bot.command(&cmd).await.unwrap();
        let donkey = wait_for_entity(&mut bot, "minecraft:donkey").await;
        sneak(&mut bot, true).await;
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
        bot.interact_entity(donkey).await.unwrap();
        let apple = magnetite_data::registries::ITEM.id("apple").unwrap() as i32;
        let opened = until(&mut bot, 10, |bot| {
            bot.containers.slots.values().any(|s| {
                s.len() == 2 + 15 + 36 && s[2 + 2].item == apple && s[2 + 2].count == 3
            })
        })
        .await;
        assert!(opened, "the mount menu shows saddle, armor and fifteen chest slots");
    });
    handle.shutdown();
}

#[test]
fn shearing_a_full_hive_lets_the_bees_out() {
    let handle = server("entity-block-bees");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Keeper").await;
        bot.command("time set noon").await.unwrap();
        let b = base(&bot);
        let hive = [b[0] + 1, b[1], b[2]];
        let cmd = format!(
            "setblock {} {} {} beehive[facing=south,honey_level=5]",
            hive[0], hive[1], hive[2]
        );
        bot.command(&cmd).await.unwrap();
        let cmd = format!(
            "data merge block {} {} {} {{bees:[{{entity_data:{{id:\"minecraft:bee\"}},ticks_in_hive:0,min_ticks_in_hive:2400}}]}}",
            hive[0], hive[1], hive[2]
        );
        bot.command(&cmd).await.unwrap();
        dispenser(&mut bot, b, "shears").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        power(&mut bot, b).await;
        let released = until(&mut bot, 10, |bot| {
            bot.entity_of_type("minecraft:bee").is_some()
        })
        .await;
        assert!(released, "the bee left the sheared hive");
    });
    handle.shutdown();
}

#[test]
fn ripe_berries_and_glow_berries_are_picked_by_hand() {
    let handle = server("entity-beh-berries");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Picker").await;
        let f = feet(&bot);
        let bush = [f[0] + 2, f[1], f[2]];
        run(
            &mut bot,
            &format!(
                "setblock {} {} {} sweet_berry_bush[age=3]",
                bush[0], bush[1], bush[2]
            ),
        )
        .await;
        let ripe = state_with("sweet_berry_bush", &[("age", "3")]);
        assert!(
            bot.wait_block(bush, |s| s == ripe, Duration::from_secs(3))
                .await
                .unwrap()
        );
        bot.use_on(bush, 1, 0).await.unwrap();
        let picked = state_with("sweet_berry_bush", &[("age", "1")]);
        assert!(
            bot.wait_block(bush, |s| s == picked, Duration::from_secs(3))
                .await
                .unwrap(),
            "the bush drops back to age one"
        );
        assert!(
            until(&mut bot, 3, |b| items_of(b, "sweet_berries") >= 1).await,
            "berries pop out"
        );
        assert!(heard(&bot, "minecraft:block.sweet_berry_bush.pick_berries"));

        let vine = [f[0] - 2, f[1] + 1, f[2]];
        run(
            &mut bot,
            &format!("setblock {} {} {} stone", vine[0], vine[1] + 1, vine[2]),
        )
        .await;
        run(
            &mut bot,
            &format!(
                "setblock {} {} {} cave_vines[berries=true]",
                vine[0], vine[1], vine[2]
            ),
        )
        .await;
        let lit = state_with("cave_vines", &[("age", "0"), ("berries", "true")]);
        assert!(
            bot.wait_block(vine, |s| s == lit, Duration::from_secs(3))
                .await
                .unwrap()
        );
        bot.use_on(vine, 5, 0).await.unwrap();
        let bare = state_with("cave_vines", &[("age", "0"), ("berries", "false")]);
        assert!(
            bot.wait_block(vine, |s| s == bare, Duration::from_secs(3))
                .await
                .unwrap(),
            "the vine loses its berries"
        );
        assert!(
            until(&mut bot, 3, |b| items_of(b, "glow_berries") == 1).await,
            "one glow berry pops out"
        );
        assert!(heard(&bot, "minecraft:block.cave_vines.pick_berries"));
    });
    handle.shutdown();
}

#[test]
fn target_hit_stat_counts_projectiles_on_a_target() {
    let handle = server("entity-target");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Pitcher").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Pitcher minecraft:snowball 4")
            .await
            .unwrap();
        let p = bot.pos;
        let t = [
            p[0].floor() as i32 + 4,
            p[1].floor() as i32 + 1,
            p[2].floor() as i32,
        ];
        bot.command(&format!(
            "setblock {} {} {} minecraft:target",
            t[0], t[1], t[2]
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.select_slot(0).await.unwrap();
        bot.look_at([t[0] as f64 + 0.5, t[1] as f64 + 0.5, t[2] as f64 + 0.5]);
        bot.use_in_air(0).await.unwrap();
        bot.ticks(20).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            bot.request_stats().await.unwrap();
            if bot.custom_stat("minecraft:target_hit") >= 1 {
                break;
            }
            assert!(Instant::now() < deadline, "no target hit stat");
        }
    });
    handle.shutdown();
}

#[test]
fn eye_of_ender_flies_toward_a_stronghold_and_ends() {
    let handle = server_in(&magnetite_testbot::temp_server_dir("entity-eye"), false);
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Seeker").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Seeker minecraft:ender_eye 2")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.select_slot(0).await.unwrap();
        let p = bot.pos;
        bot.look_at([p[0] + 5.0, p[1] + 3.0, p[2]]);
        bot.use_in_air(0).await.unwrap();
        wait_for(&mut bot, 120, "an eye of ender", |b| {
            !all_of(b, "minecraft:eye_of_ender").is_empty()
        })
        .await;
        let eye = all_of(&bot, "minecraft:eye_of_ender")[0];
        let start = bot.others[&eye];
        assert!(heard(&bot, "minecraft:entity.ender_eye.launch"));
        wait_for(&mut bot, 10, "the thrown eye to leave the stack", |b| {
            b.inventory.get(&0).is_some_and(|s| s.count == 1)
        })
        .await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let later = bot.others.get(&eye).copied().unwrap_or(start);
        let moved = ((later[0] - start[0]).powi(2) + (later[2] - start[2]).powi(2)).sqrt();
        assert!(moved > 0.5, "the eye moved only {moved} from {start:?}");
        assert!(
            later[1] > start[1],
            "the eye did not rise {start:?} {later:?}"
        );
        wait_for(&mut bot, 10, "the eye to end", |b| b.removed.contains(&eye)).await;
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let shattered = bot.observed.level_events.iter().any(|e| e.0 == 2003);
        let dropped = !all_of(&bot, "minecraft:item").is_empty();
        assert!(
            shattered || dropped,
            "the eye neither dropped nor shattered"
        );
        assert!(heard(&bot, "minecraft:entity.ender_eye.death"));
        bot.request_stats().await.unwrap();
        assert_eq!(stat_used(&bot, "minecraft:ender_eye"), 1);
        wait_for(&mut bot, 10, "used_ender_eye", |b| {
            b.advancements.completed("t:used_ender_eye")
        })
        .await;
    });
    handle.shutdown();
}

#[test]
fn tamed_horse_takes_armor_by_hand() {
    let handle = server("entity-armor");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Smith").await;
        bot.command("gamemode creative").await.unwrap();
        bot.command("give Smith minecraft:iron_horse_armor 1")
            .await
            .unwrap();
        bot.command("summon horse ~2 ~ ~ {NoAI:1b,Tame:1b}")
            .await
            .unwrap();
        wait_for(&mut bot, 10, "the horse", |b| {
            !all_of(b, "minecraft:horse").is_empty()
        })
        .await;
        let horse = all_of(&bot, "minecraft:horse")[0];
        bot.select_slot(0).await.unwrap();
        bot.interact_entity(horse).await.unwrap();
        wait_for(&mut bot, 5, "the armor", |b| {
            b.equipment
                .get(&horse)
                .is_some_and(|l| l.iter().any(|(s, i)| *s == 6 && !i.is_empty()))
                && heard(b, "minecraft:entity.horse.armor")
        })
        .await;
    });
    handle.shutdown();
}
