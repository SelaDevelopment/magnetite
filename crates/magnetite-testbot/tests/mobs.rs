// Mob tests against an in process server, hostile mobs, explosions, breeding, spawning caps, behaviours and special mobs.

use magnetite::Config;
use magnetite_data::registries::{ENTITY_TYPE, ITEM, MOB_EFFECT};
use magnetite_protocol::types::MetaValue;
use magnetite_testbot::Bot;
use std::path::Path;
use std::time::{Duration, Instant};

// The advancement registry is shared by the process, so every server here loads the same pack.
const TRIGGERS: [&str; 1] = ["cured_zombie_villager"];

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
        view_distance: 4,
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

fn kind_id(name: &str) -> i32 {
    ENTITY_TYPE.id(&format!("minecraft:{name}")).unwrap() as i32
}

fn count_of(bot: &Bot, name: &str) -> usize {
    let k = kind_id(name);
    bot.kinds
        .iter()
        .filter(|&(id, &kind)| kind == k && !bot.removed.contains(id))
        .count()
}

// Places the held block on the ground three blocks away and returns where it went.
async fn place_block(bot: &mut Bot, dx: i32) -> [i32; 3] {
    let ground = [
        bot.pos[0].floor() as i32 + dx,
        bot.pos[1].floor() as i32 - 1,
        bot.pos[2].floor() as i32,
    ];
    bot.use_on(ground, 1, 0).await.unwrap();
    bot.poll_for(Duration::from_millis(500)).await.unwrap();
    [ground[0], ground[1] + 1, ground[2]]
}

async fn run(bot: &mut Bot, cmd: &str) {
    bot.command(cmd).await.unwrap();
    bot.poll_for(Duration::from_millis(150)).await.unwrap();
}

// Polls until a condition on what the bot saw holds, false when the time ran out.
async fn wait_until(bot: &mut Bot, secs: u64, done: impl Fn(&Bot) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if done(bot) {
            return true;
        }
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
    }
    done(bot)
}

async fn tracked(bot: &mut Bot, kind: &str) -> i32 {
    let name = format!("minecraft:{kind}");
    assert!(
        wait_until(bot, 10, |b| b.entity_of_type(&name).is_some()).await,
        "no {kind} was tracked"
    );
    bot.entity_of_type(&name).unwrap()
}

fn heard(bot: &Bot, sound: &str) -> bool {
    bot.observed.sounds.iter().any(|s| s == sound)
}

fn has_event(bot: &Bot, id: i32, event: i8) -> bool {
    bot.events.contains(&(id, event))
}

fn meta(bot: &Bot, id: i32, index: u8) -> Option<MetaValue> {
    bot.meta
        .get(&id)?
        .iter()
        .find(|v| v.index == index)
        .map(|v| v.value.clone())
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

fn meta_of(bot: &Bot, id: i32, index: u8) -> Option<&MetaValue> {
    bot.meta
        .get(&id)?
        .iter()
        .find(|v| v.index == index)
        .map(|v| &v.value)
}

// A block state property, decoded like the state ids count them.
fn prop(state: u32, key: &str) -> Option<&'static str> {
    let b = magnetite_data::blocks::block_of_state(state)?;
    let mut idx = state - b.first_state;
    for (name, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *name == key {
            return Some(vals[(idx % n) as usize]);
        }
        idx /= n;
    }
    None
}

fn effect_id(name: &str) -> i32 {
    MOB_EFFECT.id(name).unwrap() as i32
}

#[test]
fn creeper_explodes_and_breaks_blocks() {
    let handle = server("mob-creeper");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Boom").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("summon creeper ~3 ~ ~").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        let creeper = loop {
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
            if let Some(id) = bot.entity_of_type("minecraft:creeper") {
                break id;
            }
            assert!(Instant::now() < deadline, "no creeper was tracked");
        };
        while !bot.removed.contains(&creeper) {
            assert!(Instant::now() < deadline, "the creeper never exploded");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let air = bot.blocks.values().filter(|&&s| s == 0).count();
        assert!(air > 5, "explosion broke only {air} blocks");
    });
    handle.shutdown();
}

#[test]
fn zombie_chases_and_hurts_a_survival_player() {
    let handle = server("mob-zombie");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Prey").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("summon zombie ~8 ~ ~").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            let health = bot.survival.health.unwrap_or(20.0);
            if health < 20.0 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the zombie never hurt the player"
            );
        }
    });
    handle.shutdown();
}

#[test]
fn tnt_explodes_after_its_fuse() {
    let handle = server("mob-tnt");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Fuse").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("summon tnt ~6 ~ ~").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(12);
        let tnt = loop {
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
            if let Some(id) = bot.entity_of_type("minecraft:tnt") {
                break id;
            }
            assert!(Instant::now() < deadline, "no primed tnt was tracked");
        };
        while !bot.removed.contains(&tnt) {
            assert!(Instant::now() < deadline, "the tnt never exploded");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert!(
            bot.blocks.values().filter(|&&s| s == 0).count() > 5,
            "the crater is missing"
        );
    });
    handle.shutdown();
}

