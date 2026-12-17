use magnetite_command::lang::render;
use magnetite_command::server::TitleKind;
use magnetite_command::*;
use magnetite_text::Component;
use uuid::Uuid;

struct M {
    players: Vec<Target>,
    out: Vec<String>,
    world: WorldState,
    lists: Lists,
}

impl M {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("magnetite-exec-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = |id: i32, name: &str, pos: [f64; 3]| Target {
            id,
            uuid: magnetite_command::args::offline_uuid(name),
            name: name.into(),
            kind: "minecraft:player".into(),
            pos,
            rot: [0.0; 2],
            game_mode: Some(GameMode::Survival),
        };
        M {
            players: vec![
                p(1, "Steve", [0.5, 64.0, 0.5]),
                p(2, "Alex", [10.5, 64.0, 0.5]),
            ],
            out: Vec::new(),
            world: WorldState::default(),
            lists: Lists::load(&dir, false, 4),
        }
    }
}

impl Server for M {
    fn players(&self) -> Vec<Target> {
        self.players.clone()
    }
    fn entities(&self) -> Vec<Target> {
        self.players.clone()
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
    fn set_block(&mut self, _: [i32; 3], _: u32) -> bool {
        true
    }
    fn block(&self, _: [i32; 3]) -> Option<u32> {
        Some(0)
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
}

fn console() -> Source {
    Source::console()
}

fn run(m: &mut M, d: &Dispatcher, line: &str) -> i32 {
    d.execute(m, &console(), line)
}

#[test]
fn execute_chain_with_scoreboard() {
    let d = Dispatcher::new();
    let mut m = M::new();
    run(&mut m, &d, "scoreboard objectives add kills dummy");
    run(&mut m, &d, "scoreboard players set Steve kills 3");
    run(
        &mut m,
        &d,
        "execute as @a at @s run scoreboard players add @s kills 1",
    );
    assert_eq!(m.cmd().scoreboard.value("Steve", "kills"), 4);
    assert_eq!(m.cmd().scoreboard.value("Alex", "kills"), 1);
    run(
        &mut m,
        &d,
        "execute store result score Steve kills run scoreboard players get Alex kills",
    );
    assert_eq!(m.cmd().scoreboard.value("Steve", "kills"), 1);
    run(
        &mut m,
        &d,
        "execute if score Steve kills matches 1 run scoreboard players set done kills 7",
    );
    assert_eq!(m.cmd().scoreboard.value("done", "kills"), 7);
    run(
        &mut m,
        &d,
        "execute unless score Steve kills matches 1 run scoreboard players set bad kills 7",
    );
    assert_eq!(m.cmd().scoreboard.value("bad", "kills"), 0);
    run(
        &mut m,
        &d,
        "execute positioned 5 6 7 align xyz run scoreboard players set pos kills 1",
    );
    assert_eq!(m.cmd().scoreboard.value("pos", "kills"), 1);
}

#[test]
fn store_success_and_data_storage() {
    let d = Dispatcher::new();
    let mut m = M::new();
    run(&mut m, &d, "data merge storage test:a {n:5,l:[1,2]}");
    run(&mut m, &d, "data modify storage test:a l append value 3");
    run(
        &mut m,
        &d,
        "execute store result storage test:a len int 1 run data get storage test:a l",
    );
    let c = m.cmd().storage_get("test:a");
    assert_eq!(c.get("len"), Some(&magnetite_nbt::Tag::Int(3)));
    run(&mut m, &d, "data remove storage test:a n");
    assert!(m.cmd().storage_get("test:a").get("n").is_none());
    let r = run(&mut m, &d, "execute if data storage test:a l[1]");
    assert_eq!(r, 1);
}

#[test]
fn gamerule_and_tick_and_border() {
    let d = Dispatcher::new();
    let mut m = M::new();
    run(&mut m, &d, "gamerule keep_inventory true");
    assert!(
        m.cmd()
            .rules
            .bool(magnetite_command::rules::id::KEEP_INVENTORY)
    );
    m.out.clear();
    run(&mut m, &d, "gamerule keep_inventory true");
    assert!(m.out.iter().any(|l| l.contains("keep_inventory")));
    run(&mut m, &d, "tick rate 100");
    assert_eq!(m.cmd().tick.rate, 100.0);
    run(&mut m, &d, "tick freeze");
    assert!(m.cmd().tick.frozen);
    run(&mut m, &d, "worldborder set 100");
    assert_eq!(m.cmd().border.size(), 100.0);
    assert!(!m.cmd_mut().drain_outbox().all.is_empty());
    run(&mut m, &d, "worldborder set 200 10");
    assert_eq!(m.cmd().border.lerp_target(), 200.0);
}

#[test]
fn functions_run_with_return_and_macros() {
    let d = Dispatcher::new();
    let mut m = M::new();
    let pack = magnetite_command::datapack::Pack {
        id: "file/t".into(),
        description: String::new(),
        files: [
            (
                "t/function/a.mcfunction".to_owned(),
                b"scoreboard players set a x 1\nreturn 5\nscoreboard players set a x 2".to_vec(),
            ),
            (
                "t/function/m.mcfunction".to_owned(),
                b"$scoreboard players set m x $(v)".to_vec(),
            ),
            (
                "t/function/b.mcfunction".to_owned(),
                b"function t:b".to_vec(),
            ),
        ]
        .into_iter()
        .collect(),
        ..magnetite_command::datapack::Pack::default()
    };
    m.cmd_mut().library = magnetite_command::function::FunctionLibrary::from_packs(&[pack]);
    run(&mut m, &d, "scoreboard objectives add x dummy");
    run(
        &mut m,
        &d,
        "execute store result score r x run function t:a",
    );
    assert_eq!(m.cmd().scoreboard.value("a", "x"), 1);
    assert_eq!(m.cmd().scoreboard.value("r", "x"), 5);
    run(&mut m, &d, "function t:m {v:9}");
    assert_eq!(m.cmd().scoreboard.value("m", "x"), 9);
    // Infinite recursion stops at the command limit.
    run(&mut m, &d, "gamerule max_command_sequence_length 100");
    run(&mut m, &d, "function t:b");
}

#[test]
fn teams_and_selectors() {
    let d = Dispatcher::new();
    let mut m = M::new();
    run(&mut m, &d, "team add red");
    run(&mut m, &d, "team join red Steve");
    run(&mut m, &d, "tag Alex add vip");
    run(&mut m, &d, "scoreboard objectives add s dummy");
    run(
        &mut m,
        &d,
        "execute as @a[team=red] run scoreboard players set @s s 1",
    );
    run(
        &mut m,
        &d,
        "execute as @a[tag=vip] run scoreboard players set @s s 2",
    );
    assert_eq!(m.cmd().scoreboard.value("Steve", "s"), 1);
    assert_eq!(m.cmd().scoreboard.value("Alex", "s"), 2);
    assert!(!m.cmd_mut().scoreboard.out.all.is_empty());
}

#[test]
fn locate_takes_data_pack_biomes() {
    let d = Dispatcher::new();
    let mut m = M::new();
    run(&mut m, &d, "locate biome exec_test:glade");
    let before = m.out.join(
        "
",
    );
    magnetite_data::biomes::add("exec_test:glade", serde_json::Value::Null, Vec::new());
    m.out.clear();
    run(&mut m, &d, "locate biome exec_test:glade");
    let after = m.out.join(
        "
",
    );
    assert!(!before.contains("Could not find a biome"), "{before}");
    assert!(after.contains("Could not find a biome"), "{after}");
}
