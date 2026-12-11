// Survival tests against an in process server, falls, lava, death, respawn, hunger, effects, maps, statistics, raids, spectators and hardcore.

use magnetite::Config;
use magnetite_data::registries::{ATTRIBUTE, MOB_EFFECT};
use magnetite_testbot::Bot;
use std::time::Duration;

fn server(name: &str) -> magnetite::Handle {
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir(name),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts")
}

async fn op_bot(handle: &magnetite::Handle, name: &str) -> Bot {
    let mut bot = Bot::connect(handle.addr, name).await.unwrap();
    handle.command(&format!("op {name}"));
    bot.poll_for(Duration::from_millis(400)).await.unwrap();
    bot
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn state(name: &str) -> i32 {
    magnetite_data::blocks::default_state(name).unwrap() as i32
}

// A block one step to the side and below the bot, placed and confirmed.
async fn place_target(bot: &mut Bot, block: &str) -> [i32; 3] {
    let at = [
        bot.pos[0].floor() as i32 + 1,
        bot.pos[1].floor() as i32 - 1,
        bot.pos[2].floor() as i32,
    ];
    bot.command(&format!("setblock {} {} {} {block}", at[0], at[1], at[2]))
        .await
        .unwrap();
    assert!(
        bot.wait_block(at, |s| s == state(block), Duration::from_secs(3))
            .await
            .unwrap(),
        "test block placed"
    );
    at
}

#[test]
fn falling_ten_blocks_hurts_seven() {
    let handle = server("survival-fall");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Faller").await;
        let ground = bot.pos[1];
        bot.command("tp @s ~ ~10 ~").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        assert!((bot.pos[1] - (ground + 10.0)).abs() < 0.01, "{:?}", bot.pos);
        bot.fall_to(ground).await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        assert_eq!(
            bot.survival.health,
            Some(13.0),
            "{:?}",
            bot.survival.health_log
        );
        assert!(!bot.damaged.is_empty());
    });
    handle.shutdown();
}

#[test]
fn lava_burns() {
    let handle = server("survival-lava");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Burner").await;
        bot.command("setblock ~ ~ ~ minecraft:lava").await.unwrap();
        let hurt = bot
            .wait_until(Duration::from_secs(5), |b| {
                b.survival.health.is_some_and(|h| h < 20.0)
            })
            .await
            .unwrap();
        assert!(hurt, "lava never hurt: {:?}", bot.survival.health_log);
        // The fire flag reaches the player's own client.
        let id = bot.entity_id;
        let burning = bot
            .wait_until(Duration::from_secs(2), |b| {
                b.meta.get(&id).is_some_and(|m| {
                    m.iter().any(|v| {
                        v.index == 0
                            && matches!(&v.value, magnetite_protocol::types::MetaValue::Byte(f) if f & 1 != 0)
                    })
                })
            })
            .await
            .unwrap();
        assert!(burning, "no fire flag");
    });
    handle.shutdown();
}

#[test]
fn death_and_respawn_reset_everything() {
    let handle = server("survival-death");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Mortal").await;
        bot.command("xp set @s 5 levels").await.unwrap();
        bot.command("effect give @s minecraft:speed 100 0")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        assert_eq!(bot.survival.xp.map(|x| x.1), Some(5), "{:?}", bot.chat);
        bot.command("kill @s").await.unwrap();
        let died = bot
            .wait_until(Duration::from_secs(3), |b| b.survival.death.is_some())
            .await
            .unwrap();
        assert!(died, "no death screen");
        bot.wait_until(Duration::from_secs(2), |b| b.survival.health == Some(0.0))
            .await
            .unwrap();
        assert_eq!(bot.survival.health, Some(0.0));
        bot.respawn().await.unwrap();
        let back = bot
            .wait_until(Duration::from_secs(3), |b| b.survival.respawns == 1)
            .await
            .unwrap();
        assert!(back, "no respawn packet");
        let full = bot
            .wait_until(Duration::from_secs(3), |b| b.survival.health == Some(20.0))
            .await
            .unwrap();
        assert!(full, "health not reset: {:?}", bot.survival.health_log);
        assert_eq!(bot.survival.food, Some(20));
        // The respawn point is the death point, so the dropped orbs may already be collected.
        assert!(
            bot.survival.xp.is_some_and(|x| x.1 < 5),
            "{:?}",
            bot.survival.xp
        );
    });
    handle.shutdown();
}

