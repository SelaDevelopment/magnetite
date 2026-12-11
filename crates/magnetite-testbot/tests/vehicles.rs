// Vehicles and fixtures, boats, minecarts, leads, item frames, armor stands, riptide and steered mounts.

use magnetite::Config;
use magnetite_data::registries::{DATA_COMPONENT_TYPE, ENTITY_TYPE, ITEM};
use magnetite_protocol::packets::play::{EntityPosRot, EntityVec3, MoveVehicleIn};
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue};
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

async fn summon_at_text(bot: &mut Bot, kind: &str, at: &str) -> i32 {
    let ty = ENTITY_TYPE.id(&format!("minecraft:{kind}")).unwrap() as i32;
    let before: Vec<i32> = bot.kinds.keys().copied().collect();
    bot.command(&format!("summon_at_text {kind} {at}"))
        .await
        .unwrap();
    for _ in 0..30 {
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
        if let Some((&id, _)) = bot
            .kinds
            .iter()
            .find(|&(id, &k)| k == ty && !before.contains(id))
        {
            return id;
        }
    }
    panic!("no {kind} appeared");
}

fn id(name: &str) -> i32 {
    ITEM.id(name).unwrap() as i32
}

fn kind(name: &str) -> i32 {
    ENTITY_TYPE.id(name).unwrap() as i32
}

fn damage(s: &ItemStack) -> i32 {
    let k = DATA_COMPONENT_TYPE.id("minecraft:damage").unwrap() as i32;
    s.components
        .added
        .iter()
        .find(|c| c.kind == k)
        .map_or(0, |c| match c.value {
            ComponentValue::VarInt(v) => v,
            _ => 0,
        })
}

