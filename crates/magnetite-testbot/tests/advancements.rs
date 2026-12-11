// Advancements through a real client, rewards, recipe book, toasts, saved progress and triggers hooked at gameplay.

use magnetite::Config;
use magnetite_testbot::Bot;
use std::path::Path;
use std::time::{Duration, Instant};

// The advancement registry is shared by the process, so every server here loads the same pack.
const TRIGGERS: [&str; 3] = ["bred_animals", "used_totem", "target_hit"];

fn server_in(dir: &Path) -> magnetite::Handle {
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
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        workers: 4,
        plugins: false,
        server_dir: dir.to_owned(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts")
}

fn server(name: &str) -> magnetite::Handle {
    server_in(&magnetite_testbot::temp_server_dir(name))
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

async fn wait_done(bot: &mut Bot, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !bot.advancements.completed(id) {
        assert!(
            Instant::now() < deadline,
            "{id} never completed, added {:?} chat {:?}",
            bot.advancements
                .updates
                .iter()
                .flat_map(|u| u.added.iter().map(|a| a.advancement.id.clone()))
                .take(6)
                .collect::<Vec<_>>(),
            (&bot.chat, bot.advancements.updates.len())
        );
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
    }
}

#[test]
fn log_pickup_unlocks_recipe_command_grants_with_toast_and_progress_persists() {
    let dir = magnetite_testbot::temp_server_dir("advancements");
    let handle = server_in(&dir);
    rt().block_on(async {
        handle.command("op Alice");
        let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
        a.poll_for(Duration::from_millis(800)).await.unwrap();
        // The client starts with a reset update and the crafting table recipe from the tick trigger.
        assert!(a.advancements.updates.first().is_some_and(|u| u.reset));
        assert!(a.advancements.recipes.iter().any(|r| !r.entries.is_empty()));
        let before = a.advancements.recipes.len();
        // Picking up a log earns the planks recipe advancement and unlocks the recipe.
        a.command("summon item ~ ~ ~ {Item:{id:\"minecraft:oak_log\",count:1}}")
            .await
            .unwrap();
        a.poll_for(Duration::from_millis(1500)).await.unwrap();
        assert!(
            a.advancements.recipes.len() > before
                && a.advancements
                    .recipes
                    .iter()
                    .skip(before)
                    .any(|r| !r.entries.is_empty()),
            "recipe book {:?}",
            a.advancements.recipes.len()
        );
        // A displayed advancement from the command shows up as added and finished.
        a.command("advancement grant Alice only minecraft:story/mine_stone")
            .await
            .unwrap();
        a.poll_for(Duration::from_millis(600)).await.unwrap();
        assert!(a.advancements.added("minecraft:story/mine_stone"));
        assert!(a.advancements.completed("minecraft:story/mine_stone"));
        let shown = a
            .advancements
            .updates
            .iter()
            .flat_map(|u| u.added.iter())
            .find(|p| p.advancement.id == "minecraft:story/mine_stone")
            .unwrap();
        assert!(
            shown
                .advancement
                .value
                .display
                .as_ref()
                .is_some_and(|d| d.show_toast)
        );
        assert!(
            a.chat.iter().any(|l| l.contains("advancement")),
            "{:?}",
            a.chat
        );
        a.command("advancement revoke Alice only minecraft:story/mine_stone")
            .await
            .unwrap();
        a.poll_for(Duration::from_millis(400)).await.unwrap();
        a.command("advancement grant Alice only minecraft:story/mine_stone")
            .await
            .unwrap();
        a.poll_for(Duration::from_millis(400)).await.unwrap();
    });
    handle.shutdown();
    let file = std::fs::read_dir(dir.join("world/players/advancements"))
        .expect("advancement folder")
        .flatten()
        .next()
        .expect("progress file")
        .path();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("minecraft:story/mine_stone"), "{text}");
    assert!(
        text.contains("minecraft:recipes/building_blocks/oak_planks"),
        "{text}"
    );
    assert!(text.contains("\"done\": true"), "{text}");
    // After a restart the earned advancement is still earned.
    let handle = server_in(&dir);
    rt().block_on(async {
        handle.command("op Alice");
        let mut a = Bot::connect(handle.addr, "Alice").await.unwrap();
        a.poll_for(Duration::from_millis(800)).await.unwrap();
        assert!(a.advancements.completed("minecraft:story/mine_stone"));
        a.command("advancement grant Alice only minecraft:story/mine_stone")
            .await
            .unwrap();
        a.poll_for(Duration::from_millis(1500)).await.unwrap();
        assert!(
            a.chat.iter().any(|l| l.contains("advancement")),
            "{:?}",
            a.chat
        );
    });
    handle.shutdown();
}

#[test]
fn bred_animals_fires_for_the_feeder() {
    let handle = server("trig-bred");
    rt().block_on(async {
        handle.command("op Farmer");
        let mut bot = Bot::connect(handle.addr, "Farmer").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Farmer minecraft:wheat 4").await.unwrap();
        bot.command("summon cow ~2 ~ ~").await.unwrap();
        bot.command("summon cow ~2 ~ ~2").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let k = magnetite_data::registries::ENTITY_TYPE
            .id("minecraft:cow")
            .unwrap() as i32;
        let cows: Vec<i32> = bot
            .kinds
            .iter()
            .filter(|&(_, &kind)| kind == k)
            .map(|(&id, _)| id)
            .collect();
        assert_eq!(cows.len(), 2);
        for &cow in &cows {
            for _ in 0..3 {
                if let Some(p) = bot.others.get(&cow).copied() {
                    bot.walk_near(p, 1.5, 0.8).await.unwrap();
                    bot.look_at(p);
                }
                bot.interact_entity(cow).await.unwrap();
                bot.poll_for(Duration::from_millis(150)).await.unwrap();
            }
        }
        wait_done(&mut bot, "t:bred_animals").await;
    });
    handle.shutdown();
}

#[test]
fn used_totem_fires_when_a_totem_saves_the_player() {
    let handle = server("trig-totem");
    rt().block_on(async {
        handle.command("op Alice");
        let mut bot = Bot::connect(handle.addr, "Alice").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("item replace entity Alice weapon.offhand with minecraft:totem_of_undying")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.command("damage Alice 1000 minecraft:magic")
            .await
            .unwrap();
        wait_done(&mut bot, "t:used_totem").await;
    });
    handle.shutdown();
}

#[test]
fn target_hit_fires_when_an_arrow_hits_a_target_block() {
    let handle = server("trig-target");
    rt().block_on(async {
        handle.command("op Archer");
        let mut bot = Bot::connect(handle.addr, "Archer").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Archer minecraft:bow").await.unwrap();
        bot.command("give Archer minecraft:arrow 8").await.unwrap();
        let p = bot.pos;
        let t = [
            p[0].floor() as i32 + 6,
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
        bot.look_at([
            f64::from(t[0]) + 0.5,
            f64::from(t[1]) + 0.5,
            f64::from(t[2]) + 0.5,
        ]);
        bot.use_in_air(0).await.unwrap();
        bot.ticks(25).await.unwrap();
        bot.dig_action(6, [0, 0, 0], 0).await.unwrap();
        wait_done(&mut bot, "t:target_hit").await;
    });
    handle.shutdown();
}
