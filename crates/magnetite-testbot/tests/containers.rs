// Container and menu tests through real click packets, inventory grid, chests, furnaces and workstation screens.

use magnetite::Config;
use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM, MENU, MOB_EFFECT};
use magnetite_protocol::packets::play::{ContainerButtonClick, SelectTrade, SetBeacon};
use magnetite_protocol::types::recipe::{ItemHolderSet, SlotDisplay};
use magnetite_protocol::types::{ComponentValue, Holder, ItemStack, VarInt};
use magnetite_testbot::Bot;
use std::time::Duration;

async fn op_bot(handle: &magnetite::Handle, name: &str) -> Bot {
    let mut bot = Bot::connect(handle.addr, name).await.unwrap();
    handle.command(&format!("op {name}"));
    bot.poll_for(Duration::from_millis(400)).await.unwrap();
    bot
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn id(name: &str) -> i32 {
    ITEM.id(name).unwrap() as i32
}

// Every server gets the same pack since the advancement registry is shared by the process.
fn server(name: &str) -> magnetite::Handle {
    let dir = magnetite_testbot::temp_server_dir(name);
    let pack = dir.join("world/datapacks/t");
    std::fs::create_dir_all(pack.join("data/t/advancement")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        r#"{"pack":{"description":"t","pack_format":99}}"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("data/t/advancement/worn_sword.json"),
        r#"{"criteria":{"c":{"trigger":"minecraft:inventory_changed","conditions":{"items":[{"items":"minecraft:iron_sword","components":{"minecraft:damage":5}}]}}},"display":{"icon":{"id":"minecraft:stone"},"title":"w","description":"d","background":"minecraft:gui/advancements/backgrounds/stone"}}"#,
    )
    .unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: dir,
        level_type: "minecraft:flat".into(),
        ..Config::default()
    };
    magnetite::start(config).expect("server starts")
}

// A component of a stack patch by its registry name.
fn comp<'a>(s: &'a ItemStack, name: &str) -> Option<&'a ComponentValue> {
    let k = DATA_COMPONENT_TYPE.id(name)? as i32;
    s.components
        .added
        .iter()
        .find(|c| c.kind == k)
        .map(|c| &c.value)
}

fn enchant_names(s: &ItemStack, name: &str) -> Vec<String> {
    let reg = magnetite_data::network::registry("minecraft:enchantment").unwrap();
    match comp(s, name) {
        Some(ComponentValue::Enchantments(list)) => list
            .iter()
            .filter_map(|e| {
                reg.entries
                    .get(e.enchantment as usize)
                    .map(|x| x.id.clone())
            })
            .collect(),
        _ => Vec::new(),
    }
}

// A block state id with some property values set.
fn state(block: &str, props: &[(&str, &str)]) -> i32 {
    let info = magnetite_data::blocks::by_name(block).unwrap();
    info.state_with(props).unwrap() as i32
}

fn map_id(s: &ItemStack) -> Option<i32> {
    match comp(s, "minecraft:map_id") {
        Some(ComponentValue::VarInt(v)) => Some(*v),
        _ => None,
    }
}

// Block position of an offset from the bot feet.
fn near(bot: &Bot, dx: i32, dy: i32, dz: i32) -> [i32; 3] {
    [
        bot.pos[0].floor() as i32 + dx,
        bot.pos[1].floor() as i32 + dy,
        bot.pos[2].floor() as i32 + dz,
    ]
}

// Sets a block south of the bot, right clicks it and returns the window.
async fn open_at(bot: &mut Bot, block: &str, dz: i32) -> (i32, [i32; 3]) {
    let at = near(bot, 0, 0, dz);
    bot.command(&format!("setblock {} {} {} {block}", at[0], at[1], at[2]))
        .await
        .unwrap();
    bot.poll_for(Duration::from_millis(500)).await.unwrap();
    (open(bot, at).await, at)
}

async fn open(bot: &mut Bot, at: [i32; 3]) -> i32 {
    bot.use_block(at, 1).await.unwrap();
    match bot.containers.open {
        Some((window, _)) => window,
        None => panic!(
            "no screen opened at {at:?}, block {:?}, hand {:?}, chat {:?}",
            bot.blocks.get(&at),
            bot.inventory.get(&0),
            bot.chat
        ),
    }
}

fn menu_is(bot: &Bot, name: &str) {
    let want = MENU.id(name).unwrap() as i32;
    assert_eq!(bot.containers.open.map(|o| o.1), Some(want), "menu {name}");
}

// First slot at or after a start index holding an item.
fn find(bot: &Bot, window: i32, from: usize, item: &str) -> i16 {
    let want = id(item);
    let len = bot.containers.slots.get(&window).map_or(0, Vec::len);
    (from..len)
        .find(|&i| bot.slot(window, i).item == want)
        .unwrap_or_else(|| panic!("no {item} in window {window}")) as i16
}

fn total(bot: &Bot, window: i32, from: usize, item: &str) -> i32 {
    let want = id(item);
    let len = bot.containers.slots.get(&window).map_or(0, Vec::len);
    (from..len)
        .map(|i| bot.slot(window, i))
        .filter(|s| s.item == want)
        .map(|s| s.count)
        .sum()
}

async fn shift(bot: &mut Bot, window: i32, slot: i16) {
    bot.click(window, slot, 0, 1).await.unwrap();
}

