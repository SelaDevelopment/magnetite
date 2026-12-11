// Entities keep their vanilla saved fields across restarts. The vanilla check is ignored.

use magnetite::Config;
use magnetite_anvil::{ChunkStorage, Compression};
use magnetite_nbt::{Compound, Tag};
use magnetite_testbot::Bot;
use magnetite_world::ChunkPos;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

// A vanilla 26.3 server jar named by the MAGNETITE_VANILLA_JAR variable.
fn vanilla_jar() -> Option<String> {
    std::env::var("MAGNETITE_VANILLA_JAR")
        .ok()
        .filter(|p| std::path::Path::new(p).exists())
}

// One summoned entity with the saved fields it must keep.
struct Case {
    kind: &'static str,
    at: [f64; 3],
    nbt: &'static str,
    checks: &'static [(&'static str, &'static str)],
}

const fn case(
    kind: &'static str,
    at: [f64; 3],
    nbt: &'static str,
    checks: &'static [(&'static str, &'static str)],
) -> Case {
    Case {
        kind,
        at,
        nbt,
        checks,
    }
}

// Blocks the hanging entities and the lead need, offsets from the row origin.
const BLOCKS: &[([i32; 3], &str)] = &[
    ([6, -60, 3], "minecraft:stone"),
    ([8, -59, 3], "minecraft:stone"),
    ([36, -60, 3], "minecraft:oak_fence"),
    ([0, -60, 6], "minecraft:oak_stairs[facing=east]"),
];