// Block position of an offset from the bot feet.
fn near(bot: &Bot, dx: i32, dy: i32, dz: i32) -> [i32; 3] {
    [
        bot.pos[0].floor() as i32 + dx,
        bot.pos[1].floor() as i32 + dy,
        bot.pos[2].floor() as i32 + dz,
    ]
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

// Summons an entity and waits until it is tracked.
async fn summon(bot: &mut Bot, what: &str, at: [f64; 3], nbt: &str) -> i32 {
    let before = all_of(bot, &format!("minecraft:{what}"));
    bot.command(&format!(
        "summon {what} {} {} {} {nbt}",
        at[0], at[1], at[2]
    ))
    .await
    .unwrap();
    for _ in 0..40 {
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
        if let Some(&id) = all_of(bot, &format!("minecraft:{what}"))
            .iter()
            .find(|id| !before.contains(id))
        {
            return id;
        }
    }
    panic!("no {what} appeared");
}

fn living_flags(bot: &Bot, id: i32) -> i8 {
    bot.meta
        .get(&id)
        .and_then(|m| {
            m.iter().find_map(|v| match v.value {
                MetaValue::Byte(b) if v.index == 8 => Some(b),
                _ => None,
            })
        })
        .unwrap_or(0)
}

fn meta_of(bot: &Bot, id: i32, index: u8) -> Option<MetaValue> {
    bot.meta
        .get(&id)?
        .iter()
        .find(|v| v.index == index)
        .map(|v| v.value.clone())
}

// Lays a straight east west rail line and returns its first block.
async fn rail_line(bot: &mut Bot, len: i32) -> [i32; 3] {
    let start = near(bot, 2, 0, 3);
    bot.command(&format!(
        "fill {} {} {} {} {} {} rail[shape=east_west]",
        start[0],
        start[1],
        start[2],
        start[0] + len,
        start[1],
        start[2]
    ))
    .await
    .unwrap();
    bot.poll_for(Duration::from_millis(500)).await.unwrap();
    start
}

fn x_of(bot: &Bot, id: i32) -> f64 {
    bot.others.get(&id).map_or(f64::NAN, |p| p[0])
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

// Equips a mount, rides it holding an item and steers it with vehicle moves.
async fn steer(
    handle: &magnetite::Handle,
    who: &str,
    kind: &str,
    nbt: &str,
    gear: &str,
    hold: &str,
) -> (Bot, i32) {
    let mut bot = op_bot(handle, who).await;
    bot.command("gamemode creative").await.unwrap();
    bot.command(&format!("give {who} minecraft:{gear} 1"))
        .await
        .unwrap();
    if !hold.is_empty() {
        bot.command(&format!("give {who} minecraft:{hold} 1"))
            .await
            .unwrap();
    }
    bot.command(&format!("summon {kind} ~2 ~ ~ {nbt}"))
        .await
        .unwrap();
    let name = format!("minecraft:{kind}");
    wait_for(&mut bot, 10, "the mount", |b| !all_of(b, &name).is_empty()).await;
    let mount = all_of(&bot, &name)[0];
    bot.select_slot(0).await.unwrap();
    bot.interact_entity(mount).await.unwrap();
    let slot = if gear.ends_with("harness") { 6 } else { 7 };
    wait_for(&mut bot, 5, "the gear on the mount", |b| {
        b.equipment
            .get(&mount)
            .is_some_and(|l| l.iter().any(|(s, i)| *s == slot && !i.is_empty()))
    })
    .await;
    if !hold.is_empty() {
        bot.select_slot(1).await.unwrap();
    }
    bot.poll_for(Duration::from_millis(200)).await.unwrap();
    bot.interact_entity(mount).await.unwrap();
    bot.poll_for(Duration::from_millis(600)).await.unwrap();
    let start = bot.others[&mount];
    for step in 1..=8 {
        let p = magnetite_protocol::packets::play::MoveVehicleIn {
            to: magnetite_protocol::packets::play::EntityPosRot {
                pos: magnetite_protocol::packets::play::EntityVec3 {
                    x: start[0] + step as f64 * 0.3,
                    y: start[1],
                    z: start[2],
                },
                yaw: -90.0,
                pitch: 0.0,
            },
            on_ground: true,
        };
        bot.send_packet(&p).await.unwrap();
        bot.poll_for(Duration::from_millis(60)).await.unwrap();
    }
    wait_for(&mut bot, 5, "the mount to follow its rider", |b| {
        b.others.get(&mount).is_some_and(|p| p[0] > start[0] + 1.5)
    })
    .await;
    bot.command(&format!(
        "data get entity @e[type={kind},limit=1] equipment"
    ))
    .await
    .unwrap();
    wait_for(&mut bot, 5, "the saved gear", |b| {
        b.chat
            .iter()
            .any(|l| l.contains(&format!("minecraft:{gear}")))
    })
    .await;
    (bot, mount)
}

#[test]
fn bot_rides_a_boat_and_moves_it() {
    let handle = server("vehicles-boat");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Rider").await;
        let boat = summon_at_text(&mut bot, "oak_boat", "~1.5 ~ ~").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(boat).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let start = bot.others.get(&boat).copied().expect("boat tracked");
        for step in 1..=6 {
            let p = MoveVehicleIn {
                to: EntityPosRot {
                    pos: EntityVec3 {
                        x: start[0] + step as f64 * 0.5,
                        y: start[1],
                        z: start[2],
                    },
                    yaw: 0.0,
                    pitch: 0.0,
                },
                on_ground: true,
            };
            bot.send_packet(&p).await.unwrap();
            bot.poll_for(Duration::from_millis(60)).await.unwrap();
        }
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let end = bot.others.get(&boat).copied().expect("boat tracked");
        assert!(
            end[0] - start[0] > 2.0,
            "boat moved from {start:?} to {end:?}"
        );
    });
    handle.shutdown();
}

#[test]
fn minecart_runs_on_powered_rails() {
    let handle = server("vehicles-cart");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Rails").await;
        bot.command("setblock ~1 ~ ~ stone").await.unwrap();
        bot.command("setblock ~2 ~-1 ~ redstone_block")
            .await
            .unwrap();
        bot.command("fill ~2 ~ ~ ~9 ~ ~ powered_rail[powered=true,shape=east_west]")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let cart = summon_at_text(&mut bot, "minecart", "~1.5 ~ ~").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let start = bot.others.get(&cart).copied().expect("cart tracked");
        bot.poll_for(Duration::from_millis(2500)).await.unwrap();
        let end = bot.others.get(&cart).copied().expect("cart tracked");
        assert!(
            end[0] - start[0] > 3.0,
            "cart moved from {start:?} to {end:?}"
        );
    });
    handle.shutdown();
}