// Moves a whole stack with two left clicks and puts back any rest.
async fn place(bot: &mut Bot, window: i32, from: i16, to: i16) {
    bot.click(window, from, 0, 0).await.unwrap();
    bot.click(window, to, 0, 0).await.unwrap();
    if !bot.containers.carried.is_empty() {
        bot.click(window, from, 0, 0).await.unwrap();
    }
}

async fn button(bot: &mut Bot, window: i32, button_id: i32) {
    bot.send_packet(&ContainerButtonClick {
        container_id: window,
        button_id,
    })
    .await
    .unwrap();
    bot.poll_for(Duration::from_millis(300)).await.unwrap();
}

fn data(bot: &Bot, window: i32, prop: i32) -> Option<i32> {
    bot.containers.data.get(&window)?.get(&prop).copied()
}

#[test]
fn give_and_craft_planks_in_the_inventory_grid() {
    let handle = server("containers-grid");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Crafter").await;
        bot.command("give Crafter minecraft:oak_log 4")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        // The log lands in the first hotbar slot, inventory index zero.
        assert_eq!(
            bot.inventory.get(&0).map(|s| s.item),
            Some(id("minecraft:oak_log"))
        );
        // Pick the stack up, drop one log into the 2x2 grid and put the rest back.
        bot.click(0, 36, 0, 0).await.unwrap();
        bot.click(0, 1, 1, 0).await.unwrap();
        bot.click(0, 36, 0, 0).await.unwrap();
        let result = bot.slot(0, 0);
        assert_eq!(
            result.item,
            id("minecraft:oak_planks"),
            "result slot {result:?}"
        );
        assert_eq!(result.count, 4);
        // Take the planks and place them in the hotbar.
        bot.click(0, 0, 0, 0).await.unwrap();
        assert_eq!(bot.containers.carried.item, id("minecraft:oak_planks"));
        bot.click(0, 37, 0, 0).await.unwrap();
        assert_eq!(bot.slot(0, 37).count, 4);
        assert!(bot.containers.carried.is_empty());
        // The grid was used up and the result cleared.
        assert!(bot.slot(0, 1).is_empty());
        assert!(bot.slot(0, 0).is_empty());
        assert_eq!(bot.slot(0, 36).count, 3);
    });
    handle.shutdown();
}

#[test]
fn shift_click_crafts_sticks() {
    let handle = server("containers-shift");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Shifter").await;
        bot.command("give Shifter minecraft:oak_planks 8")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        // Planks in the first grid column make sticks.
        bot.click(0, 36, 0, 0).await.unwrap();
        for _ in 0..2 {
            bot.click(0, 1, 1, 0).await.unwrap();
            bot.click(0, 3, 1, 0).await.unwrap();
        }
        bot.click(0, 36, 0, 0).await.unwrap();
        assert_eq!(bot.slot(0, 0).item, id("minecraft:stick"));
        bot.click(0, 0, 0, 1).await.unwrap();
        let sticks: i32 = (9..46)
            .map(|s| bot.slot(0, s))
            .filter(|s| s.item == id("minecraft:stick"))
            .map(|s| s.count)
            .sum();
        assert!(sticks == 8, "sticks {sticks}");
    });
    handle.shutdown();
}

#[test]
fn chest_opens_and_moves_items() {
    let handle = server("containers-chest");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Hauler").await;
        bot.command("give Hauler minecraft:cobblestone 32")
            .await
            .unwrap();
        bot.command("setblock ~ ~ ~3 minecraft:chest")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(600)).await.unwrap();
        let at = [
            bot.pos[0].floor() as i32,
            bot.pos[1].floor() as i32,
            bot.pos[2].floor() as i32 + 3,
        ];
        bot.use_block(at, 1).await.unwrap();
        let Some((window, _menu)) = bot.containers.open else {
            panic!("no screen opened for the chest");
        };
        assert_eq!(
            bot.containers.slots.get(&window).map(Vec::len),
            Some(27 + 36)
        );
        // Shift click the stack from the hotbar into the chest.
        bot.click(window, 27 + 27, 0, 1).await.unwrap();
        assert_eq!(bot.slot(window, 0).item, id("minecraft:cobblestone"));
        assert_eq!(bot.slot(window, 0).count, 32);
        bot.close_window(window).await.unwrap();
        // Open again and the item is still inside.
        bot.use_block(at, 1).await.unwrap();
        let (window, _) = bot.containers.open.expect("reopened");
        assert_eq!(bot.slot(window, 0).count, 32);
    });
    handle.shutdown();
}

#[test]
fn smoker_cooks_food_and_turns_ore_away() {
    let handle = server("menus-smoker");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Smoky").await;
        bot.command("give Smoky minecraft:beef 2").await.unwrap();
        bot.command("give Smoky minecraft:coal 1").await.unwrap();
        bot.command("give Smoky minecraft:raw_iron 1")
            .await
            .unwrap();
        let (w, at) = open_at(&mut bot, "smoker[facing=north]", 2).await;
        menu_is(&bot, "minecraft:smoker");
        // Ore has no smoking recipe, so a shift click keeps it in the player slots.
        let ore = find(&bot, w, 3, "minecraft:raw_iron");
        shift(&mut bot, w, ore).await;
        assert!(bot.slot(w, 0).is_empty(), "ore went into the smoker");
        let beef = find(&bot, w, 3, "minecraft:beef");
        shift(&mut bot, w, beef).await;
        assert_eq!(bot.slot(w, 0).count, 2, "beef did not reach the input");
        let coal = find(&bot, w, 3, "minecraft:coal");
        shift(&mut bot, w, coal).await;
        let cooked = id("minecraft:cooked_beef");
        let done = bot
            .wait_until(Duration::from_secs(9), |b| b.slot(w, 2).item == cooked)
            .await
            .unwrap();
        assert!(
            done,
            "no cooked beef, data {:?}",
            bot.containers.data.get(&w)
        );
        // Fast cooking blocks halve the 200 tick recipe and the coal burn time.
        assert_eq!(data(&bot, w, 3), Some(100), "cook total time");
        assert_eq!(data(&bot, w, 1), Some(800), "coal burn time");
        let lit = state("minecraft:smoker", &[("facing", "north"), ("lit", "true")]);
        assert_eq!(bot.blocks.get(&at).copied(), Some(lit), "smoker is lit");
        shift(&mut bot, w, 2).await;
        assert!(total(&bot, w, 3, "minecraft:cooked_beef") >= 1);
    });
    handle.shutdown();
}

