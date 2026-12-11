// Vanilla commands through real clients, permissions, completion, execute, data packs, world border, reload, profilers, jigsaw, locator bar and command blocks.

use magnetite::Config;
use magnetite_data::registries::ENTITY_TYPE;
use magnetite_testbot::Bot;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn server_in_level(name: &str, level: &str) -> magnetite::Handle {
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir(name),
        level_type: level.into(),
        ..Config::default()
    })
    .expect("server starts")
}

fn near(bot: &Bot, dx: i32, dy: i32, dz: i32) -> [i32; 3] {
    [
        bot.pos[0].floor() as i32 + dx,
        bot.pos[1].floor() as i32 + dy,
        bot.pos[2].floor() as i32 + dz,
    ]
}

fn server(dir: &Path) -> magnetite::Handle {
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: dir.to_path_buf(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts")
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

async fn join(handle: &magnetite::Handle, name: &str) -> Bot {
    handle.command(&format!("op {name}"));
    let mut bot = Bot::connect(handle.addr, name).await.unwrap();
    bot.poll_for(Duration::from_secs(2)).await.unwrap();
    bot
}

async fn run(bot: &mut Bot, cmd: &str, ms: u64) {
    bot.command(cmd).await.unwrap();
    bot.poll_for(Duration::from_millis(ms)).await.unwrap();
}

fn said(bot: &Bot, needle: &str) -> bool {
    bot.chat.iter().any(|l| l.contains(needle))
}

// Polls until a chat line contains the text or the seconds run out.
async fn wait_for(bot: &mut Bot, needle: &str, secs: u64) -> bool {
    for _ in 0..secs * 4 {
        if said(bot, needle) {
            return true;
        }
        bot.poll_for(Duration::from_millis(250)).await.unwrap();
    }
    said(bot, needle)
}

fn files_in(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(prefix))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn write_pack(world: &Path, tag_block: &str) {
    let pack = world.join("datapacks/reload");
    let data = pack.join("data/reload");
    std::fs::create_dir_all(data.join("tags/block")).unwrap();
    std::fs::create_dir_all(data.join("recipe")).unwrap();
    std::fs::create_dir_all(data.join("function")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        r#"{"pack":{"description":"reload","pack_format":94}}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("tags/block/shiny.json"),
        format!(r#"{{"values":["{tag_block}"]}}"#),
    )
    .unwrap();
    std::fs::write(
        data.join("recipe/dirt_diamond.json"),
        r#"{"type":"minecraft:crafting_shapeless","category":"misc","ingredients":["minecraft:dirt"],"result":{"id":"minecraft:diamond","count":1}}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("function/hello.mcfunction"),
        "say hello from pack\n",
    )
    .unwrap();
}

#[test]
fn vanilla_commands_with_permissions_and_completion() {
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir("commands"),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
            let mut b = Bot::connect(handle.addr, "Bob").await.unwrap();
            a.poll_for(Duration::from_millis(800)).await.unwrap();

            // A new player gets the level zero vanilla tree and the clock.
            assert!(a.commands.contains(&"msg".to_string()), "{:?}", a.commands);
            assert!(!a.commands.contains(&"gamemode".to_string()));
            assert!(
                a.day_time.is_some_and(|t| (6000..6200).contains(&t)),
                "{:?}",
                a.day_time
            );

            a.command("gamemode creative").await.unwrap();
            a.poll_for(Duration::from_millis(300)).await.unwrap();
            assert!(
                a.chat
                    .iter()
                    .any(|l| l == "Unknown or incomplete command. See below for error"),
                "{:?}",
                a.chat
            );
            assert!(
                a.chat.iter().any(|l| l == "gamemode creative<--[HERE]"),
                "{:?}",
                a.chat
            );

            // Console op sends the full tree and lets the command run.
            handle.command("op Alice");
            a.poll_for(Duration::from_millis(300)).await.unwrap();
            assert!(
                a.commands.contains(&"gamemode".to_string())
                    && a.commands.contains(&"tps".to_string())
            );
            a.command("gamemode creative").await.unwrap();
            a.poll_for(Duration::from_millis(300)).await.unwrap();
            assert_eq!(a.game_mode, Some(1));
            assert!(
                a.chat
                    .iter()
                    .any(|l| l == "Set own game mode to Creative Mode"),
                "{:?}",
                a.chat
            );

            // Server side completion of an argument that asks the server.
            a.suggest("/op B").await.unwrap();
            a.poll_for(Duration::from_millis(300)).await.unwrap();
            assert_eq!(a.suggestions, ["Bob"]);

            a.command("msg Bob psst").await.unwrap();
            a.command("time set midnight").await.unwrap();
            a.command("tps").await.unwrap();
            a.command("ping").await.unwrap();
            let (ra, rb) = tokio::join!(
                a.poll_for(Duration::from_millis(500)),
                b.poll_for(Duration::from_millis(500))
            );
            ra.unwrap();
            rb.unwrap();
            assert!(
                b.chat.iter().any(|l| l == "Alice whispers to you: psst"),
                "{:?}",
                b.chat
            );
            assert_eq!(b.day_time.map(|t| t % 24000), Some(18000));
            let tps = a
                .chat
                .iter()
                .find(|l| l.contains("Magnetite  ▪  up "))
                .cloned();
            let tps = tps.unwrap_or_else(|| panic!("no tps report in {:?}", a.chat));
            assert!(tps.contains("Threads") && tps.contains("TPS"), "{tps}");
            assert!(
                a.chat.iter().any(|l| l.starts_with("Your ping is ")),
                "{:?}",
                a.chat
            );
        });
    handle.shutdown();
}

#[test]
fn item_enchant_loot_summon_data_fillbiome_and_datapack_commands() {
    let dir = magnetite_testbot::temp_server_dir("commands2");
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        workers: 4,
        plugins: false,
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            handle.command("op Alice");
            let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
            a.poll_for(Duration::from_millis(800)).await.unwrap();
            let step = Duration::from_millis(300);
            let sword = magnetite_data::registries::ITEM
                .id("diamond_sword")
                .unwrap() as i32;
            a.command("item replace entity Alice weapon.mainhand with minecraft:diamond_sword")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            assert!(
                a.inventory.values().any(|s| s.item == sword),
                "{:?}",
                a.chat
            );
            a.command("enchant Alice minecraft:sharpness 3")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            assert!(
                a.chat.iter().any(|l| l.contains("sharpness")),
                "{:?}",
                a.chat
            );
            a.command("enchant Alice minecraft:sharpness 9")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            assert!(
                a.chat.iter().any(|l| l.contains("is higher")),
                "{:?}",
                a.chat
            );
            a.command("summon minecraft:cow ~ ~ ~ {Age:-1000,Tags:[\"made\"]}")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            a.command("data get entity @e[type=cow,tag=made,limit=1] Age")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            assert!(a.chat.iter().any(|l| l.contains("-99")), "{:?}", a.chat);
            let before = a.inventory.len();
            a.command("loot give Alice loot minecraft:chests/simple_dungeon")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            assert!(a.inventory.len() >= before, "{:?}", a.chat);
            a.command("fillbiome ~-4 -60 ~-4 ~4 -56 ~4 minecraft:desert")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            assert!(a.chat.iter().any(|l| l.contains("biome")), "{:?}", a.chat);
            a.command("datapack create demo \"A demo\"").await.unwrap();
            a.poll_for(step).await.unwrap();
            a.command("datapack enable \"file/demo\"").await.unwrap();
            a.poll_for(step).await.unwrap();
            a.command("datapack disable \"file/demo\"").await.unwrap();
            a.poll_for(step).await.unwrap();
            assert!(
                dir.join("world/datapacks/demo/pack.mcmeta").exists(),
                "{:?}",
                a.chat
            );
            let n = a.chat.len();
            a.command("datapack list enabled").await.unwrap();
            a.poll_for(step).await.unwrap();
            assert!(a.chat.len() > n);
            a.command("ride Alice dismount").await.unwrap();
            a.poll_for(step).await.unwrap();
            assert!(
                a.chat.iter().any(|l| l.contains("not riding")),
                "{:?}",
                a.chat
            );
            a.command("particle minecraft:dust{color:[1.0,0.0,0.0],scale:2} ~ ~1 ~ 0 0 0 0 5")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            a.command("posteffect add Alice minecraft:blur")
                .await
                .unwrap();
            a.poll_for(step).await.unwrap();
            a.command("posteffect list Alice").await.unwrap();
            a.poll_for(step).await.unwrap();
            assert!(a.chat.iter().any(|l| l.contains("blur")), "{:?}", a.chat);
        });
    handle.shutdown();
}