#[test]
fn item_frame_holds_an_item_and_rotates() {
    let handle = server("vehicles-frame");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Framer").await;
        bot.command("give Framer minecraft:stone 4").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        assert!(!bot.inventory.is_empty(), "bot got no item");
        let frame = summon_at_text(&mut bot, "item_frame", "~ ~1 ~1").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(frame).await.unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let item = |bot: &Bot| {
            bot.meta.get(&frame).and_then(|m| {
                m.iter().rev().find_map(|v| match &v.value {
                    MetaValue::ItemStack(s) if v.index == 9 => Some(s.clone()),
                    _ => None,
                })
            })
        };
        let held = item(&bot).expect("frame data");
        assert_eq!(held.item, ITEM.id("minecraft:stone").unwrap() as i32);
        bot.interact_entity(frame).await.unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let rot = bot.meta.get(&frame).and_then(|m| {
            m.iter().rev().find_map(|v| match v.value {
                MetaValue::Int(r) if v.index == 10 => Some(r),
                _ => None,
            })
        });
        assert_eq!(rot, Some(1));
    });
    handle.shutdown();
}

#[test]
fn splash_potion_of_healing_heals() {
    let handle = server("vehicles-splash");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Splasher").await;
        bot.command(
            "give Splasher minecraft:splash_potion[potion_contents={potion:\"minecraft:healing\"}]",
        )
        .await
        .unwrap();
        bot.command("effect give Splasher minecraft:instant_damage 1 0")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(600)).await.unwrap();
        let hurt = bot.survival.health.expect("health seen");
        assert!(hurt < 20.0, "bot was not hurt");
        bot.pitch = 90.0;
        bot.use_in_air(0).await.unwrap();
        bot.poll_for(Duration::from_millis(1500)).await.unwrap();
        let healed = bot.survival.health.expect("health seen");
        assert!(healed > hurt, "health {hurt} then {healed}");
    });
    handle.shutdown();
}

#[test]
fn firework_flies_and_explodes() {
    let handle = server("vehicles-firework");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Rocket").await;
        bot.command("give Rocket minecraft:firework_rocket 2")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let below = [
            bot.pos[0].floor() as i32,
            bot.pos[1].floor() as i32 - 1,
            bot.pos[2].floor() as i32,
        ];
        bot.use_on(below, 1, 0).await.unwrap();
        let mut rocket = None;
        for _ in 0..20 {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
            rocket = bot.entity_of_type("minecraft:firework_rocket");
            if rocket.is_some() {
                break;
            }
        }
        let rocket = rocket.expect("a rocket flew");
        bot.poll_for(Duration::from_millis(2500)).await.unwrap();
        assert!(bot.events.contains(&(rocket, 17)), "no explosion event");
        assert!(bot.removed.contains(&rocket), "rocket not removed");
    });
    handle.shutdown();
}

#[test]
fn snow_golem_is_built_from_snow_and_a_pumpkin() {
    let handle = server("vehicles-golem");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Builder").await;
        bot.command("setblock ~3 ~ ~ snow_block").await.unwrap();
        bot.command("setblock ~3 ~1 ~ snow_block").await.unwrap();
        bot.command("setblock ~3 ~2 ~ carved_pumpkin")
            .await
            .unwrap();
        let mut found = None;
        for _ in 0..30 {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
            found = bot.entity_of_type("minecraft:snow_golem");
            if found.is_some() {
                break;
            }
        }
        assert!(found.is_some(), "no snow golem appeared");
    });
    handle.shutdown();
}