#[test]
fn cows_breed_with_wheat() {
    let handle = server("mob-breed");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Farmer").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Farmer minecraft:wheat 4").await.unwrap();
        bot.command("summon cow ~2 ~ ~").await.unwrap();
        bot.command("summon cow ~2 ~ ~2").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let cows: Vec<i32> = {
            let k = kind_id("cow");
            bot.kinds
                .iter()
                .filter(|&(_, &kind)| kind == k)
                .map(|(&id, _)| id)
                .collect()
        };
        assert_eq!(cows.len(), 2, "two cows are tracked");
        let deadline = Instant::now() + Duration::from_secs(40);
        for &cow in &cows {
            for _ in 0..3 {
                if let Some(p) = bot.others.get(&cow).copied() {
                    bot.walk_near(p, 1.5, 0.8).await.unwrap();
                }
                bot.look_at(bot.others.get(&cow).copied().unwrap_or(bot.pos));
                bot.interact_entity(cow).await.unwrap();
                bot.poll_for(Duration::from_millis(150)).await.unwrap();
            }
        }
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let wheat = magnetite_data::registries::ITEM.id("wheat").unwrap() as i32;
        assert!(
            bot.events.iter().any(|(_, e)| *e == 18),
            "no love hearts, inventory {:?}, chat {:?}",
            bot.inventory
                .iter()
                .filter(|(_, s)| s.item == wheat)
                .collect::<Vec<_>>(),
            bot.chat
        );
        while count_of(&bot, "cow") < 3 {
            assert!(Instant::now() < deadline, "no calf was born");
            for &cow in &cows {
                if let Some(p) = bot.others.get(&cow).copied() {
                    bot.walk_near(p, 3.0, 0.8).await.unwrap();
                }
            }
            bot.poll_for(Duration::from_millis(500)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn slime_splits_when_killed() {
    let handle = server("mob-slime");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Splitter").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("summon slime ~6 ~ ~ {Size:3,NoAI:1b}")
            .await
            .unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        assert_eq!(count_of(&bot, "slime"), 1, "one slime is tracked");
        bot.command("kill @e[type=slime]").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while count_of(&bot, "slime") < 2 {
            assert!(Instant::now() < deadline, "the slime never split");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn ghast_shoots_a_fireball() {
    let handle = server("mob-ghast");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Target").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("summon ghast ~ ~8 ~12").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            if bot.entity_of_type("minecraft:fireball").is_some() {
                break;
            }
            assert!(Instant::now() < deadline, "the ghast never shot");
        }
    });
    handle.shutdown();
}

#[test]
fn wolf_is_tamed_with_bones() {
    let handle = server("mob-wolf");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Owner").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Owner minecraft:bone 64").await.unwrap();
        bot.command("summon wolf ~2 ~ ~ {NoAI:1b}").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let wolf = bot.entity_of_type("minecraft:wolf").expect("wolf tracked");
        for _ in 0..30 {
            if let Some(p) = bot.others.get(&wolf).copied() {
                bot.look_at(p);
            }
            bot.interact_entity(wolf).await.unwrap();
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
            if bot.events.iter().any(|(id, e)| *id == wolf && *e == 7) {
                return;
            }
        }
        panic!("the wolf was never tamed");
    });
    handle.shutdown();
}

#[test]
fn villager_trade_through_the_merchant_menu() {
    let handle = server("mob-trade");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Buyer").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("summon villager ~2 ~ ~ {NoAI:1b}")
            .await
            .unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let villager = bot
            .entity_of_type("minecraft:villager")
            .expect("villager tracked");
        bot.command("give Buyer minecraft:stick 1").await.unwrap();
        bot.look_at(bot.others.get(&villager).copied().unwrap_or(bot.pos));
        bot.interact_entity(villager).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let (window, _) = bot.containers.open.expect("the merchant screen opened");
        let (index, offer) = bot
            .containers
            .offers
            .iter()
            .cloned()
            .enumerate()
            .find(|(_, o)| o.cost_b.is_none())
            .expect("a single cost offer");
        let name = magnetite_data::registries::ITEM
            .name(offer.cost_a.item as u32)
            .unwrap()
            .to_owned();
        bot.command(&format!("give Buyer {name} {}", offer.cost_a.count))
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.send_packet(&magnetite_protocol::packets::play::SelectTrade { item: index as i32 })
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.click(window, 2, 0, 1).await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let want = offer.result.item;
        let got = bot.inventory.values().any(|s| s.item == want)
            || bot
                .containers
                .slots
                .get(&window)
                .is_some_and(|v| v.iter().any(|s| s.item == want));
        assert!(got, "the trade result {want} never arrived");
    });
    handle.shutdown();
}

#[test]
fn wither_charges_then_shoots_skulls() {
    let handle = server("mob-wither");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Victim").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("summon wither ~ ~10 ~14").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            if bot.entity_of_type("minecraft:wither_skull").is_some() {
                break;
            }
            assert!(Instant::now() < deadline, "the wither never shot");
        }
    });
    handle.shutdown();
}