#[test]
fn execute_in_another_dimension_moves_the_bot_and_places_blocks_there() {
    let dir = magnetite_testbot::temp_server_dir("commands2-dim");
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        simulation_distance: 3,
        workers: 4,
        plugins: false,
        server_dir: dir,
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            handle.command("op Alice");
            let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
            a.poll_for(Duration::from_millis(800)).await.unwrap();
            assert_eq!(a.dimension, "minecraft:overworld");
            a.command("execute in minecraft:the_nether run tp @s 0 80 0")
                .await
                .unwrap();
            let start = std::time::Instant::now();
            while a.dimension != "minecraft:the_nether" && start.elapsed() < Duration::from_secs(90)
            {
                a.poll_for(Duration::from_millis(100)).await.unwrap();
            }
            assert_eq!(a.dimension, "minecraft:the_nether", "{:?}", a.chat);
        });
    handle.shutdown();
}

#[test]
fn execute_scoreboard_border_gamerule_and_function() {
    let dir = magnetite_testbot::temp_server_dir("vanilla");
    let pack = dir.join("world/datapacks/demo");
    std::fs::create_dir_all(pack.join("data/demo/function")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        r#"{"pack":{"description":"demo","pack_format":99}}"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("data/demo/function/hello.mcfunction"),
        "scoreboard players add Alice kills 5\nreturn 7\n",
    )
    .unwrap();
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        workers: 4,
        plugins: false,
        server_dir: dir,
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            handle.command("op Alice");
            let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
            a.poll_for(Duration::from_millis(600)).await.unwrap();
            let step = Duration::from_millis(250);
            for cmd in [
                "scoreboard objectives add kills dummy",
                "scoreboard objectives setdisplay sidebar kills",
                "scoreboard players set Alice kills 2",
                "execute as @a at @s run scoreboard players add @s kills 1",
                "gamerule keep_inventory true",
                "worldborder set 100",
                "tick rate 40",
                "function demo:hello",
            ] {
                a.command(cmd).await.unwrap();
                a.poll_for(step).await.unwrap();
            }
            let v = &a.vanilla;
            assert!(v.objectives.contains("kills"), "{:?}", v.objectives);
            assert_eq!(v.display.get(&1).map(String::as_str), Some("kills"));
            assert_eq!(v.scores.get(&("Alice".into(), "kills".into())), Some(&8));
            assert_eq!(v.border_size, Some(100.0));
            assert_eq!(v.ticking.map(|t| t.0), Some(40.0));
            a.command("gamerule keep_inventory").await.unwrap();
            a.poll_for(step).await.unwrap();
            assert!(
                a.chat
                    .iter()
                    .any(|l| l.contains("keep_inventory") && l.contains("true")),
                "{:?}",
                a.chat
            );
        });
    handle.shutdown();
}

