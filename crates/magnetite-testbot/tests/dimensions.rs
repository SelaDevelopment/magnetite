// The nether and the end next to the overworld, portals, travel and saving.

use magnetite::Config;
use magnetite_data::registries::ITEM;
use magnetite_testbot::Bot;
use std::path::Path;
use std::time::{Duration, Instant};

const NETHER: &str = "minecraft:the_nether";
const END: &str = "minecraft:the_end";

fn server(dir: &Path) -> magnetite::Handle {
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        simulation_distance: 3,
        workers: 4,
        plugins: false,
        server_dir: dir.to_owned(),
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

async fn until(bot: &mut Bot, secs: u64, f: impl Fn(&Bot) -> bool) -> bool {
    let start = Instant::now();
    while !f(bot) && start.elapsed() < Duration::from_secs(secs) {
        bot.poll_for(Duration::from_millis(50)).await.unwrap();
    }
    f(bot)
}

async fn join(handle: &magnetite::Handle, name: &str) -> Bot {
    let mut bot = Bot::connect(handle.addr, name).await.unwrap();
    handle.command(&format!("op {name}"));
    bot.poll_for(Duration::from_millis(500)).await.unwrap();
    bot
}

// Obsidian frame with the inside at x+1 and x+2, feet level at gy.
async fn frame(bot: &mut Bot, bx: i32, gy: i32, bz: i32) {
    for x in 1..=2 {
        for y in [gy - 1, gy + 3] {
            bot.command(&format!("setblock {} {y} {bz} minecraft:obsidian", bx + x))
                .await
                .unwrap();
        }
    }
    for x in [0, 3] {
        for y in gy..gy + 3 {
            bot.command(&format!("setblock {} {y} {bz} minecraft:obsidian", bx + x))
                .await
                .unwrap();
        }
    }
    bot.poll_for(Duration::from_millis(500)).await.unwrap();
}

#[test]
fn nether_portal_round_trip_and_restart() {
    let dir = magnetite_testbot::temp_server_dir("dimensions-nether");
    let handle = server(&dir);
    let spot = rt().block_on(async {
        let mut bot = join(&handle, "Walker").await;
        assert_eq!(bot.dimension, "minecraft:overworld");
        let gy = bot.pos[1].floor() as i32;
        let (bx, bz) = (bot.pos[0].floor() as i32 + 4, bot.pos[2].floor() as i32);
        frame(&mut bot, bx, gy, bz).await;
        let flint = ITEM.id("minecraft:flint_and_steel").unwrap();
        bot.command("give Walker minecraft:flint_and_steel")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert!(bot.inventory.values().any(|s| s.item == flint as i32));
        bot.select_slot(0).await.unwrap();
        bot.use_on([bx + 1, gy - 1, bz], 1, 0).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        // Stand in the portal and wait for the travel time.
        bot.command(&format!("tp Walker {}.5 {gy} {bz}.5", bx + 1))
            .await
            .unwrap();
        assert!(
            until(&mut bot, 90, |b| b.dimension == NETHER).await,
            "arrived in the nether at {:?}",
            bot.pos
        );
        // The nether portal sits at the scaled spot.
        let want = [(bx as f64 + 1.5) / 8.0, (bz as f64 + 0.5) / 8.0];
        assert!(
            (bot.pos[0] - want[0]).abs() < 20.0 && (bot.pos[2] - want[1]).abs() < 20.0,
            "nether position {:?} near {want:?}",
            bot.pos
        );
        // Step out of the portal and wait out the cooldown, then walk back in.
        let here = bot.pos;
        let out = [here[0], here[1], here[2] + 3.0];
        bot.walk_to(out, 0.3).await.unwrap();
        bot.poll_for(Duration::from_millis(1500)).await.unwrap();
        bot.walk_to(here, 0.3).await.unwrap();
        assert!(
            until(&mut bot, 30, |b| b.dimension == "minecraft:overworld").await,
            "returned to the overworld"
        );
        assert!(
            (bot.pos[0] - (bx as f64 + 1.5)).abs() < 2.5
                && (bot.pos[2] - (bz as f64 + 0.5)).abs() < 2.5,
            "back at the first portal {:?}",
            bot.pos
        );
        // Go again and stay in the nether over a restart.
        bot.walk_to([bot.pos[0], bot.pos[1], bot.pos[2] + 3.0], 0.3)
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(1500)).await.unwrap();
        bot.walk_to([bx as f64 + 1.5, gy as f64, bz as f64 + 0.5], 0.3)
            .await
            .unwrap();
        assert!(until(&mut bot, 90, |b| b.dimension == NETHER).await);
        bot.poll_for(Duration::from_millis(1000)).await.unwrap();
        bot.pos
    });
    handle.shutdown();
    let handle = server(&dir);
    rt().block_on(async {
        let bot = Bot::connect(handle.addr, "Walker").await.unwrap();
        assert_eq!(bot.dimension, NETHER);
        assert!((bot.pos[0] - spot[0]).abs() < 2.0, "{:?} {spot:?}", bot.pos);
    });
    handle.shutdown();
}