#[test]
fn ender_dragon_flies_and_dies() {
    let handle = server("mob-dragon");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Slayer").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("summon ender_dragon ~ ~30 ~").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let dragon = loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            if let Some(id) = bot.entity_of_type("minecraft:ender_dragon") {
                break id;
            }
            assert!(Instant::now() < deadline, "no dragon was tracked");
        };
        let start = bot.others.get(&dragon).copied().unwrap_or(bot.pos);
        bot.poll_for(Duration::from_secs(3)).await.unwrap();
        let now = bot.others.get(&dragon).copied().unwrap_or(start);
        assert!(
            (now[0] - start[0]).abs() + (now[1] - start[1]).abs() + (now[2] - start[2]).abs() > 1.0,
            "the dragon did not move"
        );
        bot.command("kill @e[type=ender_dragon]").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !bot.removed.contains(&dragon) {
            assert!(Instant::now() < deadline, "the dragon never finished dying");
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn iron_golem_kills_a_zombie() {
    let handle = server("mob-iron");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Watcher").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode creative").await.unwrap();
        bot.command("summon zombie ~10 ~ ~ {NoAI:1b}")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let zombie = bot.entity_of_type("minecraft:zombie").expect("zombie");
        bot.command("summon iron_golem ~12 ~ ~3").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(40);
        while !bot.removed.contains(&zombie) {
            assert!(Instant::now() < deadline, "the zombie survived the golem");
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn snow_golem_throws_snowballs_at_monsters() {
    let handle = server("mob-snow");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Watcher").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode creative").await.unwrap();
        bot.command("summon zombie ~8 ~ ~ {NoAI:1b}").await.unwrap();
        bot.command("summon snow_golem ~4 ~ ~3").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while bot.entity_of_type("minecraft:snowball").is_none() {
            assert!(Instant::now() < deadline, "the snow golem threw nothing");
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn fishing_rod_casts_and_catches() {
    let handle = server("mob-fish");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Fisher").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("fill ~-3 ~-1 ~3 ~3 ~-1 ~12 water")
            .await
            .unwrap();
        bot.command("give Fisher minecraft:fishing_rod[enchantments={\"minecraft:lure\":3}]")
            .await
            .unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.yaw = 0.0;
        bot.pitch = 8.0;
        bot.use_in_air(0).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let bobber = loop {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
            if let Some(id) = bot.entity_of_type("minecraft:fishing_bobber") {
                break id;
            }
            assert!(Instant::now() < deadline, "no bobber was cast");
        };
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
            let biting = bot.meta.get(&bobber).is_some_and(|m| {
                m.iter().any(|d| {
                    d.index == 9
                        && matches!(d.value, magnetite_protocol::types::MetaValue::Boolean(true))
                })
            });
            if biting {
                break;
            }
            assert!(Instant::now() < deadline, "nothing ever bit");
        }
        bot.use_in_air(0).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !bot.removed.contains(&bobber) {
            assert!(Instant::now() < deadline, "the bobber was not reeled in");
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
        assert!(
            bot.entity_of_type("minecraft:item").is_some(),
            "no catch was spawned"
        );
    });
    handle.shutdown();
}

#[test]
fn piglin_barters_for_gold() {
    let handle = server("mob-piglin");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Trader").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Trader minecraft:gold_ingot 3")
            .await
            .unwrap();
        bot.command("summon piglin ~2 ~ ~ {NoAI:1b}").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let piglin = bot.entity_of_type("minecraft:piglin").expect("piglin");
        bot.look_at(bot.others.get(&piglin).copied().unwrap_or(bot.pos));
        bot.interact_entity(piglin).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while bot.entity_of_type("minecraft:item").is_none() {
            assert!(Instant::now() < deadline, "the piglin never traded");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn bee_pollinates_and_enters_its_hive() {
    let handle = server("mob-bee");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Keeper").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("setblock ~6 ~ ~ minecraft:bee_nest")
            .await
            .unwrap();
        bot.command("setblock ~ ~ ~4 minecraft:poppy")
            .await
            .unwrap();
        bot.command("summon bee ~1 ~1 ~3").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let bee = bot.entity_of_type("minecraft:bee").expect("bee");
        let deadline = Instant::now() + Duration::from_secs(60);
        while !bot.removed.contains(&bee) {
            assert!(Instant::now() < deadline, "the bee never entered the hive");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn piglin_attacks_a_player_without_gold() {
    let handle = server("mob-piglin-hostile");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Bare").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("summon piglin ~6 ~ ~").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            if bot.survival.health.unwrap_or(20.0) < 20.0 {
                break;
            }
            assert!(Instant::now() < deadline, "the piglin never attacked");
        }
    });
    handle.shutdown();
}

