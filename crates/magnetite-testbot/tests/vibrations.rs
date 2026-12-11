// Vibrations through a real client, steps power a sculk sensor, sneaking and wool keep it quiet.

use magnetite::Config;
use magnetite_data::blocks::by_name;
use magnetite_protocol::write_varint;
use magnetite_testbot::Bot;
use std::time::{Duration, Instant};

fn sensor_phase(bot: &Bot, pos: [i32; 3]) -> String {
    let Some(&s) = bot.blocks.get(&pos) else {
        return "unknown".into();
    };
    let info = by_name("sculk_sensor").unwrap();
    if (s as u32) < info.first_state || (s as u32) >= info.first_state + info.state_count {
        return format!("state {s}");
    }
    ["inactive", "active", "cooldown"]
        .into_iter()
        .find(|p| {
            (0..16).any(|power| {
                [false, true].into_iter().any(|w| {
                    info.state_with(&[
                        ("sculk_sensor_phase", p),
                        ("power", &power.to_string()),
                        ("waterlogged", if w { "true" } else { "false" }),
                    ]) == Some(s as u32)
                })
            })
        })
        .unwrap_or("other")
        .into()
}

async fn sneak(bot: &mut Bot, on: bool) {
    let mut v = Vec::new();
    write_varint(
        &mut v,
        magnetite_data::packets::play::serverbound::PLAYER_INPUT,
    );
    v.push(if on { 0x20 } else { 0 });
    bot.send_raw(&v).await.unwrap();
}

// Walks back and forth past the sensor, true when the sensor turned active on the way.
async fn pace(bot: &mut Bot, from: [f64; 3], to: [f64; 3], sensor: [i32; 3]) -> bool {
    let mut seen = false;
    for target in [from, to, from] {
        for _ in 0..200 {
            let d: f64 = (0..3).map(|i| (target[i] - bot.pos[i]).powi(2)).sum();
            if d < 1e-6 {
                break;
            }
            bot.walk_for(target, 0.25, 1).await.unwrap();
            seen |= sensor_phase(bot, sensor) == "active";
        }
    }
    seen
}

// Waits until the sensor shows a phase or the time runs out.
async fn wait_phase(bot: &mut Bot, pos: [i32; 3], phase: &str, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        bot.poll_for(Duration::from_millis(50)).await.unwrap();
        if sensor_phase(bot, pos) == phase {
            return true;
        }
    }
    false
}

#[test]
fn steps_power_a_sensor_sneaking_and_wool_do_not() {
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir("vibrations"),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut bot = Bot::connect(handle.addr, "Walker").await.unwrap();
            handle.command("op Walker");
            bot.poll_for(Duration::from_millis(600)).await.unwrap();
            let base = [
                bot.pos[0].floor() as i32,
                bot.pos[1].floor() as i32,
                bot.pos[2].floor() as i32,
            ];
            let sensor = [base[0] + 4, base[1], base[2]];
            bot.command(&format!(
                "setblock {} {} {} sculk_sensor",
                sensor[0], sensor[1], sensor[2]
            ))
            .await
            .unwrap();
            assert!(
                wait_phase(&mut bot, sensor, "inactive", 5).await,
                "sensor starts quiet, phase {}",
                sensor_phase(&bot, sensor)
            );
            let a = [base[0] as f64 + 0.5, bot.pos[1], base[2] as f64 - 2.5];
            let b = [base[0] as f64 + 0.5, bot.pos[1], base[2] as f64 + 2.5];

            // Walking near the sensor makes step vibrations it hears.
            let seen = pace(&mut bot, a, b, sensor).await;
            assert!(
                seen || wait_phase(&mut bot, sensor, "active", 4).await,
                "steps activate the sensor, phase {}",
                sensor_phase(&bot, sensor)
            );
            // Late steps may wake it once more, so wait until it stays inactive.
            bot.poll_for(Duration::from_millis(2500)).await.unwrap();
            assert!(
                wait_phase(&mut bot, sensor, "inactive", 6).await,
                "sensor cools down"
            );

            // Sneaking players make no step events.
            sneak(&mut bot, true).await;
            bot.poll_for(Duration::from_millis(200)).await.unwrap();
            let seen = pace(&mut bot, a, b, sensor).await;
            assert!(
                !seen && !wait_phase(&mut bot, sensor, "active", 3).await,
                "sneaking stays quiet"
            );
            sneak(&mut bot, false).await;

            // Wool around the sensor stops vibrations from reaching it.
            for d in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, 1, 0]] {
                bot.command(&format!(
                    "setblock {} {} {} white_wool",
                    sensor[0] + d[0],
                    sensor[1] + d[1],
                    sensor[2] + d[2]
                ))
                .await
                .unwrap();
            }
            bot.poll_for(Duration::from_millis(600)).await.unwrap();
            let seen = pace(&mut bot, a, b, sensor).await;
            assert!(
                !seen && !wait_phase(&mut bot, sensor, "active", 3).await,
                "wool blocks the vibration"
            );

            // Without the wool the same walk works again.
            bot.command(&format!(
                "setblock {} {} {} air",
                sensor[0] - 1,
                sensor[1],
                sensor[2]
            ))
            .await
            .unwrap();
            bot.poll_for(Duration::from_millis(300)).await.unwrap();
            let seen = pace(&mut bot, a, b, sensor).await;
            assert!(
                seen || wait_phase(&mut bot, sensor, "active", 4).await,
                "an open side lets it through"
            );
        });
    handle.shutdown();
}

#[test]
fn a_sensor_wakes_a_shrieker_that_warns_the_player() {
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: magnetite_testbot::temp_server_dir("vibrations-shriek"),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut bot = Bot::connect(handle.addr, "Shrieked").await.unwrap();
            handle.command("op Shrieked");
            bot.poll_for(Duration::from_millis(600)).await.unwrap();
            let base = [
                bot.pos[0].floor() as i32,
                bot.pos[1].floor() as i32,
                bot.pos[2].floor() as i32,
            ];
            let sensor = [base[0] + 4, base[1], base[2]];
            let shrieker = [base[0] + 4, base[1], base[2] + 3];
            bot.command(&format!(
                "setblock {} {} {} sculk_sensor",
                sensor[0], sensor[1], sensor[2]
            ))
            .await
            .unwrap();
            bot.command(&format!(
                "setblock {} {} {} sculk_shrieker[can_summon=true]",
                shrieker[0], shrieker[1], shrieker[2]
            ))
            .await
            .unwrap();
            bot.poll_for(Duration::from_millis(600)).await.unwrap();
            let shrieking = by_name("sculk_shrieker")
                .unwrap()
                .state_with(&[("can_summon", "true"), ("shrieking", "true")])
                .unwrap() as i32;
            let a = [base[0] as f64 + 0.5, bot.pos[1], base[2] as f64 - 2.5];
            let b = [base[0] as f64 + 0.5, bot.pos[1], base[2] as f64 + 2.5];
            let mut seen = false;
            for target in [a, b, a, b] {
                for _ in 0..40 {
                    bot.walk_for(target, 0.25, 1).await.unwrap();
                    seen |= bot.blocks.get(&shrieker) == Some(&shrieking);
                }
            }
            let end = Instant::now() + Duration::from_secs(4);
            while !seen && Instant::now() < end {
                bot.poll_for(Duration::from_millis(50)).await.unwrap();
                seen = bot.blocks.get(&shrieker) == Some(&shrieking);
            }
            assert!(
                seen,
                "the shrieker shrieks after the sensor heard the player"
            );
        });
    handle.shutdown();
}