#[test]
fn end_portal_leads_to_the_platform() {
    let dir = magnetite_testbot::temp_server_dir("dimensions-end");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Ender").await;
        let gy = bot.pos[1].floor() as i32;
        let (bx, bz) = (bot.pos[0].floor() as i32 + 4, bot.pos[2].floor() as i32);
        bot.command(&format!(
            "setblock {bx} {} {bz} minecraft:end_portal",
            gy - 1
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        bot.command(&format!("tp Ender {bx}.5 {} {bz}.5", gy - 1))
            .await
            .unwrap();
        assert!(until(&mut bot, 90, |b| b.dimension == END).await);
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert!(
            (bot.pos[0] - 100.5).abs() < 1.0 && (bot.pos[2] - 0.5).abs() < 1.0,
            "on the platform {:?}",
            bot.pos
        );
    });
    handle.shutdown();
}

#[test]
fn dragon_death_opens_exit_portal_and_gateway() {
    use magnetite_data::blocks::default_state;
    let dir = magnetite_testbot::temp_server_dir("dimensions-dragon");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Hero").await;
        let gy = bot.pos[1].floor() as i32;
        let (bx, bz) = (bot.pos[0].floor() as i32 + 4, bot.pos[2].floor() as i32);
        bot.command(&format!(
            "setblock {bx} {} {bz} minecraft:end_portal",
            gy - 1
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        bot.command(&format!("tp Hero {bx}.5 {} {bz}.5", gy - 1))
            .await
            .unwrap();
        assert!(until(&mut bot, 90, |b| b.dimension == END).await);
        bot.command("tp Hero 0.5 100 0.5").await.unwrap();
        assert!(until(&mut bot, 90, |b| b.chunks.contains(&(0, 0))).await);
        handle.command("magnetite:end_dragon_killed");
        let portal = default_state("minecraft:end_portal").unwrap() as i32;
        let egg = default_state("minecraft:dragon_egg").unwrap() as i32;
        assert!(
            until(&mut bot, 20, |b| {
                b.blocks.values().any(|&s| s == portal) && b.blocks.values().any(|&s| s == egg)
            })
            .await,
            "portal and egg appeared"
        );
    });
    handle.shutdown();
    assert!(
        dir.join("world/dimensions/minecraft/the_end/data/minecraft/ender_dragon_fight.dat")
            .exists(),
        "end fight state saved"
    );
}

#[test]
fn dying_in_the_nether_respawns_in_the_overworld() {
    let dir = magnetite_testbot::temp_server_dir("dimensions-death");
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = join(&handle, "Mortal").await;
        let gy = bot.pos[1].floor() as i32;
        let (bx, bz) = (bot.pos[0].floor() as i32 + 4, bot.pos[2].floor() as i32);
        frame(&mut bot, bx, gy, bz).await;
        bot.command("give Mortal minecraft:flint_and_steel")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.select_slot(0).await.unwrap();
        bot.use_on([bx + 1, gy - 1, bz], 1, 0).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command(&format!("tp Mortal {}.5 {gy} {bz}.5", bx + 1))
            .await
            .unwrap();
        assert!(until(&mut bot, 90, |b| b.dimension == NETHER).await);
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("kill Mortal").await.unwrap();
        bot.poll_for(Duration::from_millis(1000)).await.unwrap();
        bot.respawn().await.unwrap();
        assert!(
            until(&mut bot, 30, |b| b.dimension == "minecraft:overworld").await,
            "respawned in the overworld"
        );
        let (swaps, ns) = magnetite::swap_stats();
        assert!(swaps > 0);
        println!("world swap {} ns average over {swaps}", ns / swaps);
        assert!(ns / swaps < 100_000, "a swap takes microseconds");
    });
    handle.shutdown();
}