#[test]
fn loyal_trident_returns_to_its_thrower() {
    let handle = server("vehicles-trident");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Thrower").await;
        bot.command("give Thrower minecraft:trident[enchantments={\"minecraft:loyalty\":3}]")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let enchanted = bot.inventory.values().any(|s| {
            s.item == ITEM.id("minecraft:trident").unwrap() as i32
                && format!("{:?}", s.components).contains("nchant")
        });
        assert!(enchanted, "trident has no enchantment: {:?}", bot.inventory);
        bot.pitch = 30.0;
        bot.use_in_air(0).await.unwrap();
        bot.poll_for(Duration::from_millis(900)).await.unwrap();
        bot.dig_action(6, [0, 0, 0], 0).await.unwrap();
        let mut trident = None;
        for _ in 0..20 {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
            trident = bot.entity_of_type("minecraft:trident");
            if trident.is_some() {
                break;
            }
        }
        let trident = trident.expect("a trident flew");
        for _ in 0..30 {
            bot.poll_for(Duration::from_millis(500)).await.unwrap();
            if bot.taken.iter().any(|t| t.item_id == trident) {
                break;
            }
        }
        assert!(
            bot.taken
                .iter()
                .any(|t| t.item_id == trident && t.collector_id == bot.entity_id),
            "the trident never came back"
        );
    });
    handle.shutdown();
}

#[test]
fn a_lead_drags_a_cow_behind_the_player() {
    let handle = server("vehicles-lead");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Leader").await;
        bot.command("give Leader minecraft:lead").await.unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let cow = summon_at_text(&mut bot, "cow", "~2 ~ ~").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(cow).await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let target = [bot.pos[0] + 12.0, bot.pos[1], bot.pos[2]];
        bot.walk_to(target, 0.4).await.unwrap();
        bot.poll_for(Duration::from_millis(2500)).await.unwrap();
        let at = bot.others.get(&cow).copied().expect("cow tracked");
        assert!(at[0] > 5.0, "cow stayed behind at {at:?}");
    });
    handle.shutdown();
}

#[test]
fn an_armor_stand_takes_and_gives_back_a_helmet() {
    let handle = server("vehicles-stand");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Dresser").await;
        bot.command("give Dresser minecraft:iron_helmet")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let stand = summon_at_text(&mut bot, "armor_stand", "~2 ~ ~").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.look_at([bot.pos[0] + 2.0, bot.pos[1] + 1.7, bot.pos[2]]);
        let helmet = ITEM.id("minecraft:iron_helmet").unwrap() as i32;
        let head = |bot: &Bot| {
            bot.equipment
                .get(&stand)
                .and_then(|l| l.iter().find(|(s, _)| *s == 5))
                .map(|(_, s)| s.item)
        };
        bot.interact_entity(stand).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert_eq!(head(&bot), Some(helmet), "helmet not on the stand");
        bot.interact_entity(stand).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert_eq!(head(&bot), Some(0), "helmet not taken back");
    });
    handle.shutdown();
}

#[test]
fn a_hopper_minecart_pulls_from_a_chest_above() {
    let handle = server("vehicles-hoppercart");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Hauler2").await;
        bot.command("give Hauler2 minecraft:stone 4").await.unwrap();
        bot.command("setblock ~3 ~1 ~ chest").await.unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let chest = [
            bot.pos[0].floor() as i32 + 3,
            bot.pos[1].floor() as i32 + 1,
            bot.pos[2].floor() as i32,
        ];
        bot.use_block(chest, 1).await.unwrap();
        let (window, _) = bot.containers.open.expect("chest opened");
        // Shift click the stack from the hotbar into the chest.
        bot.click(window, 27 + 27, 0, 1).await.unwrap();
        assert_eq!(
            bot.slot(window, 0).count,
            4,
            "stone did not reach the chest"
        );
        bot.close_window(window).await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let cart = summon_at_text(&mut bot, "hopper_minecart", "~3 ~ ~").await;
        bot.poll_for(Duration::from_millis(1500)).await.unwrap();
        bot.interact_entity(cart).await.unwrap();
        bot.poll_for(Duration::from_millis(600)).await.unwrap();
        let (window, _) = bot.containers.open.expect("cart menu opened");
        let stone = ITEM.id("minecraft:stone").unwrap() as i32;
        let held: i32 = (0..5)
            .map(|i| bot.slot(window, i))
            .filter(|s| s.item == stone)
            .map(|s| s.count)
            .sum();
        assert!(held > 0, "the cart pulled nothing");
    });
    handle.shutdown();
}