#[test]
fn blast_furnace_smelts_ore_and_turns_food_away() {
    let handle = server("menus-blast");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Blaster").await;
        bot.command("give Blaster minecraft:raw_iron 1")
            .await
            .unwrap();
        bot.command("give Blaster minecraft:coal 2").await.unwrap();
        bot.command("give Blaster minecraft:beef 1").await.unwrap();
        let (w, _) = open_at(&mut bot, "blast_furnace", 2).await;
        menu_is(&bot, "minecraft:blast_furnace");
        let beef = find(&bot, w, 3, "minecraft:beef");
        shift(&mut bot, w, beef).await;
        assert!(
            bot.slot(w, 0).is_empty(),
            "food went into the blast furnace"
        );
        // A plain click still puts anything into the input slot, like vanilla.
        let ore = find(&bot, w, 3, "minecraft:raw_iron");
        place(&mut bot, w, ore, 0).await;
        assert_eq!(bot.slot(w, 0).item, id("minecraft:raw_iron"));
        let coal = find(&bot, w, 3, "minecraft:coal");
        place(&mut bot, w, coal, 1).await;
        // One coal lights the furnace at once, the other waits in the fuel slot.
        assert_eq!(bot.slot(w, 1).item, id("minecraft:coal"), "coal is fuel");
        assert_eq!(bot.slot(w, 1).count, 1, "one coal burned");
        let ingot = id("minecraft:iron_ingot");
        let done = bot
            .wait_until(Duration::from_secs(9), |b| b.slot(w, 2).item == ingot)
            .await
            .unwrap();
        assert!(
            done,
            "no iron ingot, data {:?}",
            bot.containers.data.get(&w)
        );
        assert_eq!(data(&bot, w, 3), Some(100));
        // Taking the result pays the smelting experience.
        bot.click(w, 2, 0, 0).await.unwrap();
        assert_eq!(bot.containers.carried.item, ingot);
        let hot = find(&bot, w, 3, "minecraft:beef");
        bot.click(w, hot + 1, 0, 0).await.unwrap();
        assert!(bot.containers.carried.is_empty());
    });
    handle.shutdown();
}

#[test]
fn brewing_stand_brews_awkward_potions() {
    let handle = server("menus-brewing");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Brewer").await;
        bot.command("give Brewer minecraft:blaze_powder 2")
            .await
            .unwrap();
        bot.command("give Brewer minecraft:nether_wart 2")
            .await
            .unwrap();
        for _ in 0..3 {
            bot.command(
                "give Brewer minecraft:potion[potion_contents={potion:\"minecraft:water\"}]",
            )
            .await
            .unwrap();
        }
        let (w, _) = open_at(&mut bot, "brewing_stand", 2).await;
        menu_is(&bot, "minecraft:brewing_stand");
        // Blaze powder goes to the fuel slot and lights twenty brews at once.
        let powder = find(&bot, w, 5, "minecraft:blaze_powder");
        shift(&mut bot, w, powder).await;
        let fueled = bot
            .wait_until(Duration::from_secs(2), |b| data(b, w, 1) == Some(20))
            .await
            .unwrap();
        assert!(fueled, "fuel {:?}", bot.containers.data.get(&w));
        assert_eq!(bot.slot(w, 4).count, 1, "one powder was burned");
        let potion = id("minecraft:potion");
        for _ in 0..3 {
            let p = find(&bot, w, 5, "minecraft:potion");
            shift(&mut bot, w, p).await;
        }
        assert!((0..3).all(|i| bot.slot(w, i).item == potion), "bottles");
        let wart = find(&bot, w, 5, "minecraft:nether_wart");
        shift(&mut bot, w, wart).await;
        assert_eq!(bot.slot(w, 3).count, 2, "nether wart is the ingredient");
        let started = bot
            .wait_until(Duration::from_secs(2), |b| {
                data(b, w, 0).is_some_and(|t| t > 0 && t < 400)
            })
            .await
            .unwrap();
        assert!(started, "brewing never started");
        bot.command("tick sprint 420").await.unwrap();
        let awkward = magnetite_data::registries::POTION
            .id("minecraft:awkward")
            .unwrap() as i32;
        let brewed = |b: &Bot| {
            (0..3).all(|i| match comp(&b.slot(w, i), "minecraft:potion_contents") {
                Some(ComponentValue::PotionContents(p)) => p.potion == Some(VarInt(awkward)),
                _ => false,
            })
        };
        let done = bot
            .wait_until(Duration::from_secs(30), brewed)
            .await
            .unwrap();
        assert!(
            done,
            "potions {:?}",
            (0..3).map(|i| bot.slot(w, i)).collect::<Vec<_>>()
        );
        assert_eq!(bot.slot(w, 3).count, 1, "one wart used");
        assert_eq!(data(&bot, w, 1), Some(19), "one fuel use spent");
    });
    handle.shutdown();
}