#[test]
fn frog_eats_a_magma_cube() {
    let handle = server("mob-frog");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Pond").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode creative").await.unwrap();
        bot.command("summon magma_cube ~5 ~ ~ {Size:0,NoAI:1b}")
            .await
            .unwrap();
        bot.command("summon frog ~3 ~ ~").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let cube = bot.entity_of_type("minecraft:magma_cube").expect("cube");
        let deadline = Instant::now() + Duration::from_secs(30);
        while !bot.removed.contains(&cube) {
            assert!(Instant::now() < deadline, "the frog never ate the cube");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn sniffer_digs_up_seeds() {
    let handle = server("mob-sniffer");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Digger").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode creative").await.unwrap();
        bot.command("summon sniffer ~4 ~ ~ {NoAI:1b}")
            .await
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while bot.entity_of_type("minecraft:item").is_none() {
            assert!(Instant::now() < deadline, "the sniffer dug nothing");
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn trial_spawner_spawns_a_wave() {
    let handle = server("mob-trial");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Raider").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        // Trial spawners ignore creative players, like vanilla.
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Raider minecraft:trial_spawner 1").await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        // Within the survival reach.
        let at = place_block(&mut bot, 3).await;
        bot.command(&format!(
            "data merge block {} {} {} {{normal_config:\"minecraft:trial_chamber/melee/zombie/normal\"}}",
            at[0], at[1], at[2]
        ))
        .await
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while bot.entity_of_type("minecraft:zombie").is_none() {
            assert!(Instant::now() < deadline, "the trial spawner spawned nothing {:?}", bot.chat);
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn vault_gives_loot_once_per_player() {
    let handle = server("mob-vault");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Keyholder").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("give Keyholder minecraft:vault 1")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let at = place_block(&mut bot, 3).await;
        bot.command("give Keyholder minecraft:trial_key 2")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.use_on(at, 1, 0).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while bot.entity_of_type("minecraft:item").is_none() {
            assert!(
                Instant::now() < deadline,
                "the vault gave nothing {:?}",
                bot.chat
            );
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn allay_fetches_the_item_it_holds() {
    let handle = server("mob-allay");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Friend").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Friend minecraft:diamond 1")
            .await
            .unwrap();
        bot.command("summon allay ~2 ~1 ~").await.unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let allay = bot.entity_of_type("minecraft:allay").expect("allay");
        bot.look_at(bot.others.get(&allay).copied().unwrap_or(bot.pos));
        bot.interact_entity(allay).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.command("summon item ~8 ~ ~ {Item:{id:\"minecraft:diamond\",count:1}}")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let first = bot
            .entity_of_type("minecraft:item")
            .expect("dropped diamond");
        let deadline = Instant::now() + Duration::from_secs(40);
        while !bot.removed.contains(&first) {
            assert!(Instant::now() < deadline, "the allay never took the item");
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            let again = bot
                .kinds
                .iter()
                .any(|(id, &k)| k == kind_id("item") && *id != first && !bot.removed.contains(id));
            if again {
                break;
            }
            assert!(Instant::now() < deadline, "the allay never brought it back");
        }
    });
    handle.shutdown();
}

#[test]
fn rain_drowns_an_enderman_that_then_teleports() {
    let handle = server("mob-beh-enderman");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Drizzle").await;
        run(&mut bot, "time set midnight").await;
        run(&mut bot, "weather clear").await;
        run(&mut bot, "summon enderman ~4 ~ ~").await;
        let ender = tracked(&mut bot, "enderman").await;
        bot.poll_for(Duration::from_secs(2)).await.unwrap();
        assert!(!bot.damaged.contains(&ender), "a dry enderman is fine");
        run(&mut bot, "weather rain").await;
        assert!(
            wait_until(&mut bot, 10, |b| b.damaged.contains(&ender)).await,
            "rain hurts the enderman"
        );
        assert!(
            wait_until(&mut bot, 10, |b| heard(
                b,
                "minecraft:entity.enderman.teleport"
            ))
            .await,
            "the hurt enderman teleports away"
        );
    });
    handle.shutdown();
}

#[test]
fn a_wolf_shakes_itself_dry_after_the_rain() {
    let handle = server("mob-beh-wolf");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Fetch").await;
        run(&mut bot, "weather rain").await;
        run(&mut bot, "summon wolf ~3 ~ ~ {NoAI:1b}").await;
        let wolf = tracked(&mut bot, "wolf").await;
        // A wet wolf on the ground starts a shake each tick that the rain cancels.
        assert!(
            wait_until(&mut bot, 5, |b| has_event(b, wolf, 8)
                && has_event(b, wolf, 56))
            .await,
            "the rain keeps the wolf from shaking"
        );
        assert!(!heard(&bot, "minecraft:entity.wolf.shake"));
        run(&mut bot, "weather clear").await;
        bot.events.clear();
        assert!(
            wait_until(&mut bot, 5, |b| heard(b, "minecraft:entity.wolf.shake")).await,
            "out of the rain the wolf shakes"
        );
        bot.poll_for(Duration::from_secs(3)).await.unwrap();
        assert!(
            !has_event(&bot, wolf, 56),
            "nothing cancels a shake in dry weather"
        );
    });
    handle.shutdown();
}

