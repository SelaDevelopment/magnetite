use magnetite_command::lang::render;
use magnetite_command::profile::TickSample;
use magnetite_command::server::TitleKind;
use magnetite_command::*;
use magnetite_text::Component;
use uuid::Uuid;

struct M {
    players: Vec<Target>,
    others: Vec<Target>,
    out: Vec<String>,
    world: WorldState,
    lists: Lists,
    dim: String,
    dir: std::path::PathBuf,
    camera: Option<i32>,
    blocks: std::collections::HashMap<[i32; 3], u32>,
    bes: std::collections::HashMap<[i32; 3], magnetite_nbt::Compound>,
    // Blocks put down and blocks whose neighbours were told in order.
    steps: Vec<(Step, [i32; 3])>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Put,
    Broke,
    Told,
}

impl M {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("magnetite-finish-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let p = |id: i32, name: &str, mode: GameMode| Target {
            id,
            uuid: magnetite_command::args::offline_uuid(name),
            name: name.into(),
            kind: "minecraft:player".into(),
            pos: [0.5, 64.0, 0.5],
            rot: [0.0; 2],
            game_mode: Some(mode),
        };
        let mob = |id: i32, name: &str, kind: &str| Target {
            id,
            uuid: Uuid::from_u128(id as u128),
            name: name.into(),
            kind: kind.into(),
            pos: [3.0, 64.0, 3.0],
            rot: [0.0; 2],
            game_mode: None,
        };
        M {
            players: vec![
                p(1, "Steve", GameMode::Survival),
                p(2, "Alex", GameMode::Spectator),
            ],
            others: vec![
                mob(3, "Horse", "minecraft:horse"),
                mob(4, "Marker", "minecraft:marker"),
            ],
            out: Vec::new(),
            world: WorldState::default(),
            lists: Lists::load(&dir, false, 4),
            dim: "minecraft:overworld".into(),
            dir,
            camera: None,
            blocks: Default::default(),
            bes: Default::default(),
            steps: Vec::new(),
        }
    }
}

