// Server side completion checked against what the vanilla providers and argument types answer.

use magnetite_command::lang::render;
use magnetite_command::server::TitleKind;
use magnetite_command::*;
use magnetite_text::Component;
use uuid::Uuid;

struct Mock {
    players: Vec<Target>,
    out: Vec<String>,
    world: WorldState,
    lists: Lists,
    dir: std::path::PathBuf,
}

impl Mock {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("magnetite-complete-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = |id: i32, name: &str| Target {
            id,
            uuid: magnetite_command::args::offline_uuid(name),
            name: name.into(),
            kind: "minecraft:player".into(),
            pos: [0.5, 64.0, 0.5],
            rot: [0.0, 0.0],
            game_mode: Some(GameMode::Survival),
        };
        Mock {
            players: vec![p(1, "Steve"), p(2, "Alex")],
            out: Vec::new(),
            world: WorldState::default(),
            lists: Lists::load(&dir, false, 4),
            dir,
        }
    }

    fn player(&self, id: i32, level: u8) -> Source {
        let p = self.players.iter().find(|p| p.id == id).unwrap();
        Source {
            player: Some(id),
            name: p.name.clone(),
            uuid: Some(p.uuid),
            level,
            selectors: false,
            pos: p.pos,
            rot: p.rot,
        }
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Server for Mock {
    fn players(&self) -> Vec<Target> {
        self.players.clone()
    }
    fn entities(&self) -> Vec<Target> {
        self.players.clone()
    }
    fn tell(&mut self, _: i32, msg: Component) {
        self.out.push(render(&msg));
    }
    fn console(&mut self, line: String) {
        self.out.push(line);
    }
    fn kick(&mut self, _: i32, _: Component, _: &str) {}
    fn set_game_mode(&mut self, player: i32, mode: GameMode) -> ModeChange {
        if let Some(p) = self.players.iter_mut().find(|p| p.id == player) {
            p.game_mode = Some(mode);
        }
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
    fn world_ref(&self) -> &WorldState {
        &self.world
    }
    fn world(&mut self) -> &mut WorldState {
        &mut self.world
    }
    fn lists(&mut self) -> magnetite_command::ListsGuard<'_> {
        Box::new(&mut self.lists)
    }
    fn tps(&self) -> TpsReport {
        TpsReport::default()
    }
    fn world_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.dir.clone())
    }
    fn attribute_modifiers(&mut self, id: i32, attribute: &str) -> Vec<String> {
        if id == 1 && attribute == "minecraft:max_health" {
            vec!["minecraft:boost".into(), "plugin:extra".into()]
        } else {
            Vec::new()
        }
    }
}

fn run(d: &Dispatcher, m: &mut Mock, src: &Source, line: &str) -> (usize, usize, Vec<String>) {
    let s = d.suggest(m, src, line);
    (s.start, s.length, s.list)
}

fn list(d: &Dispatcher, m: &mut Mock, src: &Source, line: &str) -> Vec<String> {
    run(d, m, src, line).2
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn level_trees_match_vanilla_packets() {
    let d = Dispatcher::with_ping(false);
    for level in 0..=4u8 {
        let mut t = d.tree(level).clone();
        // Magnetite adds tps, memory and the debug environmentattribute to the vanilla tree.
        t.remove("tps");
        t.remove("memory");
        t.remove("environmentattribute");
        assert_eq!(
            t.packet(),
            Tree::vanilla(level).packet(),
            "level {level} differs from the vanilla tree"
        );
    }
}

#[test]
fn plugin_nodes_go_to_the_hook_with_offsets() {
    let d = Dispatcher::new();
    let mut m = Mock::new("plugins");
    let c = Source::console();
    let tree = d.merged(d.tree(4), &["myplug".to_string()], None);
    let mut calls = Vec::new();
    let found = d.complete(
        &mut m,
        &c,
        &tree,
        "/execute run myplug a b",
        &mut |line, label| {
            calls.push(label);
            let cut = line.rfind(' ').unwrap() + 1;
            Some(vec![magnetite_command::complete::Suggestion {
                start: cut,
                end: line.len(),
                text: "bee".into(),
                tooltip: None,
            }])
        },
    );
    assert_eq!(calls, vec![13]);
    assert_eq!((found.start, found.end), (22, 23));
    assert_eq!(found.list[0].text, "bee");
}

#[test]
fn namespaced_aliases_resolve_and_follow_permissions() {
    let d = Dispatcher::with_options(true, true, true);
    let mut m = Mock::new("namespaced");
    let c = Source::console();
    let names = d.tree(4).names();
    assert!(names.contains(&"minecraft:gamemode"));
    assert!(names.contains(&"minecraft:tp"));
    assert!(names.contains(&"spigot:tps"));
    assert!(!d.tree(0).names().contains(&"minecraft:gamemode"));
    let r = d.execute(&mut m, &c, "minecraft:gamemode creative Steve");
    assert_eq!(r, 1, "{:?}", m.out);
    assert_eq!(m.players[0].game_mode, Some(GameMode::Creative));
    // The alias redirects to the flattened target.
    assert_eq!(list(&d, &mut m, &c, "/minecraft:tp Ste"), strs(&["Steve"]));
    let alex = m.player(2, 0);
    assert_eq!(d.execute(&mut m, &alex, "gamemode creative"), 0);
    // A permission plugin grants gamemode.
    let granted = d.root_set(["gamemode", "minecraft:gamemode", "help", "list"]);
    let tree = d.player_tree(0, Some(&granted));
    assert!(tree.names().contains(&"gamemode"));
    assert!(!tree.names().contains(&"me"));
    let r = d.execute_in(&mut m, &alex, "gamemode adventure", &tree);
    assert_eq!(r, 1, "{:?}", m.out);
    assert_eq!(m.players[1].game_mode, Some(GameMode::Adventure));
    assert_eq!(d.execute_in(&mut m, &alex, "time set day", &tree), 0);
    let perms: Vec<_> = d
        .roots()
        .iter()
        .filter(|r| r.label == "tp" || r.label == "minecraft:tp" || r.label == "tps")
        .map(|r| (r.label.as_str(), r.permission.as_str(), r.gate))
        .collect();
    assert_eq!(
        perms,
        vec![
            ("tp", "minecraft.command.teleport", Gate::Vanilla(2)),
            ("tps", "bukkit.command.tps", Gate::Permission),
            (
                "minecraft:tp",
                "minecraft.command.teleport",
                Gate::Vanilla(2)
            ),
        ]
    );
}