#[test]
fn a_shield_stuns_a_ravager_that_then_roars() {
    let handle = server("mob-beh-ravager");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Guard").await;
        run(&mut bot, "time set noon").await;
        run(&mut bot, "give Guard shield").await;
        run(&mut bot, "summon ravager ~6 ~ ~").await;
        let ravager = tracked(&mut bot, "ravager").await;
        let p = bot.others[&ravager];
        bot.look_at([p[0], p[1] + 1.0, p[2]]);
        bot.use_in_air(0).await.unwrap();
        // Half the blocked bites stun the ravager, so a few tries are enough.
        let end = Instant::now() + Duration::from_secs(40);
        while Instant::now() < end && !has_event(&bot, ravager, 39) {
            if let Some(p) = bot.others.get(&ravager).copied() {
                bot.look_at([p[0], p[1] + 1.0, p[2]]);
            }
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
        assert!(
            has_event(&bot, ravager, 39),
            "a blocked bite stuns the ravager"
        );
        assert!(heard(&bot, "minecraft:entity.ravager.stunned"));
        assert!(
            wait_until(&mut bot, 6, |b| has_event(b, ravager, 69)).await,
            "the ravager roars after the stun"
        );
        assert!(heard(&bot, "minecraft:entity.ravager.roar"));
    });
    handle.shutdown();
}

#[test]
fn an_armadillo_rolls_up_unrolls_and_sheds_scutes() {
    let handle = server("mob-beh-armadillo");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Shell").await;
        run(&mut bot, "time set midnight").await;
        run(&mut bot, "summon armadillo ~3 ~ ~ {scute_time:3}").await;
        let armadillo = tracked(&mut bot, "armadillo").await;
        assert!(
            wait_until(&mut bot, 5, |b| items_of(b, "armadillo_scute") == 1).await,
            "a scute falls off when its time comes"
        );
        assert!(heard(&bot, "minecraft:entity.armadillo.scute_drop"));

        let state = |b: &Bot| match meta(b, armadillo, 18) {
            Some(MetaValue::ArmadilloState(s)) => s,
            _ => 0,
        };
        run(&mut bot, "summon zombie ~5 ~ ~ {NoAI:1b}").await;
        assert!(
            wait_until(&mut bot, 5, |b| state(b) == 1).await,
            "a zombie nearby makes it roll up"
        );
        assert!(heard(&bot, "minecraft:entity.armadillo.roll"));
        assert!(
            wait_until(&mut bot, 5, |b| state(b) == 2).await,
            "rolled up it hides"
        );
        run(&mut bot, "kill @e[type=zombie]").await;
        assert!(
            wait_until(&mut bot, 10, |b| state(b) == 3).await,
            "with the zombie gone it starts to unroll"
        );
        assert!(
            wait_until(&mut bot, 5, |b| state(b) == 0).await,
            "and comes out of its shell"
        );
        assert!(heard(&bot, "minecraft:entity.armadillo.unroll_finish"));

        run(&mut bot, "give Shell brush").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(armadillo).await.unwrap();
        assert!(
            wait_until(&mut bot, 5, |b| items_of(b, "armadillo_scute") == 2).await,
            "a brush takes a scute off"
        );
        assert!(heard(&bot, "minecraft:entity.armadillo.brush"));
    });
    handle.shutdown();
}

#[test]
fn bred_turtles_carry_eggs_instead_of_a_baby() {
    let handle = server("mob-beh-turtle-breed");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Keeper").await;
        run(&mut bot, "summon turtle ~2 ~ ~").await;
        run(&mut bot, "summon turtle ~2 ~ ~1").await;
        run(&mut bot, "give Keeper seagrass 2").await;
        let kind = ENTITY_TYPE.id("minecraft:turtle").unwrap() as i32;
        assert!(
            wait_until(&mut bot, 10, |b| b
                .kinds
                .values()
                .filter(|&&k| k == kind)
                .count()
                == 2)
            .await
        );
        let turtles: Vec<i32> = bot
            .kinds
            .iter()
            .filter(|&(_, &k)| k == kind)
            .map(|(&id, _)| id)
            .collect();
        for &t in &turtles {
            bot.interact_entity(t).await.unwrap();
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
        let egg = |b: &Bot| {
            turtles
                .iter()
                .any(|&t| meta(b, t, 18) == Some(MetaValue::Boolean(true)))
        };
        assert!(
            wait_until(&mut bot, 20, egg).await,
            "one turtle carries eggs"
        );
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let count = bot.kinds.values().filter(|&&k| k == kind).count();
        assert_eq!(count, 2, "no baby turtle hatches from breeding");
    });
    handle.shutdown();
}