#[test]
fn riptide_spins_the_player_only_in_water() {
    let handle = server("vehicle-riptide");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Spinner").await;
        bot.command("give Spinner minecraft:trident[enchantments={\"minecraft:riptide\":3}]")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let trident = id("minecraft:trident");
        assert_eq!(bot.inventory.get(&0).map(|s| s.item), Some(trident));
        // On dry land the trident cannot be used at all.
        bot.pitch = -10.0;
        bot.use_in_air(0).await.unwrap();
        bot.poll_for(Duration::from_millis(700)).await.unwrap();
        bot.dig_action(6, [0, 0, 0], 0).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert_eq!(living_flags(&bot, bot.entity_id) & 4, 0, "spun on land");
        assert!(bot.entity_of_type("minecraft:trident").is_none(), "thrown");
        assert_eq!(bot.inventory.get(&0).map(damage), Some(0));
        // Standing in water the release launches a spin and wears the trident.
        let feet = near(&bot, 0, 0, 0);
        bot.command(&format!(
            "setblock {} {} {} water",
            feet[0], feet[1], feet[2]
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let pos = bot.pos;
        bot.move_to(pos, true).await.unwrap();
        let own = bot.entity_id;
        let motion_before = bot.moves.get(&own).copied().unwrap_or(0);
        bot.use_in_air(0).await.unwrap();
        bot.poll_for(Duration::from_millis(700)).await.unwrap();
        bot.dig_action(6, [0, 0, 0], 0).await.unwrap();
        let spun = bot
            .wait_until(Duration::from_millis(800), |b| {
                living_flags(b, own) & 4 != 0
            })
            .await
            .unwrap();
        assert!(spun, "no spin attack flag");
        assert!(
            bot.entity_of_type("minecraft:trident").is_none(),
            "riptide threw it"
        );
        assert_eq!(bot.inventory.get(&0).map(|s| s.item), Some(trident));
        assert_eq!(bot.inventory.get(&0).map(damage), Some(1), "durability");
        // The client moves itself, so the server sends no motion to the spinner.
        assert_eq!(
            bot.moves.get(&own).copied().unwrap_or(0),
            motion_before,
            "motion sent to the spinning player"
        );
        let mut seen = Vec::new();
        for _ in 0..40 {
            bot.poll_for(Duration::from_millis(50)).await.unwrap();
            seen.push(living_flags(&bot, own));
            if living_flags(&bot, own) & 4 == 0 {
                break;
            }
        }
        assert_eq!(
            living_flags(&bot, own) & 4,
            0,
            "the spin never ended, flags {seen:?}"
        );
    });
    handle.shutdown();
}

#[test]
fn a_rolling_minecart_pushes_a_resting_one_along_the_track() {
    let handle = server("vehicle-cart-push");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Pusher").await;
        let r = rail_line(&mut bot, 24).await;
        let (y, z) = (r[1] as f64, r[2] as f64 + 0.5);
        let resting = summon(&mut bot, "minecart", [r[0] as f64 + 8.5, y, z], "").await;
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let rest_x = x_of(&bot, resting);
        let moving = summon(
            &mut bot,
            "minecart",
            [r[0] as f64 + 1.5, y, z],
            "{Motion:[0.4d,0d,0d]}",
        )
        .await;
        let pushed = bot
            .wait_until(Duration::from_secs(5), |b| x_of(b, resting) > rest_x + 1.0)
            .await
            .unwrap();
        assert!(
            pushed,
            "the resting cart stayed at {} with the other at {}",
            x_of(&bot, resting),
            x_of(&bot, moving)
        );
        // The carts never pass through each other.
        assert!(x_of(&bot, moving) < x_of(&bot, resting));
    });
    handle.shutdown();
}

#[test]
fn a_minecart_train_passes_the_push_down_the_line() {
    let handle = server("vehicle-cart-train");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Trainer").await;
        let r = rail_line(&mut bot, 28).await;
        let (y, z) = (r[1] as f64, r[2] as f64 + 0.5);
        let second = summon(&mut bot, "minecart", [r[0] as f64 + 7.5, y, z], "").await;
        let third = summon(&mut bot, "minecart", [r[0] as f64 + 8.6, y, z], "").await;
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let start = x_of(&bot, third);
        let _first = summon(
            &mut bot,
            "minecart",
            [r[0] as f64 + 1.5, y, z],
            "{Motion:[0.4d,0d,0d]}",
        )
        .await;
        let moved = bot
            .wait_until(Duration::from_secs(6), |b| x_of(b, third) > start + 1.0)
            .await
            .unwrap();
        assert!(
            moved,
            "the last cart stayed at {}, the middle one is at {}",
            x_of(&bot, third),
            x_of(&bot, second)
        );
        assert!(x_of(&bot, second) < x_of(&bot, third), "carts overlap");
    });
    handle.shutdown();
}

