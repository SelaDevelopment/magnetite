// Villager life tests against an in process server, workstations, beds and babies.

use magnetite::Config;
use magnetite_data::entity_data::{ageable_mob, entity, villager};
use magnetite_data::registries::{ENTITY_TYPE, VILLAGER_PROFESSION};
use magnetite_protocol::types::MetaValue;
use magnetite_testbot::Bot;
use std::time::{Duration, Instant};

fn server(name: &str) -> magnetite::Handle {
    let config = Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir(name),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    };
    magnetite::start(config).expect("server starts")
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

fn villagers(bot: &Bot) -> Vec<i32> {
    let k = ENTITY_TYPE.id("minecraft:villager").unwrap() as i32;
    let mut ids: Vec<i32> = bot
        .kinds
        .iter()
        .filter(|&(id, &kind)| kind == k && !bot.removed.contains(id))
        .map(|(&id, _)| id)
        .collect();
    ids.sort();
    ids
}

fn meta(bot: &Bot, id: i32, index: u8) -> Option<&MetaValue> {
    bot.meta
        .get(&id)?
        .iter()
        .find(|v| v.index == index)
        .map(|v| &v.value)
}

fn profession(bot: &Bot, id: i32) -> Option<i32> {
    match meta(bot, id, villager::DATA_VILLAGER_DATA.index)? {
        MetaValue::VillagerData(d) => Some(d.profession),
        _ => None,
    }
}

fn is_baby(bot: &Bot, id: i32) -> bool {
    matches!(
        meta(bot, id, ageable_mob::DATA_BABY_ID.index),
        Some(MetaValue::Boolean(true))
    )
}

// Commands that freeze the clock at a time and stop mobs spawning around the test.
async fn setup(bot: &mut Bot, time: i64) {
    for c in [
        "gamerule advance_time false".to_owned(),
        "gamerule spawn_mobs false".to_owned(),
        format!("time set {time}"),
    ] {
        bot.command(&c).await.unwrap();
    }
    bot.poll_for(Duration::from_millis(300)).await.unwrap();
}

#[test]
fn villager_claims_a_lectern_and_becomes_a_librarian() {
    let handle = server("villager-job");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Reader").await;
        setup(&mut bot, 1000).await;
        bot.command("setblock ~4 ~ ~ lectern").await.unwrap();
        bot.command("summon villager ~1 ~ ~").await.unwrap();
        let librarian = VILLAGER_PROFESSION.id("librarian").unwrap() as i32;
        let none = VILLAGER_PROFESSION.id("none").unwrap() as i32;
        let deadline = Instant::now() + Duration::from_secs(40);
        let mut seen_none = false;
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            if let Some(&id) = villagers(&bot).first() {
                let p = profession(&bot, id);
                seen_none |= p == Some(none);
                if p == Some(librarian) {
                    assert!(seen_none, "a new villager starts without a profession");
                    assert!(
                        bot.events.contains(&(id, 14)),
                        "claiming the workstation shows happy particles"
                    );
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "the villager never took the lectern"
            );
        }
    });
    handle.shutdown();
}

#[test]
fn villager_opens_a_door_to_reach_its_workstation() {
    let handle = server("villager-door");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Doorman").await;
        setup(&mut bot, 1000).await;
        // A closed stone room with one oak door and a lectern outside it.
        for c in [
            "fill ~2 ~-1 ~-2 ~6 ~3 ~2 stone hollow",
            "setblock ~6 ~ ~ oak_door[facing=east,half=lower]",
            "setblock ~6 ~1 ~ oak_door[facing=east,half=upper]",
            "setblock ~10 ~ ~ lectern",
            "summon villager ~4 ~ ~",
        ] {
            bot.command(c).await.unwrap();
        }
        let librarian = VILLAGER_PROFESSION.id("librarian").unwrap() as i32;
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            let hired = villagers(&bot)
                .first()
                .is_some_and(|&id| profession(&bot, id) == Some(librarian));
            if hired {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the villager never got out to the lectern"
            );
        }
        // The door closes again behind it, so the open sound is the trace it left.
        let opened = bot
            .observed
            .sounds
            .iter()
            .any(|n| n.contains("wooden_door.open"));
        assert!(opened, "the villager opened the door");
    });
    handle.shutdown();
}

#[test]
fn villager_sleeps_in_its_bed_at_night() {
    let handle = server("villager-bed");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Sleeper").await;
        setup(&mut bot, 13000).await;
        bot.command("setblock ~5 ~ ~ red_bed[facing=east,part=head]")
            .await
            .unwrap();
        bot.command("setblock ~4 ~ ~ red_bed[facing=east,part=foot]")
            .await
            .unwrap();
        bot.command("summon villager ~1 ~ ~2").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            bot.poll_for(Duration::from_millis(250)).await.unwrap();
            let asleep = villagers(&bot).into_iter().find(|&id| {
                matches!(
                    meta(&bot, id, entity::DATA_POSE.index),
                    Some(MetaValue::Pose(2))
                )
            });
            if let Some(id) = asleep {
                let pos = meta(
                    &bot,
                    id,
                    magnetite_data::entity_data::living_entity::SLEEPING_POS_ID.index,
                );
                assert!(
                    matches!(pos, Some(MetaValue::OptionalBlockPos(Some(_)))),
                    "a sleeping villager knows its bed"
                );
                break;
            }
            assert!(Instant::now() < deadline, "the villager never went to bed");
        }
        // The bed shows as taken while the villager sleeps in it.
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let occupied = bot.blocks.values().any(|&s| {
            magnetite_data::blocks::block_of_state(s as u32)
                .is_some_and(|b| b.name == "minecraft:red_bed")
                && bed_occupied(s as u32)
        });
        assert!(occupied, "the bed is marked occupied");
    });
    handle.shutdown();
}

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

fn bed_occupied(state: u32) -> bool {
    prop(state, "occupied") == Some("true")
}

#[test]
fn two_fed_villagers_with_a_free_bed_have_a_baby() {
    let handle = server("villager-breed");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Midwife").await;
        setup(&mut bot, 500).await;
        for z in [-3, 0, 3] {
            bot.command(&format!(
                "setblock ~7 ~ ~{z} red_bed[facing=east,part=head]"
            ))
            .await
            .unwrap();
            bot.command(&format!(
                "setblock ~6 ~ ~{z} red_bed[facing=east,part=foot]"
            ))
            .await
            .unwrap();
        }
        let food = r#"{Inventory:[{id:"minecraft:bread",count:6}]}"#;
        bot.command(&format!("summon villager ~2 ~ ~1 {food}"))
            .await
            .unwrap();
        bot.command(&format!("summon villager ~3 ~ ~-1 {food}"))
            .await
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(150);
        loop {
            bot.poll_for(Duration::from_millis(500)).await.unwrap();
            let list = villagers(&bot);
            if list.iter().any(|&id| is_baby(&bot, id)) {
                assert_eq!(list.len(), 3, "one baby is born");
                break;
            }
            assert!(Instant::now() < deadline, "the villagers never had a baby");
        }
    });
    handle.shutdown();
}