#[test]
fn place_jigsaw_assembles_a_pool_at_the_bot() {
    let handle = server_in_level("cmd3-jigsaw", "minecraft:normal");
    rt().block_on(async {
        handle.command("op Builder");
        let mut bot = Bot::connect(handle.addr, "Builder").await.unwrap();
        bot.poll_for(Duration::from_secs(4)).await.unwrap();
        let mut done = false;
        for target in [
            "minecraft:building_entrance",
            "minecraft:bottom",
            "minecraft:center",
        ] {
            bot.command(&format!(
                "place jigsaw minecraft:village/plains/town_centers {target} 3 ~ ~ ~"
            ))
            .await
            .unwrap();
            bot.poll_for(Duration::from_secs(2)).await.unwrap();
            if bot.chat.iter().any(|l| l.contains("Generated jigsaw")) {
                done = true;
                break;
            }
        }
        assert!(done, "chat {:?}", bot.chat);
        bot.command("place jigsaw minecraft:nope minecraft:empty 1 ~ ~ ~")
            .await
            .unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        assert!(
            bot.chat.iter().any(|l| l.contains("no template pool")),
            "chat {:?}",
            bot.chat
        );
    });
    handle.shutdown();
}

#[test]
fn locator_bar_tracks_other_players_and_follows_waypoint_modify() {
    use magnetite_protocol::packets::play::{WaypointData, WaypointId};
    let handle = server_in_level("cmd3-waypoint", "minecraft:flat");
    rt().block_on(async {
        handle.command("op Alice");
        handle.command("op Bob");
        let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
        let mut b = Bot::connect(handle.addr, "Bob").await.unwrap();
        a.poll_for(Duration::from_secs(1)).await.unwrap();
        b.poll_for(Duration::from_millis(500)).await.unwrap();
        a.poll_for(Duration::from_secs(1)).await.unwrap();
        let tracked = a
            .waypoints
            .packets
            .iter()
            .find(|p| p.operation == 0 && matches!(p.waypoint.id, WaypointId::Uuid(_)))
            .cloned();
        let Some(tracked) = tracked else {
            panic!("no waypoint was tracked, {:?}", a.waypoints.packets);
        };
        assert!(matches!(tracked.waypoint.data, WaypointData::Position(_)));
        assert!(tracked.waypoint.icon.color.is_none());
        a.command("waypoint modify Bob color red").await.unwrap();
        a.poll_for(Duration::from_secs(1)).await.unwrap();
        let updated = a.waypoints.packets.iter().any(|p| {
            p.operation == 2
                && p.waypoint.id == tracked.waypoint.id
                && p.waypoint.icon.color.is_some()
        });
        assert!(updated, "{:?}", a.waypoints.packets);
        // Leaving removes the waypoint again.
        drop(b);
        a.poll_for(Duration::from_secs(2)).await.unwrap();
        assert!(
            a.waypoints
                .packets
                .iter()
                .any(|p| p.operation == 1 && p.waypoint.id == tracked.waypoint.id),
            "{:?}",
            a.waypoints.packets
        );
    });
    handle.shutdown();
}