impl Drop for M {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Server for M {
    fn players(&self) -> Vec<Target> {
        self.players.clone()
    }
    fn entities(&self) -> Vec<Target> {
        self.players.iter().chain(&self.others).cloned().collect()
    }
    fn tell(&mut self, _p: i32, msg: Component) {
        self.out.push(render(&msg));
    }
    fn console(&mut self, line: String) {
        self.out.push(line);
    }
    fn kick(&mut self, _: i32, _: Component, _: &str) {}
    fn set_game_mode(&mut self, _: i32, _: GameMode) -> ModeChange {
        ModeChange::Done
    }
    fn teleport(&mut self, _: i32, _: [f64; 3], _: Option<[f32; 2]>) {}
    fn summon(
        &mut self,
        _: &str,
        _: [f64; 3],
    ) -> Result<Target, magnetite_command::dispatch::CommandError> {
        Err(magnetite_command::lang::text("no").into())
    }
    fn kill(&mut self, _: i32) {}
    fn set_block(&mut self, pos: [i32; 3], state: u32) -> bool {
        let old = self.blocks.insert(pos, state).unwrap_or(0);
        if magnetite_data::block_data::block_entity(state).is_none() {
            self.bes.remove(&pos);
        } else if old != state {
            self.bes.insert(pos, Default::default());
        }
        old != state
    }
    fn write_block(&mut self, pos: [i32; 3], state: u32, _: u32) -> bool {
        self.steps.push((Step::Put, pos));
        self.set_block(pos, state)
    }
    fn place_block(&mut self, pos: [i32; 3], state: u32, _: bool) -> bool {
        self.steps.push((Step::Put, pos));
        self.set_block(pos, state)
    }
    fn block_placed(&mut self, pos: [i32; 3], _: u32) {
        self.steps.push((Step::Told, pos));
    }
    fn destroy_block(&mut self, pos: [i32; 3]) -> bool {
        self.steps.push((Step::Broke, pos));
        self.set_block(pos, 0)
    }
    fn block(&self, pos: [i32; 3]) -> Option<u32> {
        Some(self.blocks.get(&pos).copied().unwrap_or(0))
    }
    fn block_entity_nbt(&self, pos: [i32; 3]) -> Option<magnetite_nbt::Compound> {
        self.bes.get(&pos).cloned()
    }
    fn set_block_entity_nbt(&mut self, pos: [i32; 3], tag: &magnetite_nbt::Compound) -> bool {
        self.bes.insert(pos, tag.clone());
        true
    }
    fn set_spawn(&mut self, _: i32, _: [i32; 3], _: [f32; 2]) {}
    fn transfer(&mut self, _: i32, _: &str, _: i32) {}
    fn title(&mut self, _: i32, _: TitleKind) {}
    fn stop(&mut self) {}
    fn save(&mut self, _: bool) -> bool {
        true
    }
    fn max_players(&self) -> usize {
        20
    }
    fn online_mode(&self) -> bool {
        false
    }
    fn ip(&self, _: i32) -> Option<String> {
        None
    }
    fn permissions_changed(&mut self, _: Uuid) {}
    fn set_property(&mut self, _: &str, _: &str) {}
    fn world(&mut self) -> &mut WorldState {
        &mut self.world
    }
    fn world_ref(&self) -> &WorldState {
        &self.world
    }
    fn lists(&mut self) -> magnetite_command::ListsGuard<'_> {
        Box::new(&mut self.lists)
    }
    fn tps(&self) -> TpsReport {
        TpsReport::default()
    }
    fn dimensions(&self) -> Vec<String> {
        ["overworld", "the_nether", "the_end"]
            .map(|d| format!("minecraft:{d}"))
            .to_vec()
    }
    fn current_dimension(&self) -> String {
        self.dim.clone()
    }
    fn enter_dimension(&mut self, dim: &str) -> bool {
        self.dim = dim.to_owned();
        self.world.cmd.switch_world(dim);
        true
    }
    fn relation(&self, id: i32, rel: &str) -> Vec<i32> {
        match (id, rel) {
            (1, "vehicle") => vec![3],
            (3, "passengers") => vec![1],
            (3, "controller") => Vec::new(),
            _ => Vec::new(),
        }
    }
    fn spectate(&mut self, _player: i32, target: Option<i32>) -> bool {
        self.camera = target;
        true
    }
    fn server_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.dir.clone())
    }
    fn dimension_of(&self, id: i32) -> String {
        if id == 4 {
            "minecraft:the_nether".into()
        } else {
            "minecraft:overworld".into()
        }
    }
}

fn run(m: &mut M, d: &Dispatcher, line: &str) -> i32 {
    m.out.clear();
    d.execute(m, &Source::console(), line)
}

fn last(m: &M) -> String {
    m.out.last().cloned().unwrap_or_default()
}

#[test]
fn random_sequences_repeat_after_reset() {
    let d = Dispatcher::new();
    let mut m = M::new("random");
    m.world.seed = 1234;
    let draw = |m: &mut M| -> Vec<i32> {
        (0..6)
            .map(|_| run(m, &d, "random value 1..1000 minecraft:test"))
            .collect()
    };
    let a = draw(&mut m);
    assert!(a.iter().all(|v| (1..=1000).contains(v)));
    assert_eq!(run(&mut m, &d, "random reset minecraft:test"), 1);
    assert_eq!(last(&m), "Reset random sequence minecraft:test");
    assert_eq!(draw(&mut m), a);
    assert_eq!(run(&mut m, &d, "random reset test 5 false false"), 1);
    let salted = draw(&mut m);
    assert_ne!(salted, a);
    assert_eq!(run(&mut m, &d, "random reset *"), 1);
    assert_eq!(last(&m), "Reset 1 random sequence(s)");
    assert_eq!(draw(&mut m), a);
    assert_eq!(run(&mut m, &d, "random reset * 7"), 1);
    assert_ne!(draw(&mut m), a);
    let saved = m.world.cmd.seq().to_nbt();
    let mut back = magnetite_command::sequences::RandomSequences::default();
    back.load_nbt(&saved);
    assert_eq!(back.salt, 7);
    assert_eq!(back.sequences, m.world.cmd.seq().sequences);
}

