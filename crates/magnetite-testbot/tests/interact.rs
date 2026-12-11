// Digging, placing and item use against an in process server on a flat world.

use magnetite::Config;
use magnetite_data::blocks::{by_name, default_state};
use magnetite_data::registries::{ENTITY_TYPE, ITEM};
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

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn item_id(name: &str) -> i32 {
    ITEM.id(name).unwrap() as i32
}

fn state(name: &str) -> i32 {
    default_state(name).unwrap() as i32
}

// An operator bot in a game mode with a block to work on one step to the side and below.
async fn setup(handle: &magnetite::Handle, name: &str, mode: &str, block: &str) -> (Bot, [i32; 3]) {
    let mut bot = Bot::connect(handle.addr, name).await.unwrap();
    handle.command(&format!("op {name}"));
    bot.poll_for(Duration::from_millis(400)).await.unwrap();
    bot.command(&format!("gamemode {mode}")).await.unwrap();
    bot.poll_for(Duration::from_millis(300)).await.unwrap();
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
    (bot, at)
}

fn dirt_items(bot: &Bot) -> usize {
    let kind = ENTITY_TYPE.id("minecraft:item").unwrap() as i32;
    bot.kinds
        .iter()
        .filter(|&(id, &k)| {
            k == kind
                && bot
                    .item_of(*id)
                    .is_some_and(|s| s.item == item_id("minecraft:dirt"))
        })
        .count()
}

#[test]
fn survival_digs_dirt_with_vanilla_timing() {
    let handle = server("interact-dig");
    rt().block_on(async {
        let (mut bot, at) = setup(&handle, "Digger", "survival", "minecraft:dirt").await;
        bot.start_dig(at, 1).await.unwrap();
        bot.ticks(6).await.unwrap();
        assert_eq!(
            bot.blocks.get(&at),
            Some(&state("minecraft:dirt")),
            "still there"
        );
        // Bare hands on dirt need fifteen ticks, a stop packet before that waits for progress.
        bot.stop_dig(at, 1).await.unwrap();
        bot.ticks(2).await.unwrap();
        assert_eq!(
            bot.blocks.get(&at),
            Some(&state("minecraft:dirt")),
            "not yet"
        );
        assert!(
            bot.wait_block(at, |s| s == 0, Duration::from_secs(2))
                .await
                .unwrap(),
            "delayed destroy finished the block"
        );
        bot.ticks(10).await.unwrap();
        assert_eq!(dirt_items(&bot), 1, "dirt dropped");
    });
    handle.shutdown();
}

#[test]
fn survival_stop_after_full_progress_breaks_at_once() {
    let handle = server("interact-dig-full");
    rt().block_on(async {
        let (mut bot, at) = setup(&handle, "Digger2", "survival", "minecraft:dirt").await;
        bot.start_dig(at, 1).await.unwrap();
        bot.ticks(15).await.unwrap();
        bot.stop_dig(at, 1).await.unwrap();
        assert!(
            bot.wait_block(at, |s| s == 0, Duration::from_secs(2))
                .await
                .unwrap(),
            "broken"
        );
        bot.ticks(10).await.unwrap();
        assert_eq!(dirt_items(&bot), 1, "dirt dropped");
    });
    handle.shutdown();
}

#[test]
fn creative_breaks_instantly_without_drops() {
    let handle = server("interact-creative");
    rt().block_on(async {
        let (mut bot, at) = setup(&handle, "Builder", "creative", "minecraft:stone").await;
        bot.start_dig(at, 1).await.unwrap();
        assert!(
            bot.wait_block(at, |s| s == 0, Duration::from_millis(600))
                .await
                .unwrap(),
            "instant break"
        );
        bot.ticks(8).await.unwrap();
        let kind = ENTITY_TYPE.id("minecraft:item").unwrap() as i32;
        assert!(
            !bot.kinds.values().any(|&k| k == kind),
            "no drops in creative"
        );
    });
    handle.shutdown();
}

#[test]
fn placing_stone_consumes_the_item_and_entities_block_it() {
    let handle = server("interact-place");
    rt().block_on(async {
        let (mut bot, at) = setup(&handle, "Placer", "survival", "minecraft:stone").await;
        handle.command("give Placer minecraft:stone 5");
        bot.ticks(6).await.unwrap();
        assert_eq!(
            bot.inventory.get(&0).map(|s| (s.item, s.count)),
            Some((item_id("minecraft:stone"), 5)),
            "stone in the hotbar"
        );
        // Place on top of the stone block next to the bot.
        bot.use_on(at, 1, 0).await.unwrap();
        let above = [at[0], at[1] + 1, at[2]];
        assert!(
            bot.wait_block(
                above,
                |s| s == state("minecraft:stone"),
                Duration::from_secs(2)
            )
            .await
            .unwrap(),
            "stone placed"
        );
        bot.ticks(4).await.unwrap();
        assert_eq!(
            bot.inventory.get(&0).map(|s| s.count),
            Some(4),
            "one consumed"
        );
        // The block below the bot itself is obstructed by the bot.
        let below = [
            bot.pos[0].floor() as i32,
            bot.pos[1].floor() as i32 - 1,
            bot.pos[2].floor() as i32,
        ];
        let inside = [below[0], below[1] + 1, below[2]];
        bot.use_on(below, 1, 0).await.unwrap();
        bot.ticks(6).await.unwrap();
        assert_ne!(
            bot.blocks.get(&inside),
            Some(&state("minecraft:stone")),
            "placing into a player is refused"
        );
        assert_eq!(
            bot.inventory.get(&0).map(|s| s.count),
            Some(4),
            "nothing consumed"
        );
    });
    handle.shutdown();
}

#[test]
fn hoe_tills_dirt_into_farmland() {
    let handle = server("interact-hoe");
    rt().block_on(async {
        let (mut bot, at) = setup(&handle, "Farmer", "survival", "minecraft:dirt").await;
        handle.command("give Farmer minecraft:wooden_hoe 1");
        bot.ticks(6).await.unwrap();
        assert_eq!(
            bot.inventory.get(&0).map(|s| s.item),
            Some(item_id("minecraft:wooden_hoe"))
        );
        bot.use_on(at, 1, 0).await.unwrap();
        let farmland = by_name("minecraft:farmland")
            .unwrap()
            .state_with(&[("moisture", "0")])
            .unwrap() as i32;
        assert!(
            bot.wait_block(at, |s| s == farmland, Duration::from_secs(2))
                .await
                .unwrap(),
            "dirt became farmland"
        );
        bot.ticks(4).await.unwrap();
        let hoe = bot.inventory.get(&0).expect("hoe still held");
        assert_eq!(hoe.item, item_id("minecraft:wooden_hoe"));
        assert!(!hoe.components.added.is_empty(), "hoe took damage");
    });
    handle.shutdown();
}