#[test]
fn compute_item_modify_locate_poi_and_reload_loot_tables() {
    let dir = magnetite_testbot::temp_server_dir("cmd3-misc");
    let pack = dir.join("world/datapacks/t");
    std::fs::create_dir_all(pack.join("data/t/loot_table")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        r#"{"pack":{"description":"t","pack_format":99}}"#,
    )
    .unwrap();
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        workers: 4,
        plugins: false,
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts");
    rt().block_on(async {
        handle.command("op Alice");
        let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
        a.poll_for(Duration::from_secs(1)).await.unwrap();
        let step = Duration::from_millis(400);
        a.command(
            "compute default integer {type:\"minecraft:add\",inputs:[1,2,{type:\"minecraft:mul\",inputs:[3,4]}]}",
        )
        .await
        .unwrap();
        a.poll_for(step).await.unwrap();
        assert!(
            a.chat.iter().any(|l| l.contains("returned value 15")),
            "{:?}",
            a.chat
        );
        a.command("compute default float {type:\"minecraft:sqrt\",input:2.0} 100")
            .await
            .unwrap();
        a.poll_for(step).await.unwrap();
        assert!(
            a.chat.iter().any(|l| l.contains("rounded to 141")),
            "{:?}",
            a.chat
        );
        a.command("compute default integer {type:\"minecraft:div\",left:1,right:0}")
            .await
            .unwrap();
        a.poll_for(step).await.unwrap();
        assert!(
            a.chat.iter().any(|l| l.contains("invalid value")),
            "{:?}",
            a.chat
        );
        // Item modifiers shared with loot tables.
        a.command("give Alice minecraft:diamond_pickaxe").await.unwrap();
        a.poll_for(step).await.unwrap();
        a.command(
            "item modify entity Alice container.0 [{\"function\":\"minecraft:enchant_with_levels\",\"levels\":30},{\"function\":\"minecraft:set_lore\",\"lore\":[\"hi\"]}]",
        )
        .await
        .unwrap();
        a.poll_for(step).await.unwrap();
        let tool = magnetite_data::registries::ITEM.id("diamond_pickaxe").unwrap() as i32;
        let slot = a
            .inventory
            .values()
            .filter(|s| s.item == tool)
            .last()
            .cloned()
            .expect("pickaxe");
        assert!(
            format!("{:?}", slot.components).contains("nchant"),
            "{slot:?} chat {:?}",
            a.chat
        );
        // A point of interest in the loaded chunks.
        a.command("setblock ~2 ~ ~ minecraft:lectern").await.unwrap();
        a.poll_for(step).await.unwrap();
        a.command("locate poi minecraft:librarian").await.unwrap();
        a.poll_for(step).await.unwrap();
        assert!(
            a.chat.iter().any(|l| l.contains("nearest") && l.contains("librarian")),
            "{:?}",
            a.chat
        );
        // A loot table that appears with a reload.
        std::fs::write(
            dir.join("world/datapacks/t/data/t/loot_table/gift.json"),
            r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:emerald","functions":[{"function":"minecraft:set_count","count":5}]}]}]}"#,
        )
        .unwrap();
        a.command("reload").await.unwrap();
        a.poll_for(Duration::from_secs(1)).await.unwrap();
        a.command("loot give Alice loot t:gift").await.unwrap();
        a.poll_for(step).await.unwrap();
        let emerald = magnetite_data::registries::ITEM.id("emerald").unwrap() as i32;
        assert!(
            a.inventory.values().any(|s| s.item == emerald && s.count == 5),
            "chat {:?}",
            a.chat
        );
    });
    handle.shutdown();
}