#[test]
fn sprinting_drains_hunger() {
    let handle = server("survival-hunger");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Runner").await;
        bot.sprint(true).await.unwrap();
        let start = bot.pos;
        bot.walk_to([start[0] + 120.0, start[1], start[2]], 1.0)
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let sat = bot.survival.saturation.unwrap_or(5.0);
        assert!(sat < 5.0, "saturation {sat} should have dropped");
    });
    handle.shutdown();
}

#[test]
fn effect_command_gives_speed() {
    let handle = server("survival-effect");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Speedy").await;
        bot.command("effect give @s minecraft:speed 30 1")
            .await
            .unwrap();
        let speed = MOB_EFFECT.id("speed").unwrap() as i32;
        let got = bot
            .wait_until(Duration::from_secs(3), |b| {
                b.survival.effects.contains_key(&speed)
            })
            .await
            .unwrap();
        assert!(got, "no effect packet");
        let fx = &bot.survival.effects[&speed];
        assert_eq!((fx.amplifier, fx.duration), (1, 600));
        let attr = ATTRIBUTE.id("movement_speed").unwrap() as i32;
        let got = bot
            .wait_until(Duration::from_secs(2), |b| {
                b.survival
                    .attributes
                    .get(&attr)
                    .is_some_and(|(_, m)| m.iter().any(|(id, _, _)| id == "minecraft:effect.speed"))
            })
            .await
            .unwrap();
        assert!(got, "no speed modifier");
        let amount = bot.survival.attributes[&attr].1[0].1;
        assert!((amount - 0.4).abs() < 1e-6, "{amount}");
        bot.command("effect clear @s").await.unwrap();
        let cleared = bot
            .wait_until(Duration::from_secs(2), |b| b.survival.effects.is_empty())
            .await
            .unwrap();
        assert!(cleared);
    });
    handle.shutdown();
}

#[test]
fn map_shows_terrain_colors() {
    let handle = server("survival-map");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Mapper").await;
        bot.command("give Mapper minecraft:map 1").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.select_slot(0).await.unwrap();
        bot.use_in_air(0).await.unwrap();
        let ok = bot
            .wait_until(Duration::from_secs(10), |b| {
                b.observed
                    .maps
                    .values()
                    .any(|m| m.colors.iter().filter(|&&c| c != 0).count() > 500)
            })
            .await
            .unwrap();
        assert!(ok, "maps seen: {:?}", bot.observed.maps.len());
        // A flat world has grass under the bot, map color grass is id one.
        let m = bot.observed.maps.values().next().unwrap();
        assert!(m.colors.iter().any(|&c| c >> 2 == 1), "no grass color");
    });
    handle.shutdown();
}

#[test]
fn stats_count_jumps_and_mined_blocks() {
    let handle = server("survival-stats");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Counter").await;
        bot.command("gamemode survival").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let [x, y, z] = bot.pos;
        // Two jumps, ground then air with a rise, then ground again.
        for _ in 0..2 {
            bot.move_to([x, y, z], true).await.unwrap();
            bot.move_to([x, y + 0.42, z], false).await.unwrap();
            bot.fall_to(y).await.unwrap();
        }
        let at = place_target(&mut bot, "minecraft:dirt").await;
        bot.start_dig(at, 1).await.unwrap();
        bot.ticks(15).await.unwrap();
        bot.stop_dig(at, 1).await.unwrap();
        assert!(
            bot.wait_block(at, |s| s == 0, Duration::from_secs(2))
                .await
                .unwrap(),
            "dirt broken"
        );
        bot.request_stats().await.unwrap();
        assert!(
            bot.custom_stat("minecraft:jump") >= 2,
            "{:?}",
            bot.observed.stats
        );
        assert!(bot.custom_stat("minecraft:play_time") > 0);
        assert_eq!(
            bot.mined_stat("minecraft:dirt"),
            1,
            "{:?}",
            bot.observed.stats
        );
    });
    handle.shutdown();
}

