// Data pack biomes like vanilla 26.3, in a pack dimension, the fill and locate commands and saving.

use magnetite::Config;
use magnetite_testbot::Bot;
use std::path::Path;
use std::time::{Duration, Instant};

const MEADOW: &str = "magnetite_test:meadow";
const BIOME: &str = "magnetite_test:glade";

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

// A pack with a biome, a tag that names it and a flat dimension made of it.
fn write_pack(world: &Path) {
    let pack = world.join("datapacks/testbiomes");
    let data = pack.join("data/magnetite_test");
    std::fs::create_dir_all(data.join("worldgen/biome")).unwrap();
    std::fs::create_dir_all(data.join("dimension")).unwrap();
    std::fs::create_dir_all(pack.join("data/minecraft/tags/worldgen/biome")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        r#"{"pack":{"description":"Test biomes","pack_format":101}}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("worldgen/biome/glade.json"),
        r##"{
  "temperature": 0.7,
  "downfall": 0.8,
  "has_precipitation": true,
  "effects": {"water_color": "#3f76e4", "grass_color": "#40ff60", "foliage_color": "#30c050"},
  "attributes": {"minecraft:visual/sky_color": "#88aaff"},
  "carvers": ["minecraft:cave"],
  "features": [[], [], [], [], [], [], ["minecraft:ore_dirt"], [], [], ["minecraft:trees_plains"]]
}"##,
    )
    .unwrap();
    std::fs::write(
        pack.join("data/minecraft/tags/worldgen/biome/is_forest.json"),
        r#"{"values": ["magnetite_test:glade"]}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("dimension/meadow.json"),
        r#"{
  "type": "minecraft:overworld",
  "generator": {
    "type": "minecraft:flat",
    "settings": {
      "biome": "magnetite_test:glade",
      "layers": [
        {"block": "minecraft:bedrock", "height": 1},
        {"block": "minecraft:grass_block", "height": 1}
      ]
    }
  }
}"#,
    )
    .unwrap();
}

#[test]
fn data_pack_biomes_join_fill_locate_and_save() {
    let dir = magnetite_testbot::temp_server_dir("custom-biomes");
    write_pack(&dir.join("world"));
    let handle = server(&dir);
    rt().block_on(async {
        // Joining at all means the client took the registry with the new biome.
        let mut bot = Bot::connect(handle.addr, "Botanist").await.unwrap();
        handle.command("op Botanist");
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command(&format!("execute in {MEADOW} run tp Botanist 0.5 -62 0.5"))
            .await
            .unwrap();
        assert!(until(&mut bot, 30, |b| b.dimension == MEADOW).await);
        bot.chunks.clear();
        assert!(until(&mut bot, 30, |b| b.chunks.len() > 10).await);
        assert!(
            said(
                &mut bot,
                &format!("execute if biome 0 -62 0 {BIOME} run say glade here"),
                "glade here"
            )
            .await,
            "{:?}",
            bot.chat
        );
        assert!(
            said(
                &mut bot,
                "execute if biome 0 -62 0 #minecraft:is_forest run say tagged glade",
                "tagged glade"
            )
            .await,
            "{:?}",
            bot.chat
        );
        // The overworld takes the biome through the fill command and finds it.
        bot.command("execute in minecraft:overworld run tp Botanist 0.5 -60 0.5")
            .await
            .unwrap();
        assert!(until(&mut bot, 30, |b| b.dimension == "minecraft:overworld").await);
        bot.chunks.clear();
        assert!(until(&mut bot, 30, |b| b.chunks.len() > 10).await);
        assert!(
            said(
                &mut bot,
                &format!("fillbiome 0 -64 0 15 -48 15 {BIOME}"),
                "biome entry/entries set"
            )
            .await,
            "{:?}",
            bot.chat
        );
        assert!(
            said(
                &mut bot,
                &format!("execute if biome 4 -60 4 {BIOME} run say filled glade"),
                "filled glade"
            )
            .await,
            "{:?}",
            bot.chat
        );
    });
    handle.shutdown();

    // The filled cells come back by key after a restart.
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Botanist").await.unwrap();
        assert!(until(&mut bot, 30, |b| b.chunks.len() > 10).await);
        assert!(
            said(
                &mut bot,
                &format!("execute if biome 4 -60 4 {BIOME} run say kept glade"),
                "kept glade"
            )
            .await,
            "{:?}",
            bot.chat
        );
    });
    handle.shutdown();
}