#[test]
fn beacon_takes_payment_and_gives_the_chosen_effect() {
    let handle = server("menus-beacon");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Beaconer").await;
        bot.command("give Beaconer minecraft:iron_ingot 2")
            .await
            .unwrap();
        let at = near(&bot, 0, 0, 3);
        bot.command(&format!(
            "fill {} {} {} {} {} {} iron_block",
            at[0] - 1,
            at[1] - 1,
            at[2] - 1,
            at[0] + 1,
            at[1] - 1,
            at[2] + 1
        ))
        .await
        .unwrap();
        bot.command(&format!("setblock {} {} {} beacon", at[0], at[1], at[2]))
            .await
            .unwrap();
        // The pyramid is counted every eighty ticks.
        bot.poll_for(Duration::from_millis(4500)).await.unwrap();
        let w = open(&mut bot, at).await;
        menu_is(&bot, "minecraft:beacon");
        assert_eq!(data(&bot, w, 0), Some(1), "pyramid levels");
        // A shift click only moves a single item into the payment slot.
        let ingot = find(&bot, w, 1, "minecraft:iron_ingot");
        shift(&mut bot, w, ingot).await;
        assert!(
            bot.slot(w, 0).is_empty(),
            "a stack of two became the payment"
        );
        let ingot = find(&bot, w, 1, "minecraft:iron_ingot");
        bot.click(w, ingot, 0, 0).await.unwrap();
        bot.click(w, 0, 1, 0).await.unwrap();
        bot.click(w, ingot, 0, 0).await.unwrap();
        assert_eq!(bot.slot(w, 0).count, 1, "one ingot is the payment");
        let speed = MOB_EFFECT.id("minecraft:speed").unwrap() as i32;
        bot.send_packet(&SetBeacon {
            primary: Some(VarInt(speed)),
            secondary: None,
        })
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.close_window(w).await.unwrap();
        let got = bot
            .wait_until(Duration::from_secs(6), |b| {
                b.survival.effects.contains_key(&speed)
            })
            .await
            .unwrap();
        assert!(got, "no speed from the beacon");
        let e = &bot.survival.effects[&speed];
        assert_eq!(e.amplifier, 0);
        assert_eq!(e.flags & 1, 1, "beacon effects are ambient");
        assert!(
            e.duration > 200 && e.duration <= 220,
            "duration {}",
            e.duration
        );
        // The ingot was spent and the menu shows the chosen effect when reopened.
        let w = open(&mut bot, at).await;
        assert_eq!(total(&bot, w, 1, "minecraft:iron_ingot"), 1);
        assert_eq!(data(&bot, w, 1), Some(speed + 1), "primary shown again");
        assert_eq!(data(&bot, w, 2), Some(0), "no secondary");
    });
    handle.shutdown();
}

#[test]
fn lectern_turns_pages_and_hands_the_book_back() {
    let handle = server("menus-lectern");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Reader").await;
        bot.command(
            "give Reader minecraft:written_book[written_book_content={title:\"Tale\",author:\"Bot\",pages:[\"one\",\"two\"]}]",
        )
        .await
        .unwrap();
        let at = near(&bot, 0, 0, 2);
        bot.command(&format!("setblock {} {} {} lectern", at[0], at[1], at[2]))
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let book = id("minecraft:written_book");
        assert_eq!(bot.inventory.get(&0).map(|s| s.item), Some(book));
        // Using the book on the empty lectern puts it there.
        bot.use_block(at, 1).await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        assert!(
            bot.inventory.get(&0).is_none_or(|s| s.is_empty()),
            "the book stayed in hand"
        );
        let w = open(&mut bot, at).await;
        menu_is(&bot, "minecraft:lectern");
        assert_eq!(bot.slot(w, 0).item, book);
        button(&mut bot, w, 2).await;
        assert_eq!(data(&bot, w, 0), Some(1), "next page");
        // The page stops at the last one of two.
        button(&mut bot, w, 2).await;
        assert_eq!(data(&bot, w, 0), Some(1), "page past the end");
        button(&mut bot, w, 1).await;
        assert_eq!(data(&bot, w, 0), Some(0), "previous page");
        button(&mut bot, w, 101).await;
        assert_eq!(data(&bot, w, 0), Some(1), "jump to a page");
        // Taking the book empties the lectern and closes the screen.
        button(&mut bot, w, 3).await;
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        assert!(
            bot.inventory.values().any(|s| s.item == book),
            "book not given back"
        );
        assert!(bot.containers.closed.contains(&w), "the screen stayed open");
        let empty = state("minecraft:lectern", &[("has_book", "false")]);
        assert_eq!(bot.blocks.get(&at).copied(), Some(empty), "lectern state");
    });
    handle.shutdown();
}