#[test]
fn random_ranges_like_vanilla() {
    let d = Dispatcher::new();
    let mut m = M::new("ranges");
    assert_eq!(run(&mut m, &d, "random value 5..5"), 0);
    assert_eq!(last(&m), "The range of the random value must be at least 1");
    assert_eq!(run(&mut m, &d, "random value ..5"), 0);
    assert_eq!(
        last(&m),
        "The range of the random value must be at most 2147483647"
    );
    let v = run(&mut m, &d, "random value 3..4");
    assert!(v == 3 || v == 4);
    let v = run(&mut m, &d, "random roll -5..-1");
    assert!((-5..=-1).contains(&v));
    assert!(last(&m).contains("rolled"));
}

#[test]
fn worldborder_is_per_dimension() {
    let d = Dispatcher::new();
    let mut m = M::new("border");
    run(&mut m, &d, "worldborder set 1000");
    run(
        &mut m,
        &d,
        "execute in minecraft:the_nether run worldborder set 100",
    );
    assert_eq!(m.dim, "minecraft:overworld");
    assert_eq!(m.world.cmd.border.size(), 1000.0);
    let nether = m.world.cmd.border_of("minecraft:the_nether").unwrap();
    assert_eq!(nether.size(), 100.0);
    assert_eq!(
        run(
            &mut m,
            &d,
            "execute in minecraft:the_nether run worldborder get"
        ),
        100
    );
    assert_eq!(run(&mut m, &d, "worldborder get"), 1000);
    let packets = m.world.cmd.border_packets();
    let dims: Vec<&str> = packets.iter().map(|(d, _)| d.as_str()).collect();
    assert!(dims.contains(&"minecraft:overworld"));
    assert!(dims.contains(&"minecraft:the_nether"));
    assert!(m.world.cmd.drain_outbox().all.is_empty());
    assert!(m.world.cmd.border_packets().is_empty());
    m.world.cmd.switch_world("minecraft:the_nether");
    assert_eq!(m.world.cmd.border.size(), 100.0);
    assert_eq!(
        m.world
            .cmd
            .border_of("minecraft:overworld")
            .map(|b| b.size()),
        Some(1000.0)
    );
    assert_eq!(run(&mut m, &d, "worldborder add 10 20"), 10);
    m.world.cmd.tick_borders();
    assert!(m.world.cmd.border.size() > 100.0);
}

#[test]
fn debug_profiler_writes_report() {
    let d = Dispatcher::new();
    let mut m = M::new("debug");
    assert_eq!(run(&mut m, &d, "debug stop"), 0);
    assert_eq!(last(&m), "The tick profiler hasn't started");
    run(&mut m, &d, "debug start");
    assert_eq!(last(&m), "Started tick profiling");
    run(&mut m, &d, "debug start");
    assert_eq!(last(&m), "The tick profiler is already started");
    for t in 0..41 {
        m.world.cmd.profiler.tick(TickSample {
            tick: t,
            nanos: 5_000_000,
            phases: [500_000; 8],
        });
    }
    run(&mut m, &d, "debug stop");
    assert!(last(&m).starts_with("Stopped tick profiling after"));
    assert!(last(&m).contains("and 40 tick(s)"));
    let dir = m.dir.join("debug");
    let report = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("profile-results-")
        })
        .expect("report file");
    let text = std::fs::read_to_string(report.path()).unwrap();
    assert!(text.contains("Tick span: 40 ticks"));
    assert!(text.contains("|   entities(40/1) - 10.00%"));
}

#[test]
fn perf_report_zip_and_errors() {
    let d = Dispatcher::new();
    let mut m = M::new("perf");
    run(&mut m, &d, "perf stop");
    assert_eq!(last(&m), "The performance profiler hasn't started");
    run(&mut m, &d, "perf start");
    assert!(last(&m).starts_with("Started a 10-second performance profiling run"));
    run(&mut m, &d, "perf start");
    assert_eq!(last(&m), "The performance profiler is already started");
    let p = &mut m.world.cmd.profiler;
    let tick = |t: u64, ms: u64| TickSample {
        tick: t,
        nanos: ms * 1_000_000,
        phases: [ms * 100_000; 8],
    };
    assert!(p.tick(tick(0, 2)).is_none());
    for t in 1..10 {
        assert!(p.tick(tick(t, if t == 5 { 20 } else { 2 })).is_none());
    }
    run(&mut m, &d, "perf stop");
    let done = m.world.cmd.profiler.tick(tick(10, 2)).expect("finished");
    assert_eq!(done.ticks, 10);
    let name = magnetite_command::profile::save_perf(
        &m.dir,
        "world",
        "Minecraft Version: 26.4.1\n",
        &done,
    )
    .unwrap();
    assert!(name.ends_with("-world-26.4.1.zip"));
    let f = std::fs::File::open(m.dir.join("debug/profiling").join(&name)).unwrap();
    let zip = zip_names(f);
    assert!(zip.contains(&"system.txt".to_owned()));
    assert!(zip.contains(&"server/metrics/ticking.csv".to_owned()));
    assert!(zip.contains(&"server/profiling.txt".to_owned()));
    assert!(
        zip.iter()
            .any(|n| n.starts_with("server/deviations/ticktime/5@"))
    );
}