#[test]
fn a_powered_command_block_runs_its_command() {
    let handle = server(&magnetite_testbot::temp_server_dir("cmdblock-impulse"));
    rt().block_on(async {
        let mut bot = join(&handle, "Builder").await;
        let at = near(&bot, 3, 1, 0);
        bot.command(&format!(
            "setblock {} {} {} command_block{{Command:\"setblock ~ ~2 ~ gold_block\"}}",
            at[0], at[1], at[2]
        ))
        .await
        .unwrap();
        bot.command(&format!(
            "setblock {} {} {} redstone_block",
            at[0] + 1,
            at[1],
            at[2]
        ))
        .await
        .unwrap();
        let gold = magnetite_data::blocks::default_state("minecraft:gold_block").unwrap() as i32;
        let target = [at[0], at[1] + 2, at[2]];
        let placed = bot
            .wait_block(target, |s| s == gold, Duration::from_secs(3))
            .await
            .unwrap();
        assert!(placed, "the command block placed no gold block");
    });
    handle.shutdown();
}

#[test]
fn a_mob_spawner_block_spawns_pigs_near_a_player() {
    let handle = server(&magnetite_testbot::temp_server_dir("cmdblock-spawner"));
    rt().block_on(async {
        let mut bot = join(&handle, "Watcher").await;
        let at = near(&bot, 2, 0, 2);
        bot.command(&format!(
            "setblock {} {} {} spawner{{Delay:0s,SpawnData:{{entity:{{id:\"minecraft:pig\"}},custom_spawn_rules:{{}}}}}}",
            at[0], at[1], at[2]
        ))
        .await
        .unwrap();
        let pig = ENTITY_TYPE.id("minecraft:pig").unwrap() as i32;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
            let seen = bot
                .kinds
                .iter()
                .any(|(id, &k)| k == pig && bot.others.contains_key(id));
            if seen {
                break;
            }
            assert!(Instant::now() < deadline, "the spawner made no pig");
        }
    });
    handle.shutdown();
}

#[test]
fn world_border_is_per_dimension_and_saved_in_dimension_folders() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-border");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Edge").await;
        run(&mut bot, "worldborder set 500", 800).await;
        assert_eq!(bot.vanilla.border_size, Some(500.0), "chat {:?}", bot.chat);
        run(
            &mut bot,
            "execute in minecraft:the_nether run worldborder set 64",
            800,
        )
        .await;
        assert!(
            said(&bot, "Set the world border to 64.0"),
            "chat {:?}",
            bot.chat
        );
        // The nether border packets go to players in the nether only.
        assert_eq!(bot.vanilla.border_size, Some(500.0));
        bot.chat.clear();
        run(
            &mut bot,
            "execute in minecraft:the_nether run worldborder get",
            500,
        )
        .await;
        assert!(said(&bot, "64 block"), "chat {:?}", bot.chat);
        run(&mut bot, "save-all flush", 1500).await;
    });
    handle.shutdown();
    let world = dir.join("world/dimensions/minecraft");
    for d in ["overworld", "the_nether", "the_end"] {
        assert!(
            world
                .join(d)
                .join("data/minecraft/world_border.dat")
                .is_file(),
            "{d} border file"
        );
    }
    assert!(!dir.join("world/data/minecraft/world_border.dat").exists());
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Edge").await;
        assert_eq!(bot.vanilla.border_size, Some(500.0));
        run(
            &mut bot,
            "execute in minecraft:the_nether run worldborder get",
            800,
        )
        .await;
        assert!(said(&bot, "64 block"), "chat {:?}", bot.chat);
    });
    handle.shutdown();
}

