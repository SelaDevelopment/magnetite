// The living world through a real client, falling sand and spreading water.

use magnetite::Config;
use magnetite_data::blocks::default_state;
use magnetite_data::registries::ENTITY_TYPE;
use magnetite_testbot::Bot;
use std::time::{Duration, Instant};

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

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

async fn until(bot: &mut Bot, secs: u64, f: impl Fn(&Bot) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
        if f(bot) {
            return true;
        }
    }
    false
}

#[test]
fn sand_placed_in_the_air_falls_and_lands() {
    let handle = server("ticking-sand");
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Faller").await.unwrap();
        handle.command("op Faller");
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("gamemode creative").await.unwrap();
        bot.command("give Faller sand 8").await.unwrap();
        let b = [
            bot.pos[0].floor() as i32,
            bot.pos[1].floor() as i32,
            bot.pos[2].floor() as i32,
        ];
        let ledge = [b[0] + 2, b[1] + 2, b[2]];
        bot.command(&format!(
            "setblock {} {} {} stone",
            ledge[0], ledge[1], ledge[2]
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(800)).await.unwrap();
        bot.use_item_on(ledge, 5, [1.0, 0.5, 0.5]).await.unwrap();
        let sand = default_state("sand").unwrap() as i32;
        let landing = [ledge[0] + 1, b[1], ledge[2]];
        let fell = until(&mut bot, 15, |bot| bot.blocks.get(&landing) == Some(&sand)).await;
        let falling = ENTITY_TYPE.id("minecraft:falling_block").unwrap() as i32;
        assert!(
            bot.kinds.values().any(|&k| k == falling),
            "falling block seen"
        );
        assert!(fell, "sand landed at {landing:?}, blocks {:?}", bot.blocks);
    });
    handle.shutdown();
}

#[test]
fn water_bucket_water_spreads() {
    let handle = server("ticking-water");
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Waterer").await.unwrap();
        handle.command("op Waterer");
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("give Waterer water_bucket").await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let b = [
            bot.pos[0].floor() as i32 + 2,
            bot.pos[1].floor() as i32 - 1,
            bot.pos[2].floor() as i32,
        ];
        bot.look_at([b[0] as f64 + 0.5, b[1] as f64 + 1.0, b[2] as f64 + 0.5]);
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
        bot.use_item().await.unwrap();
        let water = default_state("water").unwrap() as i32;
        let ok = until(&mut bot, 15, |bot| {
            bot.blocks
                .iter()
                .filter(|(_, s)| **s > water && **s < water + 16)
                .count()
                >= 8
        })
        .await;
        assert!(ok, "water spread, blocks {:?}", bot.blocks);
    });
    handle.shutdown();
}

#[test]
fn standing_in_a_cactus_hurts() {
    let handle = server("ticking-cactus");
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Prickly").await.unwrap();
        handle.command("op Prickly");
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let b = [
            bot.pos[0].floor() as i32,
            bot.pos[1].floor() as i32,
            bot.pos[2].floor() as i32,
        ];
        // Like vanilla, a cactus only survives on sand, so the ground under it changes first.
        bot.command(&format!("setblock {} {} {} sand", b[0], b[1] - 1, b[2]))
            .await
            .unwrap();
        bot.command(&format!("setblock {} {} {} cactus", b[0], b[1], b[2]))
            .await
            .unwrap();
        let me = bot.entity_id;
        let hurt = until(&mut bot, 10, |bot| bot.damaged.contains(&me)).await;
        assert!(
            hurt,
            "cactus damage reached the bot, damaged {:?} chat {:?} pos {:?}",
            bot.damaged, bot.chat, bot.pos
        );
    });
    handle.shutdown();
}

#[test]
fn bone_meal_grows_a_sapling_into_a_tree() {
    let handle = server("ticking-tree");
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Forester").await.unwrap();
        handle.command("op Forester");
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("give Forester bone_meal 64").await.unwrap();
        let b = [
            bot.pos[0].floor() as i32 + 2,
            bot.pos[1].floor() as i32,
            bot.pos[2].floor() as i32,
        ];
        bot.command(&format!("setblock {} {} {} oak_sapling", b[0], b[1], b[2]))
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(800)).await.unwrap();
        let log = default_state("oak_log").unwrap() as i32;
        let logs = log..log + 3;
        let mut grown = false;
        for _ in 0..40 {
            bot.use_item_on(b, 1, [0.5, 1.0, 0.5]).await.unwrap();
            bot.poll_for(Duration::from_millis(300)).await.unwrap();
            if bot.blocks.values().any(|s| logs.contains(s)) {
                grown = true;
                break;
            }
        }
        assert!(grown, "a tree grew from the sapling");
    });
    handle.shutdown();
}

#[test]
fn bone_meal_ripens_wheat() {
    let handle = server("ticking-wheat");
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Farmer").await.unwrap();
        handle.command("op Farmer");
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("give Farmer bone_meal 64").await.unwrap();
        let b = [
            bot.pos[0].floor() as i32 + 2,
            bot.pos[1].floor() as i32,
            bot.pos[2].floor() as i32,
        ];
        bot.command(&format!("setblock {} {} {} farmland", b[0], b[1] - 1, b[2]))
            .await
            .unwrap();
        bot.command(&format!("setblock {} {} {} wheat", b[0], b[1], b[2]))
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(800)).await.unwrap();
        let young = default_state("wheat").unwrap() as i32;
        let mut grown = false;
        for _ in 0..30 {
            bot.use_item_on(b, 1, [0.5, 1.0, 0.5]).await.unwrap();
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            if bot.blocks.get(&b).is_some_and(|s| *s >= young + 5) {
                grown = true;
                break;
            }
        }
        assert!(grown, "wheat aged, state {:?}", bot.blocks.get(&b));
    });
    handle.shutdown();
}