#[test]
fn a_lead_ties_a_cow_to_a_fence_and_snaps_when_too_far() {
    let handle = server("vehicle-lead");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Herder").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Herder minecraft:lead 2").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let at = [bot.pos[0] + 2.0, bot.pos[1], bot.pos[2]];
        let cow = summon(&mut bot, "cow", at, "").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(cow).await.unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        assert_eq!(
            bot.inventory.get(&0).map(|s| s.count),
            Some(1),
            "a lead used"
        );
        // A right click on a fence moves the lead from the player to a knot.
        let fence = near(&bot, 0, 0, -2);
        bot.command(&format!(
            "setblock {} {} {} oak_fence",
            fence[0], fence[1], fence[2]
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        // A lead in hand on the fence ties the cow there and stays in hand.
        bot.use_block(fence, 1).await.unwrap();
        let knot = bot
            .wait_until(Duration::from_secs(2), |b| {
                b.entity_of_type("minecraft:leash_knot").is_some()
            })
            .await
            .unwrap();
        assert!(knot, "no leash knot on the fence");
        // Walking away leaves the cow at the fence and the lead in one piece.
        let away = [bot.pos[0] + 14.0, bot.pos[1], bot.pos[2]];
        bot.walk_to(away, 0.4).await.unwrap();
        bot.poll_for(Duration::from_secs(2)).await.unwrap();
        let lead = id("minecraft:lead");
        assert!(
            !bot.others
                .keys()
                .any(|e| bot.item_of(*e).is_some_and(|s| s.item == lead)),
            "the knot lead snapped"
        );
        let c = bot.others.get(&cow).copied().expect("cow tracked");
        let (fx, fz) = (fence[0] as f64 + 0.5, fence[2] as f64 + 0.5);
        let d = ((c[0] - fx).powi(2) + (c[2] - fz).powi(2)).sqrt();
        assert!(d < 7.5, "the cow left the fence, {d} away");
        assert_eq!(
            bot.inventory.get(&0).map(|s| s.count),
            Some(1),
            "the lead stayed"
        );
        // A second cow on the player snaps the lead past twelve blocks and drops it.
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
        let at = [bot.pos[0] + 2.0, bot.pos[1], bot.pos[2]];
        let cow2 = summon(&mut bot, "cow", at, "").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.interact_entity(cow2).await.unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        assert!(
            bot.inventory.get(&0).is_none_or(|s| s.is_empty()),
            "second lead not used"
        );
        bot.command("tp Herder ~16 ~ ~").await.unwrap();
        let dropped = bot
            .wait_until(Duration::from_secs(3), |b| {
                b.others.keys().any(|e| {
                    b.item_of(*e)
                        .is_some_and(|s| s.item == id("minecraft:lead"))
                })
            })
            .await
            .unwrap();
        assert!(dropped, "the lead did not snap and drop");
    });
    handle.shutdown();
}

