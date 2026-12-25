use magnetite_command::lang::render;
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