fn zip_names(f: std::fs::File) -> Vec<String> {
    // The zip central directory lists names after a fixed header.
    use std::io::Read;
    let mut b = Vec::new();
    let mut f = f;
    f.read_to_end(&mut b).unwrap();
    let mut names = Vec::new();
    let mut i = 0;
    while i + 46 <= b.len() {
        if b[i..i + 4] == [0x50, 0x4b, 0x01, 0x02] {
            let n = u16::from_le_bytes([b[i + 28], b[i + 29]]) as usize;
            names.push(String::from_utf8_lossy(&b[i + 46..i + 46 + n]).into_owned());
            i += 46 + n;
        } else {
            i += 1;
        }
    }
    names
}

#[test]
fn jfr_and_test_are_not_supported() {
    let d = Dispatcher::new();
    let mut m = M::new("jfr");
    run(&mut m, &d, "jfr start");
    assert_eq!(last(&m), "Failed to start JFR profiling");
    run(&mut m, &d, "jfr stop");
    assert!(last(&m).starts_with("Failed to dump JFR recording"));
    run(&mut m, &d, "test stop");
    assert!(last(&m).contains("GameTest"));
}

#[test]
fn execute_on_follows_relations() {
    let d = Dispatcher::new();
    let mut m = M::new("relations");
    run(&mut m, &d, "scoreboard objectives add n dummy");
    run(
        &mut m,
        &d,
        "execute as Steve on vehicle run scoreboard players set @s n 5",
    );
    let horse = Uuid::from_u128(3).to_string();
    assert_eq!(m.world.cmd.scoreboard.value(&horse, "n"), 5);
    let hits = run(
        &mut m,
        &d,
        "execute as Steve on vehicle on passengers run scoreboard players add @s n 1",
    );
    assert_eq!(hits, 1);
    assert_eq!(m.world.cmd.scoreboard.value("Steve", "n"), 1);
    assert_eq!(
        run(
            &mut m,
            &d,
            "execute as Steve on vehicle on controller run scoreboard players add @s n 1",
        ),
        0
    );
}

#[test]
fn spectate_checks_in_vanilla_order() {
    let d = Dispatcher::new();
    let mut m = M::new("spectate");
    run(&mut m, &d, "spectate Alex Alex");
    assert_eq!(last(&m), "Cannot spectate yourself");
    run(&mut m, &d, "spectate Alex Steve");
    assert_eq!(last(&m), "Steve is not in spectator mode");
    run(
        &mut m,
        &d,
        "spectate @e[type=minecraft:marker,limit=1] Alex",
    );
    assert_eq!(last(&m), "Marker cannot be spectated");
    assert_eq!(run(&mut m, &d, "spectate Steve Alex"), 1);
    assert_eq!(m.camera, Some(1));
}

#[test]
fn position_filters_limit_selectors_to_the_source_world() {
    let d = Dispatcher::new();
    let mut m = M::new("worlds");
    run(&mut m, &d, "scoreboard objectives add n dummy");
    let all = run(
        &mut m,
        &d,
        "execute as @e run scoreboard players add #all n 1",
    );
    assert_eq!(all, 4);
    run(
        &mut m,
        &d,
        "execute as @e[distance=..100] run scoreboard players add #near n 1",
    );
    assert_eq!(m.world.cmd.scoreboard.value("#near", "n"), 3);
    run(
        &mut m,
        &d,
        "execute in minecraft:the_nether as @e[x=0,y=64,z=3,dx=50] run scoreboard players add #nether n 1",
    );
    assert_eq!(m.world.cmd.scoreboard.value("#nether", "n"), 1);
    let low = "execute in minecraft:the_nether as @e[x=0,dx=50] run say hi";
    assert_eq!(run(&mut m, &d, low), 0, "the box is one block high");
}