#[test]
fn llamas_spit_and_shulkers_fire_levitating_bullets() {
    let handle = server("mob-ef-spit");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Target").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("summon minecraft:llama ~3 ~ ~").await.unwrap();
        let llama = wait_seen(&mut bot, &["llama"], 4).await.expect("a llama");
        settle(&mut bot, 300).await;
        bot.attack(llama, 1.8).await.unwrap();
        assert!(
            wait_seen(&mut bot, &["llama_spit"], 8).await.is_some(),
            "the hurt llama spits"
        );
        bot.command("summon minecraft:shulker ~-4 ~ ~")
            .await
            .unwrap();
        assert!(
            wait_seen(&mut bot, &["shulker_bullet"], 8).await.is_some(),
            "the shulker fires"
        );
        let lev = MOB_EFFECT.id("levitation").unwrap() as i32;
        let deadline = Instant::now() + Duration::from_secs(10);
        while !bot.survival.effects.contains_key(&lev) {
            assert!(
                Instant::now() < deadline,
                "no bullet ever levitated the player"
            );
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn evokers_cast_witches_throw_and_breezes_shoot() {
    let handle = server("mob-ef-casters");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Mark").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("summon minecraft:witch ~4 ~ ~").await.unwrap();
        assert!(
            wait_seen(&mut bot, &["splash_potion"], 10).await.is_some(),
            "the witch throws a potion"
        );
        bot.command("summon minecraft:evoker ~-5 ~ ~")
            .await
            .unwrap();
        assert!(
            wait_seen(&mut bot, &["vex", "evoker_fangs"], 12)
                .await
                .is_some(),
            "the evoker casts a spell"
        );
        bot.command("summon minecraft:breeze ~ ~ ~8").await.unwrap();
        assert!(
            wait_seen(&mut bot, &["breeze_wind_charge"], 15)
                .await
                .is_some(),
            "the breeze shoots a wind charge"
        );
    });
    handle.shutdown();
}

#[test]
fn creaking_hearts_spawn_their_creaking_at_night() {
    let handle = server("mob-ef-creaking");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Pale").await;
        bot.command("time set 18000").await.unwrap();
        let p = bot.pos.map(|v| v.floor() as i32);
        let h = [p[0] + 6, p[1] + 1, p[2] + 6];
        for (dy, block) in [
            (-1, "minecraft:pale_oak_log[axis=y]"),
            (1, "minecraft:pale_oak_log[axis=y]"),
            (
                0,
                "minecraft:creaking_heart[axis=y,creaking_heart_state=dormant,natural=true]",
            ),
        ] {
            bot.command(&format!("setblock {} {} {} {block}", h[0], h[1] + dy, h[2]))
                .await
                .unwrap();
        }
        let creaking = wait_seen(&mut bot, &["creaking"], 8)
            .await
            .expect("the heart spawns a creaking");
        bot.command(&format!(
            "setblock {} {} {} minecraft:air",
            h[0], h[1], h[2]
        ))
        .await
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(6);
        while !bot.removed.contains(&creaking) {
            assert!(Instant::now() < deadline, "the creaking outlived its heart");
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
        }
    });
    handle.shutdown();
}

#[test]
fn golden_apple_cures_a_weak_zombie_villager_with_discounts() {
    let handle = server("mob-cure");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Healer").await;
        bot.command("gamemode creative").await.unwrap();
        bot.command("time set midnight").await.unwrap();
        bot.command("give Healer minecraft:golden_apple 1").await.unwrap();
        bot.command(
            "summon zombie_villager ~2 ~ ~ {NoAI:1b,PersistenceRequired:1b,VillagerData:{type:\"minecraft:plains\",profession:\"minecraft:farmer\",level:2}}",
        )
        .await
        .unwrap();
        wait_for(&mut bot, 10, "the zombie villager", |b| {
            !all_of(b, "minecraft:zombie_villager").is_empty()
        })
        .await;
        let zombie = all_of(&bot, "minecraft:zombie_villager")[0];
        bot.select_slot(0).await.unwrap();
        bot.interact_entity(zombie).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert!(
            !bot.events.contains(&(zombie, 16)),
            "a zombie without weakness started curing"
        );
        bot.command("effect give @e[type=zombie_villager] minecraft:weakness 60")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(zombie).await.unwrap();
        wait_for(&mut bot, 10, "the cure to start", |b| b.events.contains(&(zombie, 16))).await;
        let converting = magnetite_data::entity_data::zombie_villager::DATA_CONVERTING_ID.index;
        wait_for(&mut bot, 5, "the converting flag", |b| {
            matches!(meta_of(b, zombie, converting), Some(MetaValue::Boolean(true)))
        })
        .await;
        bot.command("data merge entity @e[type=zombie_villager,limit=1] {ConversionTime:20}")
            .await
            .unwrap();
        wait_for(&mut bot, 15, "the villager", |b| {
            b.removed.contains(&zombie) && !all_of(b, "minecraft:villager").is_empty()
        })
        .await;
        let villager = all_of(&bot, "minecraft:villager")[0];
        let data = magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index;
        let farmer = magnetite_data::registries::VILLAGER_PROFESSION
            .id("minecraft:farmer")
            .unwrap() as i32;
        wait_for(&mut bot, 5, "the farmer data", |b| {
            matches!(meta_of(b, villager, data), Some(MetaValue::VillagerData(d)) if d.profession == farmer && d.level == 2)
        })
        .await;
        assert!(bot.observed.level_events.iter().any(|e| e.0 == 1027));
        wait_for(&mut bot, 10, "cured_zombie_villager", |b| {
            b.advancements.completed("t:cured_zombie_villager")
        })
        .await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("clear Healer").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(villager).await.unwrap();
        wait_for(&mut bot, 10, "the trade screen", |b| !b.containers.offers.is_empty()).await;
        assert!(
            bot.containers.offers.iter().all(|o| o.special_price_diff < 0),
            "no cure discount {:?}",
            bot.containers.offers
        );
    });
    handle.shutdown();
}