#[test]
fn ender_chest_keeps_items_per_player_across_chests() {
    let handle = server("menus-ender");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Ender").await;
        bot.command("give Ender minecraft:cobblestone 16")
            .await
            .unwrap();
        let (w, _) = open_at(&mut bot, "ender_chest", 2).await;
        menu_is(&bot, "minecraft:generic_9x3");
        let stone = find(&bot, w, 27, "minecraft:cobblestone");
        shift(&mut bot, w, stone).await;
        assert_eq!(bot.slot(w, 0).count, 16);
        bot.close_window(w).await.unwrap();
        // Another ender chest shows the same items.
        let at2 = near(&bot, 2, 0, 0);
        bot.command(&format!(
            "setblock {} {} {} ender_chest",
            at2[0], at2[1], at2[2]
        ))
        .await
        .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        let w = open(&mut bot, at2).await;
        assert_eq!(bot.slot(w, 0).item, id("minecraft:cobblestone"));
        assert_eq!(bot.slot(w, 0).count, 16);
        // Take half back with a right click.
        bot.click(w, 0, 1, 0).await.unwrap();
        assert_eq!(bot.containers.carried.count, 8);
        bot.click(w, 27, 0, 0).await.unwrap();
        bot.close_window(w).await.unwrap();
        // A second player has an empty ender chest of their own.
        let mut other = op_bot(&handle, "Other").await;
        let w2 = open(&mut other, at2).await;
        assert!(
            (0..27).all(|i| other.slot(w2, i).is_empty()),
            "ender chests are shared"
        );
        other.close_window(w2).await.unwrap();
        bot.poll_for(Duration::from_millis(200)).await.unwrap();
        let w = open(&mut bot, at2).await;
        assert_eq!(bot.slot(w, 0).count, 8, "the half left behind");
    });
    handle.shutdown();
}

#[test]
fn villager_trade_with_the_payment_placed_by_hand() {
    let handle = server("menus-merchant");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Trader").await;
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        bot.command("gamemode survival").await.unwrap();
        // A summoned villager has no profession, like vanilla, so this one is a farmer already.
        bot.command(r#"summon villager ~2 ~ ~ {NoAI:1b,VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"}}"#)
            .await
            .unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        let villager = bot
            .entity_of_type("minecraft:villager")
            .expect("villager tracked");
        bot.command("give Trader minecraft:stick 1").await.unwrap();
        bot.look_at(bot.others.get(&villager).copied().unwrap_or(bot.pos));
        bot.interact_entity(villager).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let (w, _) = bot.containers.open.expect("the merchant screen opened");
        menu_is(&bot, "minecraft:merchant");
        let (index, offer) = bot
            .containers
            .offers
            .iter()
            .cloned()
            .enumerate()
            .find(|(_, o)| o.cost_b.is_none())
            .expect("a single cost offer");
        let cost = ITEM.name(offer.cost_a.item as u32).unwrap().to_owned();
        let need = offer.cost_a.count;
        bot.close_window(w).await.unwrap();
        bot.command(&format!("give Trader {cost} {}", need * 3))
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        bot.interact_entity(villager).await.unwrap();
        bot.poll_for(Duration::from_millis(500)).await.unwrap();
        let (w, _) = bot
            .containers
            .open
            .expect("the merchant screen opened again");
        let pay = find(&bot, w, 3, &cost);
        let have = bot.slot(w, pay as usize).count;
        // Too little payment shows nothing.
        bot.click(w, pay, 0, 0).await.unwrap();
        bot.click(w, 0, 1, 0).await.unwrap();
        if need > 1 {
            assert!(bot.slot(w, 2).is_empty(), "result for a short payment");
        }
        // The full payment shows the result.
        bot.click(w, 0, 0, 0).await.unwrap();
        assert!(bot.containers.carried.is_empty());
        assert_eq!(bot.slot(w, 0).count, have);
        assert_eq!(bot.slot(w, 2).item, offer.result.item, "result slot");
        assert_eq!(bot.slot(w, 2).count, offer.result.count);
        // Taking the result pays once and shows the next trade.
        bot.click(w, 2, 0, 0).await.unwrap();
        assert_eq!(bot.containers.carried.item, offer.result.item);
        assert_eq!(bot.slot(w, 0).count, have - need, "payment taken once");
        assert_eq!(bot.slot(w, 2).item, offer.result.item, "second trade ready");
        let free = (3..39)
            .find(|&i| bot.slot(w, i).is_empty())
            .expect("free slot") as i16;
        bot.click(w, free, 0, 0).await.unwrap();
        assert!(bot.containers.carried.is_empty());
        // Selecting the trade gathers every matching item up to a stack, like vanilla.
        bot.send_packet(&SelectTrade { item: index as i32 })
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        let max = magnetite_data::items::max_stack_size(offer.cost_a.item);
        assert_eq!(
            bot.slot(w, 0).count,
            (need * 2).min(max),
            "payment gathered"
        );
        assert_eq!(bot.slot(w, 2).item, offer.result.item);
    });
    handle.shutdown();
}