#[test]
fn setblock_fill_and_clone_apply_block_entity_data() {
    let d = Dispatcher::new();
    let mut m = M::new("blocknbt");
    let items = "Items:[{Slot:0b,id:\"minecraft:stone\",count:1}]";
    assert_eq!(
        run(
            &mut m,
            &d,
            &format!("setblock 1 64 1 minecraft:chest{{{items}}}")
        ),
        1
    );
    let has_items = |m: &M, p: [i32; 3]| m.bes.get(&p).is_some_and(|c| c.contains_key("Items"));
    assert!(has_items(&m, [1, 64, 1]));
    assert_eq!(
        run(&mut m, &d, "fill 3 64 1 4 64 1 minecraft:barrel{Lock:{}}"),
        2
    );
    assert!(
        m.bes
            .get(&[4, 64, 1])
            .is_some_and(|c| c.contains_key("Lock"))
    );
    run(&mut m, &d, "clone 1 64 1 1 64 1 8 64 8");
    assert!(has_items(&m, [8, 64, 8]));
    assert_eq!(run(&mut m, &d, "setblock 9 64 9 minecraft:chest{bad"), 0);
}

#[test]
fn debug_function_traces_into_the_debug_folder() {
    use magnetite_command::function::parse_function;
    let d = Dispatcher::new();
    let mut m = M::new("trace");
    let lib = &mut m.world.cmd.library;
    for (id, src) in [
        (
            "test:a",
            "scoreboard objectives add t dummy\nscoreboard players set x t 3\nfunction test:b",
        ),
        ("test:b", "scoreboard players get nobody t"),
    ] {
        lib.functions.insert(
            id.into(),
            std::sync::Arc::new(parse_function(id, src).unwrap()),
        );
    }
    run(&mut m, &d, "debug function test:a");
    assert!(
        last(&m)
            .starts_with("Traced 3 command(s) from function 'test:a' to output file debug-trace-"),
        "{:?}",
        m.out
    );
    let file = std::fs::read_dir(m.dir.join("debug"))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("debug-trace-"))
        .expect("trace file");
    let text = std::fs::read_to_string(file.path()).unwrap();
    assert!(
        text.starts_with("test:a\n    [F] test:a size=3\n"),
        "{text}"
    );
    assert!(
        text.contains("[R = 3] scoreboard players set x t 3"),
        "{text}"
    );
    assert!(text.contains("[F] test:b size=1"), "{text}");
    assert!(text.contains("[E] "), "{text}");
    assert_eq!(run(&mut m, &d, "debug function test:nope"), 0);
}

#[test]
fn neighbours_hear_of_a_fill_or_clone_once_all_blocks_stand() {
    let d = Dispatcher::new();
    let mut m = M::new("order");
    let kinds = |m: &mut M| -> Vec<Step> {
        let mut all: Vec<Step> = std::mem::take(&mut m.steps)
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        all.dedup();
        all
    };
    assert_eq!(run(&mut m, &d, "fill 0 64 0 1 65 1 stone"), 8);
    assert_eq!(m.steps.len(), 16);
    assert_eq!(kinds(&mut m), [Step::Put, Step::Told]);
    assert_eq!(run(&mut m, &d, "clone 0 64 0 1 65 1 5 64 0"), 8);
    assert_eq!(m.steps.last(), Some(&(Step::Told, [5, 64, 0])));
    assert_eq!(kinds(&mut m), [Step::Put, Step::Told]);
    assert_eq!(run(&mut m, &d, "fill 0 64 0 1 65 1 dirt strict"), 8);
    assert_eq!(kinds(&mut m), [Step::Put]);
    assert_eq!(run(&mut m, &d, "setblock 0 64 0 stone strict"), 1);
    assert_eq!(kinds(&mut m), [Step::Put]);
    assert_eq!(run(&mut m, &d, "setblock 0 64 0 dirt destroy"), 1);
    assert_eq!(kinds(&mut m), [Step::Broke, Step::Put, Step::Told]);
}
