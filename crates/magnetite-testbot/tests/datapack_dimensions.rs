// Data pack dimensions like vanilla 26.3, with a custom dimension type, travel, saving and reload.

use magnetite::Config;
use magnetite_testbot::Bot;
use std::path::Path;
use std::time::{Duration, Instant};

const SKY: &str = "magnetite_test:sky";
const CAVES: &str = "magnetite_test:caves";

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

async fn said(bot: &mut Bot, cmd: &str, needle: &str) -> bool {
    bot.chat.clear();
    bot.command(cmd).await.unwrap();
    until(bot, 10, |b| b.chat.iter().any(|l| l.contains(needle))).await
}

// A pack with a low custom dimension type, a flat dimension of it and a noise dimension.
fn write_pack(world: &Path) {
    let pack = world.join("datapacks/testdims");
    let data = pack.join("data/magnetite_test");
    std::fs::create_dir_all(data.join("dimension_type")).unwrap();
    std::fs::create_dir_all(data.join("dimension")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        r#"{"pack":{"description":"Test dimensions","pack_format":101}}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("dimension_type/low_sky.json"),
        r##"{
  "ambient_light": 0.0,
  "attributes": {
    "minecraft:gameplay/respawn_anchor_works": false,
    "minecraft:visual/sky_color": "#ff8844"
  },
  "coordinate_scale": 2.0,
  "has_ceiling": false,
  "has_ender_dragon_fight": false,
  "has_skylight": true,
  "height": 128,
  "infiniburn": "#minecraft:infiniburn_overworld",
  "logical_height": 128,
  "min_y": 0,
  "monster_spawn_block_light_limit": 0,
  "monster_spawn_light_level": 0,
  "timelines": "#minecraft:in_overworld"
}"##,
    )
    .unwrap();
    std::fs::write(
        data.join("dimension/sky.json"),
        r#"{
  "type": "magnetite_test:low_sky",
  "generator": {
    "type": "minecraft:flat",
    "settings": {
      "biome": "minecraft:cherry_grove",
      "layers": [
        {"block": "minecraft:bedrock", "height": 1},
        {"block": "minecraft:stone", "height": 3},
        {"block": "minecraft:moss_block", "height": 1}
      ]
    }
  }
}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("dimension/caves.json"),
        r#"{
  "type": "minecraft:overworld",
  "generator": {
    "type": "minecraft:noise",
    "settings": "minecraft:overworld",
    "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:plains"}
  }
}"#,
    )
    .unwrap();
}

#[test]
fn data_pack_dimensions_travel_save_and_reload() {
    let dir = magnetite_testbot::temp_server_dir("datapack-dimensions");
    write_pack(&dir.join("world"));
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Voyager").await.unwrap();
        handle.command("op Voyager");
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        // The flat dimension of the custom type, five layers from y zero.
        bot.command(&format!("execute in {SKY} run tp Voyager 0.5 5 0.5"))
            .await
            .unwrap();
        assert!(
            until(&mut bot, 30, |b| b.dimension == SKY).await,
            "in {}",
            bot.dimension
        );
        bot.chunks.clear();
        assert!(
            until(&mut bot, 30, |b| b.chunks.len() > 10).await,
            "chunks {}",
            bot.chunks.len()
        );
        assert!((bot.pos[1] - 5.0).abs() < 1.0, "{:?}", bot.pos);
        assert!(
            said(
                &mut bot,
                "execute if block 0 4 0 minecraft:moss_block run say moss here",
                "moss here"
            )
            .await
        );
        bot.command("setblock 2 5 2 minecraft:gold_block")
            .await
            .unwrap();
        // The noise dimension of the vanilla type generates terrain.
        bot.command(&format!("execute in {CAVES} run tp Voyager 0.5 200 0.5"))
            .await
            .unwrap();
        assert!(until(&mut bot, 30, |b| b.dimension == CAVES).await);
        bot.chunks.clear();
        assert!(until(&mut bot, 60, |b| b.chunks.len() > 10).await);
        // The idle sky world unloads while the player is away.
        bot.poll_for(Duration::from_millis(6000)).await.unwrap();
        bot.command(&format!("execute in {SKY} run tp Voyager 8.5 5 8.5"))
            .await
            .unwrap();
        assert!(until(&mut bot, 30, |b| b.dimension == SKY).await);
        bot.poll_for(Duration::from_millis(1000)).await.unwrap();
        // It loaded again from disk with the block, and conditions follow execute in.
        assert!(
            said(
                &mut bot,
                "execute if block 2 5 2 minecraft:gold_block run say gold kept",
                "gold kept"
            )
            .await,
            "{:?}",
            bot.chat
        );
        assert!(
            said(
                &mut bot,
                "execute in minecraft:overworld if block 2 5 2 minecraft:air run say overworld air",
                "overworld air"
            )
            .await,
            "{:?}",
            bot.chat
        );
    });
    handle.shutdown();
    let folder = dir.join("world/dimensions/magnetite_test/sky/region");
    let regions = std::fs::read_dir(&folder).map(|d| d.count()).unwrap_or(0);
    assert!(regions > 0, "no region files in {}", folder.display());

    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Voyager").await.unwrap();
        assert_eq!(
            bot.dimension, SKY,
            "the player stays in the custom dimension"
        );
        assert!((bot.pos[0] - 8.5).abs() < 2.0, "{:?}", bot.pos);
        assert!(until(&mut bot, 30, |b| b.chunks.len() > 10).await);
        assert!(
            said(
                &mut bot,
                "execute if block 2 5 2 minecraft:gold_block run say saved gold",
                "saved gold"
            )
            .await,
            "{:?}",
            bot.chat
        );
        // Dying there sends the player to the overworld spawn, there is no bed.
        bot.command("kill Voyager").await.unwrap();
        bot.poll_for(Duration::from_millis(1000)).await.unwrap();
        bot.respawn().await.unwrap();
        assert!(
            until(&mut bot, 30, |b| b.dimension == "minecraft:overworld").await,
            "respawned in {}",
            bot.dimension
        );
    });
    handle.shutdown();
}