#[test]
fn an_armor_stand_is_placed_facing_the_player_posed_and_broken() {
    let handle = server("vehicle-stand");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Poser").await;
        bot.command("gamemode survival").await.unwrap();
        bot.command("give Poser minecraft:armor_stand 2")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        bot.yaw = 0.0;
        bot.pitch = 40.0;
        let pos = bot.pos;
        bot.move_to(pos, true).await.unwrap();
        let ground = near(&bot, 0, -1, 2);
        bot.use_on(ground, 1, 0).await.unwrap();
        let mut stand = None;
        for _ in 0..20 {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
            stand = bot.entity_of_type("minecraft:armor_stand");
            if stand.is_some() {
                break;
            }
        }
        let stand = stand.expect("no armor stand placed");
        let at = bot.others[&stand];
        assert_eq!(
            [at[0], at[1], at[2]],
            [
                ground[0] as f64 + 0.5,
                ground[1] as f64 + 1.0,
                ground[2] as f64 + 0.5
            ]
        );
        assert_eq!(bot.inventory.get(&0).map(|s| s.count), Some(1), "item used");
        // The spot is taken, so a second stand does not fit.
        bot.use_on(ground, 1, 0).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert_eq!(all_of(&bot, "minecraft:armor_stand").len(), 1, "two stands");
        assert_eq!(bot.inventory.get(&0).map(|s| s.count), Some(1), "item used twice");
        // Data changes show the pose and the arms.
        bot.command("data merge entity @e[type=armor_stand,limit=1] {Pose:{Head:[45f,10f,0f]},ShowArms:1b,Small:1b}")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        assert_eq!(
            meta_of(&bot, stand, 16),
            Some(MetaValue::Rotations(45.0, 10.0, 0.0)),
            "head pose"
        );
        assert_eq!(meta_of(&bot, stand, 15), Some(MetaValue::Byte(1 | 4)), "flags");
        // Two quick hits break it and drop the stand item.
        let stand_item = id("minecraft:armor_stand");
        bot.attack(stand, 1.0).await.unwrap();
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
        assert!(bot.others.contains_key(&stand), "one hit broke it");
        bot.attack(stand, 1.0).await.unwrap();
        let broke = bot
            .wait_until(Duration::from_secs(2), |b| b.removed.contains(&stand))
            .await
            .unwrap();
        assert!(broke, "the stand survived two hits");
        let dropped = bot
            .wait_until(Duration::from_secs(2), |b| {
                b.others
                    .keys()
                    .any(|e| b.item_of(*e).is_some_and(|s| s.item == stand_item))
            })
            .await
            .unwrap();
        assert!(dropped, "no armor stand item dropped");
    });
    handle.shutdown();
}

#[test]
fn a_hopper_minecart_collects_items_stops_on_activator_rails_and_feeds_a_hopper() {
    let handle = server("vehicle-hopper-cart");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Collector").await;
        let a = near(&bot, 3, 0, 0);
        // A hopper under the rail pulls from the cart above it.
        bot.command(&format!("setblock {} {} {} hopper", a[0], a[1] - 1, a[2]))
            .await
            .unwrap();
        bot.command(&format!("setblock {} {} {} rail", a[0], a[1], a[2]))
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let at = [a[0] as f64 + 0.5, a[1] as f64, a[2] as f64 + 0.5];
        let cart = summon(&mut bot, "hopper_minecart", at, "").await;
        // The item falls into the cart, so the bot sees it before the pickup.
        let item = summon(
            &mut bot,
            "item",
            [at[0], at[1] + 3.0, at[2]],
            "{Item:{id:\"minecraft:emerald\",count:2}}",
        )
        .await;
        let gone = bot
            .wait_until(Duration::from_secs(3), |b| b.removed.contains(&item))
            .await
            .unwrap();
        assert!(gone, "the cart did not pick up the item");
        // The hopper below drains the cart one item at a time.
        let hopper = [a[0], a[1] - 1, a[2]];
        bot.poll_for(Duration::from_secs(2)).await.unwrap();
        bot.use_block(hopper, 1).await.unwrap();
        let (w, _) = bot.containers.open.expect("hopper opened");
        let in_hopper: i32 = (0..5)
            .map(|i| bot.slot(w, i))
            .filter(|s| s.item == id("minecraft:emerald"))
            .map(|s| s.count)
            .sum();
        assert!(in_hopper > 0, "the hopper took nothing from the cart");
        bot.close_window(w).await.unwrap();
        // A powered activator rail stops the cart from collecting.
        let b = near(&bot, -3, 0, 0);
        bot.command(&format!(
            "setblock {} {} {} redstone_block",
            b[0],
            b[1] - 1,
            b[2]
        ))
        .await
        .unwrap();
        bot.command(&format!(
            "setblock {} {} {} activator_rail",
            b[0], b[1], b[2]
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let bt = [b[0] as f64 + 0.5, b[1] as f64, b[2] as f64 + 0.5];
        let _off = summon(&mut bot, "hopper_minecart", bt, "").await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let stays = summon(
            &mut bot,
            "item",
            [bt[0], bt[1] + 3.0, bt[2]],
            "{Item:{id:\"minecraft:emerald\",count:1}}",
        )
        .await;
        bot.poll_for(Duration::from_secs(2)).await.unwrap();
        assert!(!bot.removed.contains(&stays), "a disabled cart collected");
        assert!(bot.others.contains_key(&cart), "the first cart is gone");
    });
    handle.shutdown();
}