#[test]
fn saddled_camel_dashes_and_stands_up_for_its_rider() {
    let handle = server("mob-camel");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Rider").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Rider minecraft:saddle 1").await.unwrap();
        bot.command("summon camel ~2 ~ ~ {NoAI:1b,LastPoseTick:-1L}")
            .await
            .unwrap();
        wait_for(&mut bot, 10, "the camel", |b| {
            !all_of(b, "minecraft:camel").is_empty()
        })
        .await;
        let camel = all_of(&bot, "minecraft:camel")[0];
        let pose = magnetite_data::entity_data::entity::DATA_POSE.index;
        wait_for(&mut bot, 5, "the sitting pose", |b| {
            matches!(meta_of(b, camel, pose), Some(MetaValue::Pose(10)))
        })
        .await;
        bot.select_slot(0).await.unwrap();
        bot.interact_entity(camel).await.unwrap();
        wait_for(&mut bot, 5, "the saddle", |b| {
            b.equipment
                .get(&camel)
                .is_some_and(|l| l.iter().any(|(s, i)| *s == 7 && !i.is_empty()))
        })
        .await;
        assert!(heard(&bot, "minecraft:entity.camel.saddle"));
        bot.interact_entity(camel).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        // Holding forward stands the sitting camel up once it finished sitting down.
        let input = [
            magnetite_data::packets::play::serverbound::PLAYER_INPUT as u8,
            1u8,
        ];
        let deadline = Instant::now() + Duration::from_secs(10);
        while !(heard(&bot, "minecraft:entity.camel.stand")
            && matches!(meta_of(&bot, camel, pose), Some(MetaValue::Pose(0))))
        {
            assert!(Instant::now() < deadline, "the camel never stood up");
            bot.send_raw(&input).await.unwrap();
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
        // The stand up animation must end before a dash.
        bot.ticks(60).await.unwrap();
        let mut jump = Vec::new();
        magnetite_protocol::write_varint(
            &mut jump,
            magnetite_data::packets::play::serverbound::PLAYER_COMMAND,
        );
        magnetite_protocol::write_varint(&mut jump, bot.entity_id);
        magnetite_protocol::write_varint(&mut jump, 3);
        magnetite_protocol::write_varint(&mut jump, 80);
        bot.send_raw(&jump).await.unwrap();
        wait_for(&mut bot, 5, "the dash sound", |b| {
            heard(b, "minecraft:entity.camel.dash")
        })
        .await;
    });
    handle.shutdown();
}

#[test]
fn dancing_allay_duplicates_with_an_amethyst_shard() {
    let handle = server("mob-allay-dance");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Dancer").await;
        bot.command("gamemode survival").await.unwrap();
        let p = bot.pos;
        let j = [
            p[0].floor() as i32 + 2,
            p[1].floor() as i32,
            p[2].floor() as i32,
        ];
        bot.command(&format!(
            "setblock {} {} {} minecraft:jukebox",
            j[0], j[1], j[2]
        ))
        .await
        .unwrap();
        bot.command("give Dancer minecraft:music_disc_cat 1")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        bot.select_slot(0).await.unwrap();
        bot.use_on(j, 1, 0).await.unwrap();
        wait_for(&mut bot, 5, "the song to start", |b| {
            b.observed.level_events.iter().any(|e| e.0 == 1010)
        })
        .await;
        bot.command(&format!(
            "summon allay {} {} {}",
            j[0] as f64 + 0.5,
            j[1] as f64 + 1.5,
            j[2] as f64 + 1.5
        ))
        .await
        .unwrap();
        wait_for(&mut bot, 10, "the allay", |b| {
            !all_of(b, "minecraft:allay").is_empty()
        })
        .await;
        let allay = all_of(&bot, "minecraft:allay")[0];
        let dancing = magnetite_data::entity_data::allay::DATA_DANCING.index;
        wait_for(&mut bot, 10, "the dance", |b| {
            matches!(meta_of(b, allay, dancing), Some(MetaValue::Boolean(true)))
        })
        .await;
        bot.command("give Dancer minecraft:amethyst_shard 1")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let mut tries = 0;
        while all_of(&bot, "minecraft:allay").len() < 2 {
            tries += 1;
            assert!(tries < 40, "the allay never duplicated");
            if let Some(at) = bot.others.get(&allay).copied() {
                bot.look_at([at[0], at[1] + 0.3, at[2]]);
                if ((at[0] - bot.pos[0]).powi(2) + (at[2] - bot.pos[2]).powi(2)).sqrt() > 2.5 {
                    bot.walk_near(at, 1.5, 0.5).await.unwrap();
                }
            }
            bot.interact_entity(allay).await.unwrap();
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
        }
        assert!(bot.events.contains(&(allay, 18)));
        assert!(heard(&bot, "minecraft:block.amethyst_block.chime"));
        let can = magnetite_data::entity_data::allay::DATA_CAN_DUPLICATE.index;
        assert!(matches!(
            meta_of(&bot, allay, can),
            Some(MetaValue::Boolean(false))
        ));
        // Taking the disc out stops the song and the dance.
        bot.use_on(j, 1, 0).await.unwrap();
        wait_for(&mut bot, 10, "the dance to end", |b| {
            b.observed.level_events.iter().any(|e| e.0 == 1011)
                && matches!(meta_of(b, allay, dancing), Some(MetaValue::Boolean(false)))
        })
        .await;
    });
    handle.shutdown();
}