#[test]
fn spectator_cannot_break_blocks() {
    let handle = server("survival-spectator");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Ghost").await;
        let at = place_target(&mut bot, "minecraft:dirt").await;
        bot.command("gamemode spectator").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.start_dig(at, 1).await.unwrap();
        bot.ticks(20).await.unwrap();
        bot.stop_dig(at, 1).await.unwrap();
        bot.ticks(10).await.unwrap();
        assert_ne!(bot.blocks.get(&at), Some(&0), "block was broken");
        // The same sequence in survival does break it, so the refusal is the mode.
        bot.command("gamemode survival").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.start_dig(at, 1).await.unwrap();
        bot.ticks(15).await.unwrap();
        bot.stop_dig(at, 1).await.unwrap();
        assert!(
            bot.wait_block(at, |s| s == 0, Duration::from_secs(2))
                .await
                .unwrap(),
            "survival breaks it"
        );
    });
    handle.shutdown();
}

#[test]
fn omen_starts_a_raid_in_a_village() {
    let handle = server("survival-raid");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Hero").await;
        bot.command("difficulty normal").await.unwrap();
        bot.command("setblock ~2 ~ ~ minecraft:red_bed[part=foot,facing=east]")
            .await
            .unwrap();
        bot.command("setblock ~3 ~ ~ minecraft:red_bed[part=head,facing=east]")
            .await
            .unwrap();
        bot.command("setblock ~3 ~ ~3 minecraft:bell")
            .await
            .unwrap();
        bot.command("summon minecraft:villager ~2 ~ ~2")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("tick rate 100").await.unwrap();
        bot.command("effect give @s minecraft:bad_omen 1000 0")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        // Shorten the raid omen the bad omen turned into so the raid starts now.
        bot.command("effect clear @s minecraft:raid_omen")
            .await
            .unwrap();
        bot.command("effect give @s minecraft:raid_omen 2 0")
            .await
            .unwrap();
        let started = bot
            .wait_until(Duration::from_secs(10), |b| !b.vanilla.bars.is_empty())
            .await
            .unwrap();
        assert!(started, "no raid boss bar");
        // The first wave brings pillagers after the pre raid countdown.
        let wave = bot
            .wait_until(Duration::from_secs(60), |b| {
                b.entity_of_type("minecraft:pillager").is_some()
                    || b.entity_of_type("minecraft:vindicator").is_some()
            })
            .await
            .unwrap();
        assert!(wave, "no raiders spawned");
    });
    handle.shutdown();
}

#[test]
fn spectator_looks_through_an_entity() {
    let handle = server("survival-camera");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Viewer").await;
        bot.command("summon minecraft:cow ~2 ~ ~").await.unwrap();
        bot.poll_for(Duration::from_millis(600)).await.unwrap();
        let cow = bot.entity_of_type("minecraft:cow").expect("cow tracked");
        bot.command("gamemode spectator").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.spectate(cow).await.unwrap();
        let ok = bot
            .wait_until(Duration::from_secs(3), |b| b.observed.camera == Some(cow))
            .await
            .unwrap();
        assert!(ok, "camera {:?}", bot.observed.camera);
    });
    handle.shutdown();
}

#[test]
fn hardcore_death_makes_a_spectator() {
    let config = Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir("survival-hardcore"),
        level_type: "minecraft:flat".into(),
        hardcore: true,
        ..Config::default()
    };
    let handle = magnetite::start(config).expect("server starts");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Doomed").await;
        bot.command("gamemode survival").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.command("kill @s").await.unwrap();
        let dead = bot
            .wait_until(Duration::from_secs(3), |b| b.survival.health == Some(0.0))
            .await
            .unwrap();
        assert!(dead, "{:?}", bot.survival.health_log);
        bot.respawn().await.unwrap();
        let spectating = bot
            .wait_until(Duration::from_secs(3), |b| b.game_mode == Some(3))
            .await
            .unwrap();
        assert!(spectating, "mode {:?}", bot.game_mode);
    });
    handle.shutdown();
}

#[test]
fn treasure_map_loot_points_at_a_structure() {
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir("survival-explorer"),
        level_seed: "12345".into(),
        ..Config::default()
    })
    .expect("server starts");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Finder").await;
        bot.command("loot give Finder loot minecraft:chests/shipwreck_map")
            .await
            .unwrap();
        let map_kind = magnetite_data::registries::DATA_COMPONENT_TYPE
            .id("minecraft:map_id")
            .unwrap() as i32;
        let found = bot
            .wait_until(Duration::from_secs(90), |b| {
                b.inventory
                    .values()
                    .any(|s| !s.is_empty() && s.components.added.iter().any(|c| c.kind == map_kind))
            })
            .await
            .unwrap();
        assert!(
            found,
            "no explorer map: {:?} chat {:?}",
            bot.inventory, bot.chat
        );
    });
    handle.shutdown();
}