#[test]
fn a_command_block_minecart_runs_at_the_cart_on_a_powered_activator_rail() {
    let handle = server("vehicle-command-cart");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Commander").await;
        let a = near(&bot, 4, 0, 2);
        bot.command(&format!(
            "setblock {} {} {} redstone_block",
            a[0],
            a[1] - 1,
            a[2]
        ))
        .await
        .unwrap();
        bot.command(&format!(
            "setblock {} {} {} activator_rail",
            a[0], a[1], a[2]
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let at = [a[0] as f64 + 0.5, a[1] as f64, a[2] as f64 + 0.5];
        summon(
            &mut bot,
            "command_block_minecart",
            at,
            "{Command:\"setblock ~ ~3 ~ gold_block\"}",
        )
        .await;
        let gold = magnetite_data::blocks::default_state("minecraft:gold_block").unwrap() as i32;
        let target = [a[0], a[1] + 3, a[2]];
        let placed = bot
            .wait_block(target, |s| s == gold, Duration::from_secs(3))
            .await
            .unwrap();
        assert!(
            placed,
            "no gold block above the cart, blocks {:?}",
            bot.blocks
        );
    });
    handle.shutdown();
}

#[test]
fn saddled_pig_steers_with_a_carrot_on_a_stick() {
    let handle = server("mount-pig");
    rt().block_on(steer(
        &handle,
        "Hog",
        "pig",
        "{NoAI:1b}",
        "saddle",
        "carrot_on_a_stick",
    ));
    handle.shutdown();
}

#[test]
fn saddled_strider_steers_with_a_warped_fungus_on_a_stick() {
    let handle = server("mount-strider");
    rt().block_on(steer(
        &handle,
        "Lava",
        "strider",
        "{NoAI:1b}",
        "saddle",
        "warped_fungus_on_a_stick",
    ));
    handle.shutdown();
}

#[test]
fn tamed_saddled_horse_steers() {
    let handle = server("mount-horse");
    rt().block_on(steer(
        &handle,
        "Jockey",
        "horse",
        "{NoAI:1b,Tame:1b}",
        "saddle",
        "",
    ));
    handle.shutdown();
}

#[test]
fn harnessed_happy_ghast_steers() {
    let handle = server("mount-ghast");
    rt().block_on(steer(
        &handle,
        "Pilot",
        "happy_ghast",
        "{NoAI:1b}",
        "white_harness",
        "",
    ));
    handle.shutdown();
}

#[test]
fn ridden_pig_boosts_with_a_carrot_on_a_stick() {
    let handle = server("mount-boost");
    rt().block_on(async {
        let (mut bot, pig) = steer(
            &handle,
            "Booster",
            "pig",
            "{NoAI:1b}",
            "saddle",
            "carrot_on_a_stick",
        )
        .await;
        // Keep steering so the server knows the rider holds the stick.
        let at = bot.others[&pig];
        let p = magnetite_protocol::packets::play::MoveVehicleIn {
            to: magnetite_protocol::packets::play::EntityPosRot {
                pos: magnetite_protocol::packets::play::EntityVec3 {
                    x: at[0],
                    y: at[1],
                    z: at[2],
                },
                yaw: -90.0,
                pitch: 0.0,
            },
            on_ground: true,
        };
        bot.send_packet(&p).await.unwrap();
        bot.use_in_air(0).await.unwrap();
        let boost = magnetite_data::entity_data::pig::DATA_BOOST_TIME.index;
        wait_for(&mut bot, 5, "the boost", |b| {
            matches!(meta_of(b, pig, boost), Some(MetaValue::Int(t)) if (140..=980).contains(&t))
        })
        .await;
    });
    handle.shutdown();
}