#[test]
fn grindstone_strips_enchantments_keeps_curses_and_pays_xp() {
    let handle = server("menus-grind");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Grinder").await;
        bot.command(
            "give Grinder minecraft:iron_sword[enchantments={\"minecraft:sharpness\":3,\"minecraft:vanishing_curse\":1}]",
        )
        .await
        .unwrap();
        bot.command("give Grinder minecraft:cobblestone 1")
            .await
            .unwrap();
        bot.command("give Grinder minecraft:enchanted_book[stored_enchantments={\"minecraft:mending\":1}] 1")
            .await
            .unwrap();
        bot.command("give Grinder minecraft:enchanted_book[stored_enchantments={\"minecraft:unbreaking\":1}] 1")
            .await
            .unwrap();
        let (w, _) = open_at(&mut bot, "grindstone", 2).await;
        menu_is(&bot, "minecraft:grindstone");
        // Blocks are neither damageable nor enchanted, so the grindstone refuses them.
        let cobble = find(&bot, w, 3, "minecraft:cobblestone");
        place(&mut bot, w, cobble, 0).await;
        assert!(bot.slot(w, 0).is_empty(), "cobblestone accepted");
        // Two enchanted books do not stack, so they make nothing.
        let b1 = find(&bot, w, 3, "minecraft:enchanted_book");
        place(&mut bot, w, b1, 0).await;
        let b2 = find(&bot, w, 3, "minecraft:enchanted_book");
        place(&mut bot, w, b2, 1).await;
        assert!(bot.slot(w, 2).is_empty(), "two books merged {:?}", bot.slot(w, 2));
        shift(&mut bot, w, 0).await;
        shift(&mut bot, w, 1).await;
        let sword = find(&bot, w, 3, "minecraft:iron_sword");
        place(&mut bot, w, sword, 0).await;
        let result = bot.slot(w, 2);
        assert_eq!(result.item, id("minecraft:iron_sword"));
        assert_eq!(
            enchant_names(&result, "minecraft:enchantments"),
            vec!["minecraft:vanishing_curse".to_owned()],
            "only the curse stays"
        );
        // One curse left means a repair cost of one.
        assert_eq!(
            comp(&result, "minecraft:repair_cost"),
            Some(&ComponentValue::VarInt(1))
        );
        let before = bot.survival.xp.map_or(0, |x| x.2);
        shift(&mut bot, w, 2).await;
        assert!(bot.slot(w, 0).is_empty(), "the input was used");
        // Sharpness three is worth twenty three, so half to all of it comes back.
        let paid = bot
            .wait_until(Duration::from_secs(4), |b| {
                b.survival.xp.is_some_and(|x| x.2 - before >= 12)
            })
            .await
            .unwrap();
        assert!(paid, "xp {:?} from {before}", bot.survival.xp);
        let gained = bot.survival.xp.map_or(0, |x| x.2) - before;
        assert!(gained <= 23, "xp gained {gained}");
    });
    handle.shutdown();
}

#[test]
fn stonecutter_follows_the_synced_option_order() {
    let handle = server("menus-cutter");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Cutter").await;
        bot.command("give Cutter minecraft:stone 3").await.unwrap();
        bot.command("give Cutter minecraft:dirt 1").await.unwrap();
        let stone = id("minecraft:stone");
        let tags = magnetite_data::network::tags().get("minecraft:item");
        let accepts = |set: &ItemHolderSet| match set {
            ItemHolderSet::Items(v) => v.contains(&stone),
            ItemHolderSet::Tag(t) => {
                let t = t.trim_start_matches('#');
                tags.and_then(|m| m.get(t))
                    .is_some_and(|v| v.contains(&stone))
            }
        };
        let results: Vec<(i32, i32)> = bot
            .containers
            .stonecutter
            .iter()
            .filter(|o| accepts(&o.input))
            .map(|o| match &o.display {
                SlotDisplay::ItemStack(s) => (s.item, s.count),
                SlotDisplay::Item(i) => (*i, 1),
                other => panic!("display {other:?}"),
            })
            .collect();
        assert!(results.len() > 5, "stone options {results:?}");
        let (w, _) = open_at(&mut bot, "stonecutter", 2).await;
        menu_is(&bot, "minecraft:stonecutter");
        let s = find(&bot, w, 2, "minecraft:stone");
        place(&mut bot, w, s, 0).await;
        assert!(bot.slot(w, 1).is_empty(), "a result before any choice");
        // Every button gives the result the client lists at that index.
        for (i, (item, count)) in results.iter().enumerate() {
            button(&mut bot, w, i as i32).await;
            let r = bot.slot(w, 1);
            assert_eq!((r.item, r.count), (*item, *count), "option {i}");
        }
        let bricks = results
            .iter()
            .position(|r| r.0 == id("minecraft:stone_bricks"))
            .expect("stone bricks option");
        button(&mut bot, w, bricks as i32).await;
        // A shift click on the result keeps cutting until the stone is gone.
        shift(&mut bot, w, 1).await;
        assert!(bot.slot(w, 0).is_empty(), "stone left {:?}", bot.slot(w, 0));
        assert_eq!(total(&bot, w, 2, "minecraft:stone_bricks"), 3);
        // Stone bricks shift clicked go back into the input slot.
        let b = find(&bot, w, 2, "minecraft:stone_bricks");
        shift(&mut bot, w, b).await;
        assert_eq!(bot.slot(w, 0).item, id("minecraft:stone_bricks"));
        // A block with no stonecutter recipe stays in the inventory.
        shift(&mut bot, w, 0).await;
        let d = find(&bot, w, 2, "minecraft:dirt");
        shift(&mut bot, w, d).await;
        assert!(bot.slot(w, 0).is_empty(), "dirt went into the stonecutter");
    });
    handle.shutdown();
}