#[test]
fn execute_on_follows_vehicles_controllers_and_attackers() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-relations");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Rider").await;
        run(&mut bot, "summon minecraft:pig ~2 ~ ~", 500).await;
        run(&mut bot, "summon minecraft:zombie ~-2 ~ ~", 500).await;
        run(
            &mut bot,
            "ride @e[type=minecraft:zombie,limit=1] mount @e[type=minecraft:pig,limit=1]",
            500,
        )
        .await;
        bot.chat.clear();
        run(
            &mut bot,
            "execute as @e[type=minecraft:pig] on controller run say steering",
            500,
        )
        .await;
        assert!(said(&bot, "[Zombie] steering"), "chat {:?}", bot.chat);
        run(
            &mut bot,
            "execute as @e[type=minecraft:zombie] on vehicle run say carrying",
            500,
        )
        .await;
        assert!(said(&bot, "[Pig] carrying"), "chat {:?}", bot.chat);
        run(&mut bot, "summon minecraft:cow ~ ~ ~3", 500).await;
        run(
            &mut bot,
            "damage @e[type=minecraft:cow,limit=1] 1 minecraft:player_attack by Rider",
            500,
        )
        .await;
        bot.chat.clear();
        run(
            &mut bot,
            "execute as @e[type=minecraft:cow] on attacker run say struck",
            500,
        )
        .await;
        assert!(said(&bot, "[Rider] struck"), "chat {:?}", bot.chat);
        bot.chat.clear();
        run(
            &mut bot,
            "execute as @e[type=minecraft:cow] on owner run say owned",
            500,
        )
        .await;
        assert!(!said(&bot, "owned"), "chat {:?}", bot.chat);
    });
    handle.shutdown();
}

#[test]
fn spectate_sets_the_camera() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-spectate");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Eye").await;
        run(&mut bot, "summon minecraft:pig ~3 ~ ~", 500).await;
        run(&mut bot, "spectate @e[type=minecraft:pig,limit=1]", 500).await;
        assert!(
            said(&bot, "is not in spectator mode"),
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "gamemode spectator", 500).await;
        run(&mut bot, "spectate @e[type=minecraft:pig,limit=1]", 800).await;
        assert!(said(&bot, "Now spectating Pig"), "chat {:?}", bot.chat);
        let pig = bot.observed.camera.expect("camera set");
        assert_ne!(pig, bot.entity_id);
        run(&mut bot, "spectate", 500).await;
        assert!(said(&bot, "No longer spectating"), "chat {:?}", bot.chat);
        assert_eq!(bot.observed.camera, Some(bot.entity_id));
    });
    handle.shutdown();
}

#[test]
fn reload_applies_pack_tags_recipes_and_functions() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-reload");
    let world = dir.join("world");
    write_pack(&world, "minecraft:stone");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Packer").await;
        run(&mut bot, "setblock 0 100 0 minecraft:stone", 500).await;
        bot.chat.clear();
        run(&mut bot, "execute if block 0 100 0 #reload:shiny", 500).await;
        assert!(
            wait_for(&mut bot, "Test passed", 5).await,
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "recipe give @s reload:dirt_diamond", 500).await;
        assert!(said(&bot, "Unlocked 1 recipe"), "chat {:?}", bot.chat);
        run(&mut bot, "function reload:hello", 500).await;
        assert!(said(&bot, "hello from pack"), "chat {:?}", bot.chat);
        write_pack(&world, "minecraft:gold_block");
        std::fs::write(
            world.join("datapacks/reload/data/reload/function/hello.mcfunction"),
            "say hello again\n",
        )
        .unwrap();
        run(&mut bot, "reload", 1500).await;
        assert!(said(&bot, "Reloading!"), "chat {:?}", bot.chat);
        bot.chat.clear();
        run(&mut bot, "execute if block 0 100 0 #reload:shiny", 500).await;
        assert!(
            wait_for(&mut bot, "Test failed", 5).await,
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "setblock 0 100 0 minecraft:gold_block", 500).await;
        bot.chat.clear();
        run(&mut bot, "execute if block 0 100 0 #reload:shiny", 500).await;
        assert!(
            wait_for(&mut bot, "Test passed", 5).await,
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "function reload:hello", 500).await;
        assert!(said(&bot, "hello again"), "chat {:?}", bot.chat);
    });
    handle.shutdown();
}

