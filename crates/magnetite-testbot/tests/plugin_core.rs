// Core Bukkit API checks through the test plugin. Needs cargo xtask java, one JVM so a single test.

use magnetite::Config;
use magnetite_data::blocks::by_name;
use magnetite_testbot::Bot;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn java_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../java")
}

fn artifacts() -> Option<(PathBuf, PathBuf)> {
    let bundle = java_dir().join("magnetite-bridge/build/bundle");
    let libs = java_dir().join("magnetite-testplugin/build/libs");
    let plugin = std::fs::read_dir(&libs)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".jar")
                && !name.ends_with("-sources.jar")
                && !name.ends_with("-javadoc.jar")
        })?;
    bundle.is_dir().then_some((bundle, plugin))
}

// Runs a plugin check and returns its answer line.
async fn check(a: &mut Bot, sub: &str, key: &str) -> String {
    a.chat.clear();
    a.command(&format!("mt {sub}")).await.unwrap();
    for _ in 0..40 {
        a.poll_for(Duration::from_millis(250)).await.unwrap();
        if let Some(l) = a.chat.iter().find(|l| l.contains(key)) {
            return l.clone();
        }
    }
    panic!("no answer to {sub}: {:?}", a.chat);
}

#[test]
fn core_api_checks() {
    let Some((bundle, plugin)) = artifacts() else {
        eprintln!("bridge bundle or test plugin missing, run cargo xtask java");
        return;
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-core-server");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    std::fs::copy(
        &plugin,
        dir.join("plugins").join(plugin.file_name().unwrap()),
    )
    .unwrap();
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        libraries_dir: bundle.display().to_string(),
        plugins_dir: dir.join("plugins").display().to_string(),
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .unwrap();
    let addr = handle.addr;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut a = Bot::connect(addr, "Alice").await.unwrap();
            handle.command("op Alice");
            a.poll_for(Duration::from_millis(1500)).await.unwrap();
            a.command("gamemode creative").await.unwrap();
            a.poll_for(Duration::from_millis(300)).await.unwrap();

            // Block data parses, reads back and places the exact state.
            let line = check(&mut a, "blockdata", "blockdata minecraft").await;
            assert!(
                line.contains("facing=EAST") && line.contains("half=TOP"),
                "{line}"
            );
            let stairs = by_name("minecraft:oak_stairs").unwrap();
            let want = stairs
                .state_with(&[("facing", "east"), ("half", "top"), ("shape", "inner_left")])
                .unwrap() as i32;
            let at = [
                a.pos[0].floor() as i32,
                a.pos[1].floor() as i32 + 4,
                a.pos[2].floor() as i32,
            ];
            assert!(
                a.wait_block(at, |s| s == want, Duration::from_secs(3))
                    .await
                    .unwrap(),
                "stairs placed {line}"
            );

            let line = check(&mut a, "gamerule", "gamerule before").await;
            assert!(
                line.contains("before=false set=true after=true text=true"),
                "{line}"
            );
            let line = check(&mut a, "worlds", "worlds 3").await;
            assert!(
                line.contains("world:NORMAL")
                    && line.contains("world_nether:NETHER")
                    && line.contains("world_the_end:THE_END")
                    && line.contains("here=world"),
                "{line}"
            );
            let line = check(&mut a, "border", "border size").await;
            assert!(
                line.contains("size=1000.0 center=10.0,20.0 damage=1.5"),
                "{line}"
            );

            // A chest block holds items through its block state inventory.
            check(&mut a, "chest place", "chest placed").await;
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "chest fill", "chest filled").await;
            assert!(line.contains("size=27"), "{line}");
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "chest read", "chest read").await;
            assert!(
                line.contains("slot2=ItemStack{DIAMOND x 5")
                    && line.contains("slot0=ItemStack{APPLE x 2"),
                "{line}"
            );

            // Item meta survives the trip through the item component codec and the chest.
            eprintln!(
                "{}",
                check(&mut a, "itemmeta write", "itemmeta written").await
            );
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "itemmeta read", "itemmeta read").await;
            assert!(
                line.contains("name=Excalibur lore=2 sharp=3 unbreakable=true cmd=7 hide=true"),
                "{line}"
            );
            let line = check(&mut a, "drops", "drops").await;
            assert!(line.contains("DIRT 1"), "{line}");

            // Block data rotates and mirrors by the vanilla rules and reads its sounds and shape.
            let line = check(&mut a, "blockdata2", "blockdata2").await;
            assert!(
                line.contains("turned=SOUTH/INNER_LEFT")
                    && line.contains("mirrored=NORTH/INNER_RIGHT")
                    && line.contains("sound=minecraft:block.stone.break")
                    && line.contains("boxes=1")
                    && line.contains("state=STONE"),
                "{line}"
            );

            // Persistent data and attribute modifiers survive the item component codec.
            check(&mut a, "pdc write", "pdc written").await;
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "pdc read", "pdc read").await;
            assert!(
                line.contains("str=hello nums=4,2 attr=1 amount=2.5"),
                "{line}"
            );

            // Sign text on both sides and the wax flag go through the block entity.
            check(&mut a, "sign place", "sign placed").await;
            a.ticks(10).await.unwrap();
            check(&mut a, "sign write", "sign written").await;
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "sign read", "sign read").await;
            assert!(
                line.contains("front=Hello back=Back waxed=true"),
                "{line}"
            );

            // A live mob takes a target, a name and gear, then goes away.
            a.command("summon minecraft:cow ~ ~ ~").await.unwrap();
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "mob set", "mob set").await;
            assert!(line.contains("mob set COW"), "{line}");
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "mob read", "mob read").await;
            assert!(
                line.contains("COW target=Alice ai=false name=Bessie visible=true helmet=IRON_HELMET health=7.0"),
                "{line}"
            );
            check(&mut a, "mob remove", "mob remove").await;
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "mob count", "mob count").await;
            assert!(line.contains("mob count 0"), "{line}");

            // A listener cancels a summoned mob.
            check(&mut a, "cancelspawn on", "cancelspawn true").await;
            a.chat.clear();
            a.command("summon minecraft:pig ~ ~ ~").await.unwrap();
            a.ticks(10).await.unwrap();
            assert!(
                a.chat.iter().any(|l| l.contains("spawncancel PIG COMMAND")),
                "{:?}",
                a.chat
            );
            let line = check(&mut a, "mob count", "mob count").await;
            assert!(line.contains("mob count 0"), "{line}");
            check(&mut a, "cancelspawn off", "cancelspawn false").await;

            // A plugin spawns a mob, dresses all slots and moves it to the nether.
            let line = check(&mut a, "mob2 spawn", "mob2 spawned").await;
            assert!(line.contains("ZOMBIE"), "{line}");
            a.ticks(10).await.unwrap();
            let line = check(&mut a, "mob2 read", "mob2 read").await;
            assert!(
                line.contains("world=world_nether IRON_HELMET IRON_CHESTPLATE IRON_LEGGINGS IRON_BOOTS IRON_SWORD SHIELD"),
                "{line}"
            );

            // A listener empties the block list of an explosion.
            check(&mut a, "flag explode on", "flag explode on").await;
            a.command("summon minecraft:tnt ~3 ~ ~ {fuse:1}").await.unwrap();
            for _ in 0..20 {
                if a.chat.iter().any(|l| l.contains("explode entity") || l.contains("explode block")) {
                    break;
                }
                a.poll_for(Duration::from_millis(250)).await.unwrap();
            }
            let boom = a
                .chat
                .iter()
                .find(|l| l.contains("explode entity") || l.contains("explode block"))
                .cloned()
                .unwrap_or_default();
            assert!(
                boom.split_whitespace()
                    .last()
                    .and_then(|n| n.parse::<i32>().ok())
                    .is_some_and(|n| n > 0),
                "{boom}"
            );
            let line = check(&mut a, "blocktype 3 -1 0", "blocktype").await;
            assert!(!line.contains("AIR"), "{line}");
            check(&mut a, "flag explode off", "flag explode off").await;

            // A listener changes a smelt result and a stale furnace snapshot keeps the items.
            check(&mut a, "flag smelt on", "flag smelt on").await;
            check(&mut a, "furnace snap", "furnace snap").await;
            a.ticks(5).await.unwrap();
            check(&mut a, "furnace load", "furnace load").await;
            a.ticks(5).await.unwrap();
            check(&mut a, "furnace fill", "furnace fill").await;
            a.ticks(5).await.unwrap();
            check(&mut a, "furnace apply", "furnace apply").await;
            a.ticks(15).await.unwrap();
            let line = check(&mut a, "furnace read", "furnace read").await;
            assert!(line.contains("out=DIAMOND"), "{line}");
            check(&mut a, "flag smelt off", "flag smelt off").await;

            // A listener cancels the move of a hopper and later lets it through.
            check(&mut a, "flag move on", "flag move on").await;
            check(&mut a, "hopper place", "hopper placed").await;
            a.ticks(5).await.unwrap();
            check(&mut a, "hopper fill", "hopper fill").await;
            a.ticks(30).await.unwrap();
            let line = check(&mut a, "hopper read", "hopper read").await;
            assert!(line.contains("chest=1 hopper=0"), "{line}");
            check(&mut a, "flag move off", "flag move off").await;
            a.ticks(30).await.unwrap();
            let line = check(&mut a, "hopper read", "hopper read").await;
            assert!(line.contains("chest=0 hopper=1"), "{line}");

            // The crafter event offers its result to listeners.
            check(&mut a, "flag crafter on", "flag crafter on").await;
            check(&mut a, "crafter place", "crafter placed").await;
            a.ticks(5).await.unwrap();
            check(&mut a, "crafter fill", "crafter fill").await;
            a.ticks(5).await.unwrap();
            a.chat.clear();
            a.command("mt crafter power").await.unwrap();
            for _ in 0..20 {
                if a.chat.iter().any(|l| l.contains("crafter OAK_PLANKS")) {
                    break;
                }
                a.poll_for(Duration::from_millis(250)).await.unwrap();
            }
            assert!(
                a.chat.iter().any(|l| l.contains("crafter OAK_PLANKS")),
                "{:?}",
                a.chat
            );
            check(&mut a, "flag crafter off", "flag crafter off").await;
            a.ticks(20).await.unwrap();
            a.command("kill @e[type=minecraft:item]").await.unwrap();
            a.ticks(5).await.unwrap();

            // A listener replaces the drops of a dying mob.
            check(&mut a, "mobdrops on", "mobdrops true").await;
            a.command("summon minecraft:cow ~8 ~ ~").await.unwrap();
            a.ticks(10).await.unwrap();
            a.command("kill @e[type=minecraft:cow]").await.unwrap();
            a.ticks(2).await.unwrap();
            assert!(
                a.chat.iter().any(|l| l.contains("handlerdrops GRASS_BLOCK 1")
                    || l.contains("handlerdrops DIRT 1")),
                "{:?}",
                a.chat
            );
            let line = check(&mut a, "itemcount", "itemcount").await;
            assert!(line.contains("itemcount 1"), "{line}");
            check(&mut a, "mobdrops off", "mobdrops false").await;
            a.command("kill @e[type=minecraft:item]").await.unwrap();
            a.ticks(5).await.unwrap();

            // A listener cancels a craft and the result stays in its slot.
            a.command("gamemode survival").await.unwrap();
            a.ticks(5).await.unwrap();
            check(&mut a, "cancelcraft on", "cancelcraft true").await;
            a.command("give Alice minecraft:oak_log 4").await.unwrap();
            a.poll_for(Duration::from_millis(500)).await.unwrap();
            a.click(0, 36, 0, 0).await.unwrap();
            a.click(0, 1, 1, 0).await.unwrap();
            a.click(0, 36, 0, 0).await.unwrap();
            let planks = magnetite_data::registries::ITEM
                .id("minecraft:oak_planks")
                .unwrap() as i32;
            assert_eq!(a.slot(0, 0).item, planks, "result {:?}", a.slot(0, 0));
            a.chat.clear();
            a.click(0, 0, 0, 0).await.unwrap();
            a.poll_for(Duration::from_millis(300)).await.unwrap();
            assert!(a.containers.carried.is_empty(), "{:?}", a.containers.carried);
            assert!(
                a.chat.iter().any(|l| l.contains("craftcancel")),
                "{:?}",
                a.chat
            );
            check(&mut a, "cancelcraft off", "cancelcraft false").await;
            a.click(0, 0, 0, 0).await.unwrap();
            assert_eq!(a.containers.carried.item, planks);
            // A listener changes the prepared result.
            a.click(0, 37, 0, 0).await.unwrap();
            check(&mut a, "prepare on", "prepare true").await;
            a.click(0, 36, 0, 0).await.unwrap();
            a.click(0, 1, 1, 0).await.unwrap();
            let stick = magnetite_data::registries::ITEM
                .id("minecraft:stick")
                .unwrap() as i32;
            assert_eq!(a.slot(0, 0).item, stick, "result {:?}", a.slot(0, 0));
            assert_eq!(a.slot(0, 0).count, 7);
            a.command("gamemode creative").await.unwrap();
            a.ticks(5).await.unwrap();

            // The chunk load event fires, and a teleport across worlds changes the player's world.
            let line = check(&mut a, "chunks", "chunks ").await;
            assert!(!line.contains("chunks 0"), "{line}");
            check(&mut a, "nether", "nether teleport").await;
            for _ in 0..40 {
                if a.chat
                    .iter()
                    .any(|l| l.contains("changedworld from world to world_nether"))
                {
                    break;
                }
                a.poll_for(Duration::from_millis(250)).await.unwrap();
            }
            assert!(
                a.chat
                    .iter()
                    .any(|l| l.contains("changedworld from world to world_nether")),
                "{:?}",
                a.chat
            );
            let line = check(&mut a, "worlds", "worlds 3").await;
            assert!(line.contains("here=world_nether"), "{line}");

            // A mob that dies raises the entity death event.
            a.command("summon minecraft:cow ~ ~ ~").await.unwrap();
            a.ticks(10).await.unwrap();
            a.chat.clear();
            a.command("kill @e[type=minecraft:cow]").await.unwrap();
            for _ in 0..40 {
                if a.chat.iter().any(|l| l.contains("mobdeath COW")) {
                    break;
                }
                a.poll_for(Duration::from_millis(250)).await.unwrap();
            }
            assert!(
                a.chat.iter().any(|l| l.contains("mobdeath COW dead=true")),
                "{:?}",
                a.chat
            );
        });
    handle.shutdown();
}