#[test]
fn loom_waits_for_a_choice_and_applies_patterns() {
    let handle = server("menus-loom");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Weaver").await;
        bot.command("give Weaver minecraft:white_banner 2")
            .await
            .unwrap();
        bot.command("give Weaver minecraft:red_dye 2")
            .await
            .unwrap();
        bot.command("give Weaver minecraft:creeper_banner_pattern 1")
            .await
            .unwrap();
        let (w, _) = open_at(&mut bot, "loom", 2).await;
        menu_is(&bot, "minecraft:loom");
        let banner = find(&bot, w, 4, "minecraft:white_banner");
        shift(&mut bot, w, banner).await;
        let dye = find(&bot, w, 4, "minecraft:red_dye");
        shift(&mut bot, w, dye).await;
        assert_eq!(bot.slot(w, 0).count, 2);
        assert_eq!(bot.slot(w, 1).count, 2);
        // Many patterns need no item, so nothing is shown until one is picked.
        assert!(bot.slot(w, 3).is_empty(), "result before a choice");
        assert_eq!(data(&bot, w, 0).unwrap_or(-1), -1, "selection");
        let reg = magnetite_data::network::registry("minecraft:banner_pattern").unwrap();
        let free = magnetite_data::network::tags()
            .get("minecraft:banner_pattern")
            .and_then(|t| t.get("minecraft:no_item_required"))
            .cloned()
            .expect("no item patterns");
        button(&mut bot, w, 2).await;
        let layer = |s: &ItemStack| match comp(s, "minecraft:banner_patterns") {
            Some(ComponentValue::BannerLayers(l)) => {
                l.last().map(|x| (x.pattern.clone(), x.color, l.len()))
            }
            _ => None,
        };
        let r = bot.slot(w, 3);
        assert_eq!(r.item, id("minecraft:white_banner"));
        assert_eq!(r.count, 1);
        assert_eq!(layer(&r), Some((Holder::Reference(free[2]), 14, 1)));
        // A pattern item with one pattern picks it at once.
        let pat = find(&bot, w, 4, "minecraft:creeper_banner_pattern");
        shift(&mut bot, w, pat).await;
        assert_eq!(bot.slot(w, 2).item, id("minecraft:creeper_banner_pattern"));
        let creeper = reg.id_of("minecraft:creeper").unwrap() as i32;
        assert_eq!(data(&bot, w, 0), Some(0), "single pattern selected");
        assert_eq!(
            layer(&bot.slot(w, 3)),
            Some((Holder::Reference(creeper), 14, 1))
        );
        // A plain click takes one result, a shift click would loop like vanilla.
        bot.click(w, 3, 0, 0).await.unwrap();
        let free = (4..40)
            .find(|&i| bot.slot(w, i).is_empty())
            .expect("free slot") as i16;
        bot.click(w, free, 0, 0).await.unwrap();
        assert_eq!(bot.slot(w, 0).count, 1, "one banner used");
        assert_eq!(bot.slot(w, 1).count, 1, "one dye used");
        assert_eq!(bot.slot(w, 2).count, 1, "the pattern item stays");
        let made = (4..40)
            .map(|i| bot.slot(w, i))
            .find(|s| s.item == id("minecraft:white_banner") && layer(s).is_some());
        assert!(made.is_some(), "patterned banner not in the inventory");
        // Taking the pattern item away clears the choice and the result.
        shift(&mut bot, w, 2).await;
        assert!(bot.slot(w, 3).is_empty(), "result without a choice");
        assert_eq!(data(&bot, w, 0), Some(-1));
    });
    handle.shutdown();
}

#[test]
fn cartography_table_scales_locks_and_copies_maps() {
    let handle = server("menus-carto");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Mapper").await;
        bot.command("give Mapper minecraft:map 2").await.unwrap();
        bot.poll_for(Duration::from_millis(300)).await.unwrap();
        bot.use_in_air(0).await.unwrap();
        let filled = id("minecraft:filled_map");
        let ok = bot
            .wait_until(Duration::from_secs(3), |b| {
                b.inventory.values().any(|s| s.item == filled)
            })
            .await
            .unwrap();
        assert!(ok, "no filled map {:?}", bot.inventory);
        bot.command("give Mapper minecraft:paper 1").await.unwrap();
        bot.command("give Mapper minecraft:glass_pane 2")
            .await
            .unwrap();
        let (w, _) = open_at(&mut bot, "cartography_table", 2).await;
        menu_is(&bot, "minecraft:cartography_table");
        let m = find(&bot, w, 3, "minecraft:filled_map");
        let first = map_id(&bot.slot(w, m as usize)).expect("map id");
        shift(&mut bot, w, m).await;
        assert_eq!(bot.slot(w, 0).item, filled, "map slot");
        // A filled map is no extra item, only paper, an empty map or glass.
        let m2 = find(&bot, w, 3, "minecraft:map");
        place(&mut bot, w, m2, 1).await;
        let copies = bot.slot(w, 2);
        assert_eq!((copies.item, copies.count), (filled, 2), "copy result");
        shift(&mut bot, w, 1).await;
        // Paper scales the map up, which makes a new map when taken.
        let paper = find(&bot, w, 3, "minecraft:paper");
        shift(&mut bot, w, paper).await;
        assert_eq!(bot.slot(w, 2).item, filled, "scale result");
        bot.click(w, 2, 0, 0).await.unwrap();
        let free = (3..39)
            .find(|&i| bot.slot(w, i).is_empty())
            .expect("free slot") as i16;
        bot.click(w, free, 0, 0).await.unwrap();
        let scaled = bot.slot(w, free as usize);
        assert_eq!(scaled.item, filled);
        let scaled_id = map_id(&scaled).expect("scaled map id");
        assert_ne!(scaled_id, first, "the scaled map kept the old id");
        assert!(
            comp(&scaled, "minecraft:map_post_processing").is_none(),
            "post processing left on the item"
        );
        // Glass locks the scaled map into a new locked copy.
        place(&mut bot, w, free, 0).await;
        let glass = find(&bot, w, 3, "minecraft:glass_pane");
        place(&mut bot, w, glass, 1).await;
        assert_eq!(bot.slot(w, 2).item, filled, "lock result");
        shift(&mut bot, w, 2).await;
        let locked = (3..39)
            .map(|i| bot.slot(w, i))
            .find(|s| s.item == filled)
            .expect("locked map");
        let locked_id = map_id(&locked).unwrap();
        assert_ne!(locked_id, scaled_id);
        // A locked map cannot be locked again.
        let l = find(&bot, w, 3, "minecraft:filled_map");
        place(&mut bot, w, l, 0).await;
        assert_eq!(map_id(&bot.slot(w, 0)), Some(locked_id));
        assert!(bot.slot(w, 1).count >= 1, "glass in place");
        assert!(bot.slot(w, 2).is_empty(), "a locked map locked again");
    });
    handle.shutdown();
}