const CASES: &[Case] = &[
    case(
        "minecraft:wolf",
        [2.5, -60.0, 2.5],
        r#"{variant:"minecraft:black",sound_variant:"minecraft:angry",CollarColor:3b,CustomName:"Rex",CustomNameVisible:1b,Owner:[I;1,2,3,4],Sitting:1b,NoAI:1b,Age:-20000,PersistenceRequired:1b,Silent:1b,Glowing:1b,data:{k:7},active_effects:[{id:"minecraft:speed",amplifier:1b,duration:200000,ambient:0b,show_particles:1b,show_icon:1b}],attributes:[{id:"minecraft:max_health",base:40.0d}],Health:33.0f}"#,
        &[
            ("variant", r#""minecraft:black""#),
            ("sound_variant", r#""minecraft:angry""#),
            ("CollarColor", "3b"),
            ("CustomName", r#""Rex""#),
            ("Owner", "[I;1,2,3,4]"),
            ("Sitting", "1b"),
            ("Silent", "1b"),
            ("Glowing", "1b"),
            ("data.k", "7"),
            ("Health", "33.0f"),
            ("active_effects[0].id", r#""minecraft:speed""#),
            ("active_effects[0].amplifier", "1b"),
        ],
    ),
    case(
        "minecraft:armor_stand",
        [4.5, -60.0, 2.5],
        r#"{ShowArms:1b,Small:1b,NoBasePlate:1b,DisabledSlots:4144959,Pose:{Head:[10.0f,20.0f,30.0f],RightArm:[-40.0f,0.0f,5.0f]},equipment:{head:{id:"minecraft:diamond_helmet",count:1},mainhand:{id:"minecraft:stick",count:1}}}"#,
        &[
            ("ShowArms", "1b"),
            ("Small", "1b"),
            ("NoBasePlate", "1b"),
            ("DisabledSlots", "4144959"),
            ("Pose.Head", "[10.0f,20.0f,30.0f]"),
            ("Pose.RightArm", "[-40.0f,0.0f,5.0f]"),
            ("equipment.head.id", r#""minecraft:diamond_helmet""#),
            ("equipment.mainhand.id", r#""minecraft:stick""#),
        ],
    ),
    case(
        "minecraft:item_frame",
        [6.5, -59.5, 2.96875],
        r#"{Facing:2b,block_pos:[I;6,-60,2],Item:{id:"minecraft:diamond",count:1},ItemRotation:3b,ItemDropChance:0.5f,Invisible:1b,Fixed:1b}"#,
        &[
            ("Item.id", r#""minecraft:diamond""#),
            ("ItemRotation", "3b"),
            ("ItemDropChance", "0.5f"),
            ("Invisible", "1b"),
            ("Fixed", "1b"),
            ("Facing", "2b"),
            ("block_pos", "[I;6,-60,2]"),
        ],
    ),
    case(
        "minecraft:painting",
        [8.5, -58.5, 2.96875],
        r#"{variant:"minecraft:kebab",facing:2b,block_pos:[I;8,-59,2]}"#,
        &[
            ("variant", r#""minecraft:kebab""#),
            ("facing", "2b"),
            ("block_pos", "[I;8,-59,2]"),
        ],
    ),
    case(
        "minecraft:villager",
        [10.5, -60.0, 2.5],
        r#"{VillagerData:{type:"minecraft:desert",profession:"minecraft:farmer",level:2},Xp:15,Offers:{Recipes:[{buy:{id:"minecraft:wheat",count:20},sell:{id:"minecraft:emerald",count:1},uses:3,maxUses:16,xp:2,priceMultiplier:0.05f}]},Gossips:[{Type:"minor_positive",Value:10,Target:[I;1,2,3,4]}],Brain:{memories:{"minecraft:home":{value:{dimension:"minecraft:overworld",pos:[I;1,2,3]}}}},NoAI:1b}"#,
        &[
            ("VillagerData.type", r#""minecraft:desert""#),
            ("VillagerData.profession", r#""minecraft:farmer""#),
            ("VillagerData.level", "2"),
            ("Xp", "15"),
            ("Offers.Recipes[0].buy.id", r#""minecraft:wheat""#),
            ("Offers.Recipes[0].buy.count", "20"),
            ("Offers.Recipes[0].uses", "3"),
            ("Offers.Recipes[0].maxUses", "16"),
            ("Gossips[0].Type", r#""minor_positive""#),
            ("Brain.memories.minecraft:home.value.pos", "[I;1,2,3]"),
        ],
    ),
    case(
        "minecraft:area_effect_cloud",
        [12.5, -60.0, 2.5],
        r#"{Duration:100000,Radius:2.5f,WaitTime:10,potion_contents:{potion:"minecraft:poison"},potion_duration_scale:0.25f}"#,
        &[
            ("Duration", "100000"),
            ("Radius", "2.5f"),
            ("WaitTime", "10"),
            (
                "potion_contents.custom_effects[0].id",
                r#""minecraft:poison""#,
            ),
            ("potion_contents.custom_effects[0].duration", "225"),
        ],
    ),
    case(
        "minecraft:arrow",
        [14.5, -58.0, 2.5],
        r#"{NoGravity:1b,Motion:[0.0d,0.0d,0.0d],damage:5.5d,PierceLevel:2b,crit:1b,pickup:1b,weapon:{id:"minecraft:bow",count:1}}"#,
        &[
            ("damage", "5.5d"),
            ("PierceLevel", "2b"),
            ("crit", "1b"),
            ("pickup", "1b"),
            ("weapon.id", r#""minecraft:bow""#),
            ("item.id", r#""minecraft:arrow""#),
            ("NoGravity", "1b"),
        ],
    ),
    case(
        "minecraft:trident",
        [16.5, -58.0, 2.5],
        r#"{NoGravity:1b,Motion:[0.0d,0.0d,0.0d],item:{id:"minecraft:trident",count:1,components:{"minecraft:enchantments":{"minecraft:loyalty":3}}}}"#,
        &[
            ("item.id", r#""minecraft:trident""#),
            (
                "item.components.minecraft:enchantments.minecraft:loyalty",
                "3",
            ),
        ],
    ),
    case(
        "minecraft:splash_potion",
        [18.5, -58.0, 2.5],
        r#"{NoGravity:1b,Motion:[0.0d,0.0d,0.0d],Item:{id:"minecraft:splash_potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:healing"}}}}"#,
        &[
            ("Item.id", r#""minecraft:splash_potion""#),
            (
                "Item.components.minecraft:potion_contents.potion",
                r#""minecraft:healing""#,
            ),
            ("NoGravity", "1b"),
        ],
    ),
    case(
        "minecraft:firework_rocket",
        [20.5, -58.0, 2.5],
        r#"{LifeTime:1000000,FireworksItem:{id:"minecraft:firework_rocket",count:1},ShotAtAngle:1b,NoGravity:1b,Motion:[0.0d,0.0d,0.0d]}"#,
        &[
            ("LifeTime", "1000000"),
            ("ShotAtAngle", "1b"),
            ("FireworksItem.id", r#""minecraft:firework_rocket""#),
        ],
    ),
    case(
        "minecraft:donkey",
        [22.5, -60.0, 2.5],
        r#"{ChestedHorse:1b,Items:[{Slot:2b,id:"minecraft:apple",count:3}],Tame:1b,Temper:5,equipment:{saddle:{id:"minecraft:saddle",count:1}},NoAI:1b}"#,
        &[
            ("ChestedHorse", "1b"),
            ("Items[0].id", r#""minecraft:apple""#),
            ("Items[0].Slot", "2b"),
            ("Tame", "1b"),
            ("Temper", "5"),
            ("equipment.saddle.id", r#""minecraft:saddle""#),
        ],
    ),
    case(
        "minecraft:sheep",
        [24.5, -60.0, 2.5],
        r#"{Color:5b,Sheared:1b,NoAI:1b}"#,
        &[("Color", "5b"), ("Sheared", "1b")],
    ),
    case(
        "minecraft:tnt",
        [26.5, -60.0, 2.5],
        r#"{fuse:30000s,explosion_power:2.0f}"#,
        &[
            ("explosion_power", "2.0f"),
            ("block_state", r#""minecraft:tnt""#),
        ],
    ),
    case(
        "minecraft:end_crystal",
        [28.5, -60.0, 2.5],
        r#"{ShowBottom:0b,beam_target:[I;1,2,3]}"#,
        &[("ShowBottom", "0b"), ("beam_target", "[I;1,2,3]")],
    ),
    case(
        "minecraft:falling_block",
        [30.5, -55.0, 2.5],
        r#"{BlockState:{id:"minecraft:oak_stairs",properties:{facing:"east",half:"bottom",shape:"straight",waterlogged:"false"}},NoGravity:1b,Time:1,DropItem:0b}"#,
        &[
            ("BlockState.id", r#""minecraft:oak_stairs""#),
            ("BlockState.properties.facing", r#""east""#),
            ("DropItem", "0b"),
            ("NoGravity", "1b"),
        ],
    ),
    case(
        "minecraft:item",
        [32.5, -60.0, 2.5],
        r#"{Item:{id:"minecraft:golden_apple",count:2},PickupDelay:32767s,Age:-32768s}"#,
        &[
            ("Item.id", r#""minecraft:golden_apple""#),
            ("Item.count", "2"),
        ],
    ),
    case(
        "minecraft:experience_orb",
        [34.5, -60.0, 2.5],
        r#"{Value:7s,Count:2}"#,
        &[("Value", "7s"), ("Count", "2")],
    ),
    case(
        "minecraft:cow",
        [36.5, -60.0, 4.5],
        r#"{leash:[I;36,-60,3],NoAI:1b,variant:"minecraft:cold"}"#,
        &[
            ("leash", "[I;36,-60,3]"),
            ("variant", r#""minecraft:cold""#),
        ],
    ),
    case(
        "minecraft:pillager",
        [38.5, -60.0, 2.5],
        r#"{PatrolLeader:1b,Patrolling:1b,CanJoinRaid:1b,NoAI:1b,PersistenceRequired:1b}"#,
        &[
            ("PatrolLeader", "1b"),
            ("Patrolling", "1b"),
            ("CanJoinRaid", "1b"),
        ],
    ),
    case(
        "minecraft:chest_minecart",
        [40.5, -60.0, 2.5],
        r#"{Items:[{Slot:0b,id:"minecraft:stone",count:5}]}"#,
        &[
            ("Items[0].id", r#""minecraft:stone""#),
            ("Items[0].count", "5"),
        ],
    ),
    case(
        "minecraft:cat",
        [42.5, -60.0, 2.5],
        r#"{variant:"minecraft:jellie",CollarColor:14b,Owner:[I;5,6,7,8],NoAI:1b}"#,
        &[
            ("variant", r#""minecraft:jellie""#),
            ("CollarColor", "14b"),
            ("Owner", "[I;5,6,7,8]"),
        ],
    ),
    case(
        "minecraft:snowball",
        [44.5, -58.0, 2.5],
        r#"{NoGravity:1b,Motion:[0.0d,0.0d,0.0d]}"#,
        &[("Item.id", r#""minecraft:snowball""#), ("NoGravity", "1b")],
    ),
    case(
        "minecraft:slime",
        [46.5, -60.0, 2.5],
        r#"{Size:2,NoAI:1b}"#,
        &[("Size", "2")],
    ),
    case(
        "minecraft:zombie",
        [48.5, -60.0, 2.5],
        r#"{IsBaby:1b,NoAI:1b,CanBreakDoors:1b,PersistenceRequired:1b}"#,
        &[("IsBaby", "1b"), ("CanBreakDoors", "1b")],
    ),
    case(
        "minecraft:creeper",
        [50.5, -60.0, 2.5],
        r#"{powered:1b,NoAI:1b,PersistenceRequired:1b}"#,
        &[("powered", "1b")],
    ),
    case(
        "minecraft:parrot",
        [52.5, -60.0, 2.5],
        r#"{Variant:2,NoAI:1b}"#,
        &[("Variant", "2")],
    ),
    case(
        "minecraft:oak_chest_boat",
        [54.5, -60.0, 2.5],
        r#"{Items:[{Slot:1b,id:"minecraft:dirt",count:1}]}"#,
        &[("Items[0].id", r#""minecraft:dirt""#)],
    ),
    case(
        "minecraft:text_display",
        [56.5, -58.0, 2.5],
        r#"{text:"hello",billboard:"center",background:5}"#,
        &[
            ("text", r#""hello""#),
            ("billboard", r#""center""#),
            ("background", "5"),
        ],
    ),
    case(
        "minecraft:marker",
        [58.5, -58.0, 2.5],
        r#"{data:{m:1}}"#,
        &[("data.m", "1")],
    ),
    case(
        "minecraft:frog",
        [60.5, -60.0, 2.5],
        r#"{variant:"minecraft:cold",NoAI:1b}"#,
        &[("variant", r#""minecraft:cold""#)],
    ),
];

fn server(dir: &Path) -> magnetite::Handle {
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 5,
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

async fn settle(bot: &mut Bot, secs: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(secs) {
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
    }
}

// The position also goes in the data, so hanging entities find their block while they load.
fn summon_line(c: &Case, dz: f64) -> String {
    let (x, y, z) = (c.at[0], c.at[1], c.at[2] + dz);
    let nbt = shift(c.nbt, dz as i32);
    let rest = &nbt[1..];
    let sep = if rest == "}" { "" } else { "," };
    format!(
        "summon {} {x} {y} {z} {{Pos:[{x:?}d,{y:?}d,{z:?}d]{sep}{rest}",
        c.kind
    )
}

// Moves the block positions inside the saved data of a case by some blocks along z.
fn shift(nbt: &str, dz: i32) -> String {
    if dz == 0 {
        return nbt.to_owned();
    }
    let mut out = nbt.to_owned();
    for key in ["block_pos:[I;", "leash:[I;"] {
        if let Some(i) = out.find(key) {
            let start = i + key.len();
            let end = start + out[start..].find(']').unwrap();
            let mut v: Vec<i32> = out[start..end]
                .split(',')
                .map(|s| s.trim().parse().unwrap())
                .collect();
            v[2] += dz;
            let s = format!("{},{},{}", v[0], v[1], v[2]);
            out.replace_range(start..end, &s);
        }
    }
    out
}

fn block_lines(dz: i32) -> Vec<String> {
    BLOCKS
        .iter()
        .map(|(p, b)| format!("setblock {} {} {} {b}", p[0], p[1], p[2] + dz))
        .collect()
}

// Value at a dotted path with list indexes, keys may hold colons.
fn at<'a>(c: &'a Compound, path: &str) -> Option<&'a Tag> {
    let mut cur: Option<&Tag> = None;
    for part in path.split('.') {
        let (key, index) = match part.find('[') {
            Some(i) => (
                &part[..i],
                part[i + 1..part.len() - 1].parse::<usize>().ok(),
            ),
            None => (part, None),
        };
        let map = match cur {
            None => c,
            Some(Tag::Compound(m)) => m,
            _ => return None,
        };
        let mut t = map.get(key)?;
        if let Some(i) = index {
            t = match t {
                Tag::List(l) => l.get(i)?,
                _ => return None,
            };
        }
        cur = Some(t);
    }
    cur
}

// Tags compared as values, typed arrays and lists of numbers alike.
fn same(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Float(x), Tag::Float(y)) => (x - y).abs() < 1.0e-4,
        (Tag::Double(x), Tag::Double(y)) => (x - y).abs() < 1.0e-6,
        (Tag::List(x), Tag::List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        _ => a == b,
    }
}

// Problems of one saved entity against its case, built some blocks further along z.
fn check(c: &Case, tag: &Compound, dz: i32) -> Vec<String> {
    let mut bad = Vec::new();
    for (path, want) in c.checks {
        let mut want = magnetite_command::snbt::parse(want).expect("check value parses");
        if let (true, Tag::IntArray(v)) = (matches!(*path, "block_pos" | "leash"), &mut want) {
            v[2] += dz;
        }
        match at(tag, path) {
            Some(got) if same(got, &want) => {}
            got => bad.push(format!("{} {path}: want {want:?}, got {got:?}", c.kind)),
        }
    }
    bad
}

fn dimension(dir: &Path) -> PathBuf {
    dir.join("dimensions/minecraft/overworld")
}

// Every saved entity of the chunks around the test rows.
fn saved_entities(world: &Path) -> Vec<Compound> {
    let storage = ChunkStorage::open(&dimension(world), Compression::Zlib);
    let mut out = Vec::new();
    for x in -2..=5 {
        for z in -2..=3 {
            out.extend(
                storage
                    .load_entities(ChunkPos::new(x, z))
                    .unwrap_or_default(),
            );
        }
    }
    storage.close();
    out
}

fn kind_of(t: &Compound) -> &str {
    t.get("id").and_then(Tag::as_str).unwrap_or("")
}

fn z_of(t: &Compound) -> f64 {
    match t.get("Pos") {
        Some(Tag::List(l)) => match l.get(2) {
            Some(Tag::Double(d)) => *d,
            _ => 0.0,
        },
        _ => 0.0,
    }
}

// Checks each case against the saved entity of its kind in a z band.
fn check_saved(list: &[Compound], z: std::ops::Range<f64>, what: &str) {
    let dz = z.start as i32;
    let mut bad = Vec::new();
    for c in CASES {
        let found = list
            .iter()
            .find(|t| kind_of(t) == c.kind && z.contains(&z_of(t)));
        match found {
            Some(t) => bad.extend(check(c, t, dz)),
            None => bad.push(format!("{} missing", c.kind)),
        }
    }
    for t in list {
        if matches!(
            kind_of(t),
            "minecraft:lightning_bolt" | "minecraft:leash_knot"
        ) {
            bad.push(format!("{} must not be saved", kind_of(t)));
        }
    }
    for b in &bad {
        eprintln!("{what}: {b}");
    }
    if !bad.is_empty() {
        for t in list {
            eprintln!("{what} saved {} at {:?}", kind_of(t), t.get("Pos"));
        }
    }
    assert!(bad.is_empty(), "{what}: {} problems", bad.len());
}

// Builds the test rows in a Magnetite world.
fn build_rows(dir: &Path) {
    let handle = server(dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Builder").await.unwrap();
        handle.command("op Builder");
        settle(&mut bot, 3).await;
        for l in block_lines(0) {
            handle.command(&l);
        }
        settle(&mut bot, 1).await;
        for c in CASES {
            handle.command(&summon_line(c, 0.0));
        }
        handle.command("summon minecraft:lightning_bolt 62.5 -60 2.5");
        settle(&mut bot, 3).await;
    });
    handle.shutdown();
}

#[test]
fn entities_keep_their_fields_across_restarts() {
    let dir = magnetite_testbot::temp_server_dir("entity-restart");
    build_rows(&dir);
    let world = dir.join("world");
    check_saved(&saved_entities(&world), 0.0..8.0, "first save");

    // The second run loads every entity and saves it again.
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Builder").await.unwrap();
        settle(&mut bot, 4).await;
        assert!(
            bot.entity_of_type("minecraft:wolf").is_some(),
            "the saved wolf is back in the world"
        );
    });
    handle.shutdown();
    check_saved(&saved_entities(&world), 0.0..8.0, "after a restart");
}

struct Vanilla {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    log: Vec<String>,
}

impl Vanilla {
    fn start(dir: &Path) -> Option<Self> {
        let jar = vanilla_jar()?;
        std::fs::write(dir.join("eula.txt"), "eula=true\n").ok()?;
        std::fs::write(
            dir.join("server.properties"),
            "level-name=world\nonline-mode=false\nspawn-protection=0\nview-distance=4\nsimulation-distance=4\npause-when-empty-seconds=0\nspawn-monsters=false\nspawn-animals=false\n",
        )
        .ok()?;
        let mut child = Command::new("java")
            .args(["-jar", &jar, "--nogui"])
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        let (tx, rx) = channel();
        let out = child.stdout.take()?;
        let err = child.stderr.take()?;
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if tx2.send(format!("stderr: {line}")).is_err() {
                    break;
                }
            }
        });
        let mut v = Vanilla {
            child,
            stdin,
            lines: rx,
            log: Vec::new(),
        };
        v.wait_for("Done (", Duration::from_secs(300))?;
        Some(v)
    }

    fn send(&mut self, cmd: &str) {
        writeln!(self.stdin, "{cmd}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn wait_for(&mut self, needle: &str, limit: Duration) -> Option<String> {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if let Ok(l) = self.lines.recv_timeout(Duration::from_millis(200)) {
                self.log.push(l.clone());
                if l.contains(needle) {
                    return Some(l);
                }
            }
        }
        None
    }

    fn drain(&mut self, d: Duration) {
        let end = Instant::now() + d;
        while Instant::now() < end {
            if let Ok(l) = self.lines.recv_timeout(Duration::from_millis(100)) {
                self.log.push(l);
            }
        }
    }

    // The saved data of the first entity of a kind in a z band, as the server prints it.
    fn entity_data(&mut self, kind: &str, z: f64) -> Option<Compound> {
        self.send(&format!(
            "data get entity @e[type={kind},limit=1,x=0,y=-64,z={z},dx=80,dy=400,dz=6]"
        ));
        let l = self.wait_for("entity data", Duration::from_secs(10))?;
        let snbt = &l[l.find("entity data: ")? + "entity data: ".len()..];
        magnetite_command::snbt::parse_compound(snbt).ok()
    }

    fn stop(mut self) {
        self.send("stop");
        let end = Instant::now() + Duration::from_secs(120);
        while Instant::now() < end {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            self.drain(Duration::from_millis(200));
        }
        let _ = self.child.kill();
    }
}

impl Drop for Vanilla {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else if e.file_name() != "session.lock" {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

// Saved entities by uuid.
fn by_uuid(list: Vec<Compound>) -> HashMap<Vec<i32>, Compound> {
    list.into_iter()
        .filter_map(|t| match t.get("UUID") {
            Some(Tag::IntArray(u)) => Some((u.clone(), t)),
            _ => None,
        })
        .collect()
}

// Keys whose values change while an entity lives, compared only for presence.
const LIVE: &[&str] = &[
    "Pos",
    "Motion",
    "Rotation",
    "Age",
    "Air",
    "Fire",
    "OnGround",
    "fall_distance",
    "HurtTime",
    "Life",
    "life",
    "Time",
    "fuse",
    "Brain",
    "attributes",
    "active_effects",
    "PortalCooldown",
    "Health",
    "ticks_since_last_hurt_by_mob",
    "LastPoseTick",
    "TicksFrozen",
    "PickupDelay",
];

#[test]
#[ignore = "drives the vanilla server, run with --ignored"]
fn vanilla_reads_magnetite_entities_and_back() {
    if vanilla_jar().is_none() {
        eprintln!("MAGNETITE_VANILLA_JAR not set, skipped");
        return;
    }
    let dir = magnetite_testbot::temp_server_dir("entity-vanilla");
    build_rows(&dir);
    let vdir = dir.join("vanilla");
    copy_dir(&dir.join("world"), &vdir.join("world"));
    let mut v = Vanilla::start(&vdir).expect("vanilla starts");
    v.send("forceload add -16 -16 80 40");
    v.drain(Duration::from_secs(10));

    // The vanilla server sees every entity Magnetite wrote with its fields.
    let mut bad = Vec::new();
    for c in CASES {
        match v.entity_data(c.kind, 0.0) {
            Some(t) => bad.extend(check(c, &t, 0)),
            None => bad.push(format!("{} not found by vanilla", c.kind)),
        }
    }
    // The same rows made by vanilla itself, sixteen blocks further along z.
    for l in block_lines(16) {
        v.send(&l);
    }
    v.drain(Duration::from_secs(1));
    for c in CASES {
        v.send(&summon_line(c, 16.0));
    }
    // Kinds Magnetite does not run, kept as they were saved.
    v.send("summon minecraft:mannequin 62.5 -60 18.5 {immovable:1b}");
    v.send("summon minecraft:interaction 64.5 -60 18.5 {width:2.0f,height:1.5f,response:1b}");
    // A block state that is not the default one, written by Magnetite and read by vanilla.
    v.send("execute if block 0 -60 6 minecraft:oak_stairs[facing=east]");
    let stairs = v.wait_for("Test ", Duration::from_secs(10));
    if !stairs.as_deref().is_some_and(|l| l.contains("Test passed")) {
        bad.push(format!("vanilla read the Magnetite stairs as {stairs:?}"));
    }
    v.send("setblock 0 -60 22 minecraft:oak_stairs[facing=north,half=top]");
    v.drain(Duration::from_secs(5));
    v.send("save-all flush");
    v.wait_for("Saved the game", Duration::from_secs(60));
    let log = v.log.clone();
    v.stop();
    // Startup notes of the server and the JVM are not about the world.
    let noise = [
        "Ambiguity between arguments",
        "OFFLINE/INSECURE MODE",
        "make no attempt to authenticate",
        "connect with any username",
        "\"online-mode\" to \"true\"",
        "stderr: WARNING",
        "Can't keep up",
    ];
    let worrying: Vec<&String> = log
        .iter()
        .filter(|l| {
            (l.contains("ERROR") || l.contains("WARN") || l.contains("Exception"))
                && !noise.iter().any(|n| l.contains(n))
        })
        .collect();
    for l in &worrying {
        eprintln!("vanilla log: {l}");
    }
    for b in &bad {
        eprintln!("vanilla read: {b}");
    }
    assert!(bad.is_empty(), "{} fields vanilla did not read", bad.len());
    assert!(
        worrying.is_empty(),
        "vanilla logged {} problems",
        worrying.len()
    );

    // Magnetite loads the world vanilla saved and writes the vanilla entities back unchanged.
    let vworld = vdir.join("world");
    let before = by_uuid(saved_entities(&vworld));
    let mdir = dir.join("again");
    copy_dir(&vworld, &mdir.join("world"));
    let handle = server(&mdir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Builder").await.unwrap();
        settle(&mut bot, 5).await;
    });
    handle.shutdown();
    let after_list = saved_entities(&mdir.join("world"));
    let storage = ChunkStorage::open(&dimension(&mdir.join("world")), Compression::Zlib);
    let tag = storage
        .load_raw(ChunkPos::new(0, 1))
        .unwrap()
        .expect("chunk saved");
    let chunk = magnetite_anvil::read_chunk(&tag, ChunkPos::new(0, 1), 0).unwrap();
    let stairs = magnetite_data::blocks::by_name("minecraft:oak_stairs")
        .and_then(|b| b.state_with(&[("facing", "north"), ("half", "top")]))
        .unwrap();
    assert_eq!(
        chunk.block(0, -60, 22 - 16),
        stairs,
        "vanilla stairs read back"
    );
    storage.close();
    check_saved(&after_list, 16.0..24.0, "vanilla rows through Magnetite");
    let after = by_uuid(after_list);
    let mut diffs = Vec::new();
    for (u, old) in &before {
        let kind = kind_of(old);
        let Some(new) = after.get(u) else {
            diffs.push(format!("{kind} {u:?} lost"));
            continue;
        };
        for (k, ov) in old {
            // A cloud keeps its base potion as the scaled effects it applies.
            let resolved = kind == "minecraft:area_effect_cloud"
                && matches!(k.as_str(), "potion_contents" | "potion_duration_scale");
            if resolved {
                continue;
            }
            match new.get(k) {
                None => diffs.push(format!("{kind} lost {k}")),
                Some(nv) if !LIVE.contains(&k.as_str()) && !same(ov, nv) => {
                    diffs.push(format!("{kind} {k}: vanilla {ov:?}, magnetite {nv:?}"))
                }
                _ => {}
            }
        }
    }
    for d in &diffs {
        eprintln!("round trip: {d}");
    }
    assert!(diffs.is_empty(), "{} fields changed", diffs.len());
}

// Value of one synched data slot the bot saw for an entity.
fn seen(bot: &Bot, id: i32, index: u8) -> Option<magnetite_protocol::types::MetaValue> {
    bot.meta
        .get(&id)?
        .iter()
        .find(|v| v.index == index)
        .map(|v| v.value.clone())
}

fn kind_id(name: &str) -> i32 {
    magnetite_data::entities::by_name(name).unwrap().id as i32
}

fn player_file(world: &Path, name: &str) -> Compound {
    let uuid = magnetite_command::args::offline_uuid(name);
    let raw = std::fs::read(world.join(format!("players/data/{uuid}.dat"))).unwrap();
    let raw = Compression::Gzip.decode(&raw).unwrap();
    magnetite_nbt::read_named(&mut raw.as_slice()).unwrap().1
}

// Age of the item saved in a chunk of a dimension, which grows only while the chunk ticks.
fn item_age(world: &Path, dim: &str, pos: ChunkPos) -> i64 {
    let storage = ChunkStorage::open(
        &world.join(format!("dimensions/minecraft/{dim}")),
        Compression::Zlib,
    );
    let list = storage.load_entities(pos).unwrap_or_default();
    storage.close();
    list.iter()
        .find(|t| kind_of(t) == "minecraft:item")
        .and_then(|t| t.get("Age"))
        .and_then(Tag::as_i64)
        .expect("the item in the forced chunk is saved")
}

#[test]
fn mounts_pearls_displays_and_forced_chunks_survive_restarts() {
    use magnetite_protocol::types::MetaValue;
    let dir = magnetite_testbot::temp_server_dir("player-links");
    let world = dir.join("world");
    let uuid = magnetite_command::args::offline_uuid("Rider").as_u128();
    let ints = [
        (uuid >> 96) as i32,
        (uuid >> 64) as i32,
        (uuid >> 32) as i32,
        uuid as i32,
    ];
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Rider").await.unwrap();
        handle.command("op Rider");
        settle(&mut bot, 3).await;
        handle.command("summon minecraft:oak_boat 3.5 -60 3.5");
        handle.command(&format!(
            "summon minecraft:ender_pearl 5.5 -40 5.5 {{NoGravity:1b,Motion:[0.0d,0.0d,0.0d],Owner:[I;{},{},{},{}]}}",
            ints[0], ints[1], ints[2], ints[3]
        ));
        handle.command(
            r#"summon minecraft:text_display 7.5 -58 3.5 {text:"hello",billboard:"center",transformation:{translation:[0.0f,1.0f,0.0f],left_rotation:{angle:1.0f,axis:[0.0f,1.0f,0.0f]},scale:[2.0f,2.0f,2.0f],right_rotation:[0.0f,0.0f,0.0f,1.0f]}}"#,
        );
        handle.command(
            r#"summon minecraft:interaction 9.5 -60 3.5 {width:2.5f,height:1.5f,response:1b}"#,
        );
        handle.command("execute in minecraft:the_nether run forceload add 100 100");
        handle.command(
            r#"execute in minecraft:the_nether run summon minecraft:item 100.5 130 100.5 {Item:{id:"minecraft:stone",count:1},NoGravity:1b,PickupDelay:10s}"#,
        );
        settle(&mut bot, 2).await;
        handle.command("ride Rider mount @e[type=minecraft:oak_boat,limit=1]");
        handle.command(r#"data merge entity @e[type=minecraft:text_display,limit=1] {text:"bye",shadow:1b}"#);
        settle(&mut bot, 2).await;
        let text = bot
            .kinds
            .iter()
            .find(|(_, k)| **k == kind_id("minecraft:text_display"))
            .map(|(id, _)| *id)
            .expect("the bot sees the text display");
        assert_eq!(seen(&bot, text, 12), Some(MetaValue::Vector3(2.0, 2.0, 2.0)), "scale");
        assert_eq!(seen(&bot, text, 15), Some(MetaValue::Byte(3)), "billboard");
        assert_eq!(seen(&bot, text, 27), Some(MetaValue::Byte(1)), "shadow after the merge");
        match seen(&bot, text, 23) {
            Some(MetaValue::Component(c)) => assert_eq!(c.to_nbt(), Tag::from("bye")),
            other => panic!("text {other:?}"),
        }
        let interaction = bot
            .kinds
            .iter()
            .find(|(_, k)| **k == kind_id("minecraft:interaction"))
            .map(|(id, _)| *id)
            .expect("the bot sees the interaction");
        assert_eq!(seen(&bot, interaction, 8), Some(MetaValue::Float(2.5)), "width");
        assert_eq!(seen(&bot, interaction, 10), Some(MetaValue::Boolean(true)), "response");
        // The rider leaves, taking the boat and the pearl into its player file.
        drop(bot);
        let mut other = Bot::connect(handle.addr, "Watcher").await.unwrap();
        settle(&mut other, 2).await;
    });
    handle.shutdown();
    let check_player = |what: &str, count: usize| {
        let tag = player_file(&world, "Rider");
        let root = tag.get("RootVehicle").and_then(Tag::as_compound);
        assert_eq!(
            root.and_then(|r| at(r, "Entity.id")),
            Some(&Tag::from("minecraft:oak_boat")),
            "{what}: the boat rides in the player file"
        );
        let pearls = match tag.get("ender_pearls") {
            Some(Tag::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        assert_eq!(pearls.len(), count, "{what}: pearls in the player file");
        let pearl = pearls[0].as_compound().unwrap();
        assert_eq!(pearl.get("id"), Some(&Tag::from("minecraft:ender_pearl")));
        assert_eq!(
            pearl.get("ender_pearl_dimension"),
            Some(&Tag::from("minecraft:overworld"))
        );
        let saved = saved_entities(&world);
        assert!(
            !saved
                .iter()
                .any(|t| matches!(kind_of(t), "minecraft:oak_boat" | "minecraft:ender_pearl")),
            "{what}: the boat and the pearl are not in the chunks"
        );
        let display = saved
            .iter()
            .find(|t| kind_of(t) == "minecraft:text_display")
            .expect("display saved");
        assert_eq!(
            at(display, "transformation.scale"),
            Some(&magnetite_command::snbt::parse("[2.0f,2.0f,2.0f]").unwrap())
        );
        assert_eq!(display.get("text"), Some(&Tag::from("bye")));
        assert_eq!(display.get("shadow"), Some(&Tag::from(true)));
    };
    check_player("after leaving", 1);
    let first = item_age(&world, "the_nether", ChunkPos::new(6, 6));

    // The second run puts the rider back on its boat and keeps the nether chunk loaded.
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Rider").await.unwrap();
        settle(&mut bot, 2).await;
        // A pearl far beyond the view keeps its chunks loaded with its tickets and flies on.
        handle.command(&format!(
            "summon minecraft:ender_pearl 200.5 -40 3.5 {{NoGravity:1b,Motion:[1.5d,0.0d,0.0d],Owner:[I;{},{},{},{}]}}",
            ints[0], ints[1], ints[2], ints[3]
        ));
        settle(&mut bot, 6).await;
    });
    handle.shutdown();
    check_player("after rejoining", 2);
    let tag = player_file(&world, "Rider");
    let far = match tag.get("ender_pearls") {
        Some(Tag::List(l)) => l[1].as_compound().cloned().unwrap(),
        _ => panic!("pearls"),
    };
    let x = match far.get("Pos") {
        Some(Tag::List(p)) => match p[0] {
            Tag::Double(x) => x,
            _ => 0.0,
        },
        _ => 0.0,
    };
    assert!(
        x > 240.0,
        "the far pearl kept flying through ticketed chunks, at x {x}"
    );
    let second = item_age(&world, "the_nether", ChunkPos::new(6, 6));
    assert!(
        second > first,
        "the forced nether chunk ticked, {first} then {second}"
    );
}