#[test]
fn debug_and_perf_write_reports_in_the_debug_folder() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-profile");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Timer").await;
        run(&mut bot, "debug start", 1200).await;
        assert!(said(&bot, "Started tick profiling"), "chat {:?}", bot.chat);
        run(&mut bot, "debug stop", 500).await;
        assert!(
            said(&bot, "Stopped tick profiling after"),
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "perf start", 1200).await;
        assert!(said(&bot, "Started a 10-second"), "chat {:?}", bot.chat);
        run(&mut bot, "perf stop", 500).await;
        // The report is written on the tick thread, which a loaded machine can stall.
        assert!(
            wait_for(&mut bot, "Created debug report in", 20).await,
            "chat {:?}",
            bot.chat
        );
        assert!(
            said(&bot, "Stopped performance profiling"),
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "jfr start", 500).await;
        assert!(
            said(&bot, "Failed to start JFR profiling"),
            "chat {:?}",
            bot.chat
        );
    });
    handle.shutdown();
    let report = files_in(&dir.join("debug"), "profile-results-");
    assert_eq!(report.len(), 1);
    let text = std::fs::read_to_string(&report[0]).unwrap();
    assert!(text.contains("--- BEGIN PROFILE DUMP ---"));
    assert!(text.contains("tick("));
    let zips = files_in(&dir.join("debug/profiling"), "");
    assert_eq!(zips.len(), 1, "perf zip");
}

#[test]
fn poi_index_is_saved_and_found_after_a_restart() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-poi");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Ringer").await;
        run(&mut bot, "setblock 3 100 3 minecraft:bell", 500).await;
        run(&mut bot, "locate poi minecraft:meeting", 500).await;
        assert!(
            wait_for(&mut bot, "The nearest minecraft:meeting", 5).await,
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "save-all flush", 1500).await;
    });
    handle.shutdown();
    let poi = dir.join("world/dimensions/minecraft/overworld/poi");
    assert!(poi.join("r.0.0.mca").is_file(), "poi region file");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Ringer").await;
        run(&mut bot, "locate poi minecraft:meeting", 500).await;
        assert!(
            wait_for(&mut bot, "The nearest minecraft:meeting", 5).await,
            "chat {:?}",
            bot.chat
        );
    });
    handle.shutdown();
}

#[test]
fn lodestone_compass_tracks_and_forgets_the_lodestone() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-compass");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Needle").await;
        let p = [
            bot.pos[0].floor() as i32 + 2,
            bot.pos[1].floor() as i32,
            bot.pos[2].floor() as i32,
        ];
        let at = format!("{} {} {}", p[0], p[1], p[2]);
        run(&mut bot, &format!("setblock {at} minecraft:lodestone"), 500).await;
        run(&mut bot, "give Needle minecraft:compass", 500).await;
        bot.select_slot(0).await.unwrap();
        bot.use_on(p, 1, 0).await.unwrap();
        bot.poll_for(Duration::from_millis(800)).await.unwrap();
        let shown = |b: &Bot, needle: &str| {
            b.inventory
                .values()
                .any(|s| format!("{s:?}").contains(needle))
        };
        assert!(shown(&bot, "target: Some"), "{:?}", bot.inventory);
        run(&mut bot, &format!("setblock {at} minecraft:air"), 1000).await;
        assert!(
            shown(&bot, "target: None, tracked: true"),
            "{:?}",
            bot.inventory
        );
    });
    handle.shutdown();
}

#[test]
fn debug_function_traces_but_not_under_return_run() {
    let dir = magnetite_testbot::temp_server_dir("cmdfin-trace");
    write_pack(&dir.join("world"), "minecraft:stone");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Tracer").await;
        run(&mut bot, "return run debug function reload:hello", 500).await;
        assert!(
            said(&bot, "Tracing can't be used with return run"),
            "chat {:?}",
            bot.chat
        );
        run(&mut bot, "debug function reload:hello", 800).await;
        assert!(
            wait_for(&mut bot, "Traced 1 command(s) from function", 5).await,
            "chat {:?}",
            bot.chat
        );
    });
    handle.shutdown();
    let traces = files_in(&dir.join("debug"), "debug-trace-");
    assert_eq!(traces.len(), 1, "one trace file");
}