#[test]
fn smithing_table_upgrades_to_netherite_and_trims_armor() {
    let handle = server("menus-smith");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Smith").await;
        bot.command("give Smith minecraft:netherite_upgrade_smithing_template 1")
            .await
            .unwrap();
        bot.command(
            "give Smith minecraft:diamond_sword[enchantments={\"minecraft:sharpness\":2},damage=10]",
        )
        .await
        .unwrap();
        bot.command("give Smith minecraft:netherite_ingot 1")
            .await
            .unwrap();
        bot.command("give Smith minecraft:coast_armor_trim_smithing_template 1")
            .await
            .unwrap();
        bot.command("give Smith minecraft:iron_chestplate 1")
            .await
            .unwrap();
        bot.command("give Smith minecraft:amethyst_shard 1")
            .await
            .unwrap();
        let (w, table) = open_at(&mut bot, "smithing_table", 2).await;
        menu_is(&bot, "minecraft:smithing");
        for item in [
            "minecraft:netherite_upgrade_smithing_template",
            "minecraft:diamond_sword",
            "minecraft:netherite_ingot",
        ] {
            let s = find(&bot, w, 4, item);
            shift(&mut bot, w, s).await;
        }
        assert_eq!(bot.slot(w, 0).item, id("minecraft:netherite_upgrade_smithing_template"));
        assert_eq!(bot.slot(w, 1).item, id("minecraft:diamond_sword"));
        assert_eq!(bot.slot(w, 2).item, id("minecraft:netherite_ingot"));
        let r = bot.slot(w, 3);
        assert_eq!(r.item, id("minecraft:netherite_sword"));
        assert_eq!(
            enchant_names(&r, "minecraft:enchantments"),
            vec!["minecraft:sharpness".to_owned()]
        );
        assert_eq!(comp(&r, "minecraft:damage"), Some(&ComponentValue::VarInt(10)));
        shift(&mut bot, w, 3).await;
        assert!((0..4).all(|i| bot.slot(w, i).is_empty()), "inputs left");
        assert_eq!(total(&bot, w, 4, "minecraft:netherite_sword"), 1);
        for item in [
            "minecraft:coast_armor_trim_smithing_template",
            "minecraft:iron_chestplate",
            "minecraft:amethyst_shard",
        ] {
            let s = find(&bot, w, 4, item);
            shift(&mut bot, w, s).await;
        }
        let r = bot.slot(w, 3);
        assert_eq!(r.item, id("minecraft:iron_chestplate"));
        let trim = match comp(&r, "minecraft:trim") {
            Some(ComponentValue::Trim(t)) => t.clone(),
            other => panic!("trim {other:?}"),
        };
        let mats = magnetite_data::network::registry("minecraft:trim_material").unwrap();
        let pats = magnetite_data::network::registry("minecraft:trim_pattern").unwrap();
        assert_eq!(
            trim.material,
            Holder::Reference(mats.id_of("minecraft:amethyst").unwrap() as i32)
        );
        assert_eq!(
            trim.pattern,
            Holder::Reference(pats.id_of("minecraft:coast").unwrap() as i32)
        );
        // Taking the trimmed piece and trying the same trim again shows nothing.
        shift(&mut bot, w, 3).await;
        bot.command("give Smith minecraft:coast_armor_trim_smithing_template 1")
            .await
            .unwrap();
        bot.command("give Smith minecraft:amethyst_shard 1")
            .await
            .unwrap();
        bot.poll_for(Duration::from_millis(400)).await.unwrap();
        bot.close_window(w).await.unwrap();
        let w = open(&mut bot, table).await;
        for item in [
            "minecraft:coast_armor_trim_smithing_template",
            "minecraft:iron_chestplate",
            "minecraft:amethyst_shard",
        ] {
            let s = find(&bot, w, 4, item);
            shift(&mut bot, w, s).await;
        }
        assert_eq!(bot.slot(w, 1).item, id("minecraft:iron_chestplate"));
        assert!(bot.slot(w, 3).is_empty(), "the same trim twice");
    });
    handle.shutdown();
}

#[test]
fn inventory_changed_fires_when_only_components_change() {
    let handle = server("menus-invchange");
    rt().block_on(async {
        let mut bot = op_bot(&handle, "Wearer").await;
        bot.command("give Wearer minecraft:iron_sword")
            .await
            .unwrap();
        bot.poll_for(Duration::from_secs(1)).await.unwrap();
        assert!(
            !bot.advancements.completed("t:worn_sword"),
            "plain sword matched"
        );
        // The same item with only a new damage value is a change too.
        bot.command("item replace entity Wearer hotbar.0 with minecraft:iron_sword[damage=5]")
            .await
            .unwrap();
        let done = bot
            .wait_until(Duration::from_secs(3), |b| {
                b.advancements.completed("t:worn_sword")
            })
            .await
            .unwrap();
        assert!(
            done,
            "no inventory change seen for the damage, chat {:?}",
            bot.chat
        );
    });
    handle.shutdown();
}