#[test]
fn bad_omen_near_a_trial_spawner_becomes_trial_omen() {
    let handle = server("mob-omen");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Omened").await;
        bot.command("gamemode survival").await.unwrap();
        let p = bot.pos;
        let s = [p[0].floor() as i32 + 3, p[1].floor() as i32, p[2].floor() as i32];
        bot.command(&format!("setblock {} {} {} minecraft:trial_spawner", s[0], s[1], s[2]))
            .await
            .unwrap();
        bot.command(&format!(
            "data merge block {} {} {} {{normal_config:\"minecraft:trial_chamber/melee/zombie/normal\",ominous_config:\"minecraft:trial_chamber/melee/zombie/ominous\"}}",
            s[0], s[1], s[2]
        ))
        .await
        .unwrap();
        bot.command("effect give Omened minecraft:bad_omen 600 1").await.unwrap();
        let trial = effect_id("minecraft:trial_omen");
        let bad = effect_id("minecraft:bad_omen");
        wait_for(&mut bot, 15, "trial omen", |b| b.survival.effects.contains_key(&trial)).await;
        assert!(!bot.survival.effects.contains_key(&bad));
        assert_eq!(bot.survival.effects[&trial].duration, 18000 * 2);
        assert!(bot.observed.level_events.iter().any(|e| e.0 == 3020));
        wait_for(&mut bot, 5, "the ominous spawner", |b| {
            b.blocks
                .get(&s)
                .is_some_and(|&st| prop(st as u32, "ominous") == Some("true"))
        })
        .await;
    });
    handle.shutdown();
}

#[test]
fn zombie_villager_takes_the_type_of_its_biome() {
    let handle = server("mob-biome");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Nomad").await;
        bot.command("gamemode creative").await.unwrap();
        bot.command("fillbiome ~-4 ~-4 ~-4 ~8 ~8 ~8 minecraft:desert")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.command("summon zombie_villager ~2 ~ ~ {NoAI:1b}")
            .await
            .unwrap();
        wait_for(&mut bot, 10, "the zombie villager", |b| {
            !all_of(b, "minecraft:zombie_villager").is_empty()
        })
        .await;
        let z = all_of(&bot, "minecraft:zombie_villager")[0];
        let data = magnetite_data::entity_data::zombie_villager::DATA_VILLAGER_DATA.index;
        let desert = magnetite_data::registries::VILLAGER_TYPE
            .id("minecraft:desert")
            .unwrap() as i32;
        wait_for(
            &mut bot,
            5,
            "the desert type",
            |b| matches!(meta_of(b, z, data), Some(MetaValue::VillagerData(d)) if d.kind == desert),
        )
        .await;
    });
    handle.shutdown();
}

#[test]
fn ominous_spawner_clears_its_wave_and_drops_items() {
    let handle = server("mob-ominous");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Challenger").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("time set midnight").await.unwrap();
        bot.command("effect give Challenger minecraft:resistance 600 4")
            .await
            .unwrap();
        let p = bot.pos;
        let s = [p[0].floor() as i32 + 3, p[1].floor() as i32, p[2].floor() as i32];
        bot.command(&format!("setblock {} {} {} minecraft:trial_spawner", s[0], s[1], s[2]))
            .await
            .unwrap();
        bot.command(&format!(
            "data merge block {} {} {} {{normal_config:\"minecraft:trial_chamber/melee/zombie/normal\",ominous_config:\"minecraft:trial_chamber/melee/zombie/ominous\"}}",
            s[0], s[1], s[2]
        ))
        .await
        .unwrap();
        wait_for(&mut bot, 20, "the first wave", |b| {
            !all_of(b, "minecraft:zombie").is_empty()
        })
        .await;
        let first = all_of(&bot, "minecraft:zombie");
        bot.command("effect give Challenger minecraft:bad_omen 600 0")
            .await
            .unwrap();
        wait_for(&mut bot, 10, "the old wave to burn away", |b| {
            first.iter().all(|z| b.removed.contains(z))
                && b.observed.level_events.iter().any(|e| e.0 == 3012)
        })
        .await;
        wait_for(&mut bot, 30, "an ominous item spawner", |b| {
            b.kinds
                .values()
                .any(|&k| k == kind("minecraft:ominous_item_spawner"))
        })
        .await;
        wait_for(&mut bot, 15, "the dropped item", |b| {
            b.observed.level_events.iter().any(|e| e.0 == 3021)
        })
        .await;
    });
    handle.shutdown();
}
