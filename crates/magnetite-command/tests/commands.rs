use magnetite_command::lang::render;
use magnetite_command::server::TitleKind;
use magnetite_command::walk::walk;
use magnetite_command::*;
use magnetite_text::Component;
use uuid::Uuid;

struct Mock {
    players: Vec<Target>,
    others: Vec<Target>,
    out: Vec<(Option<i32>, String)>,
    kicked: Vec<i32>,
    world: WorldState,
    lists: Lists,
    stopped: bool,
    blocks: std::collections::HashMap<[i32; 3], u32>,
    dir: std::path::PathBuf,
}

impl Mock {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("magnetite-cmd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = |id: i32, name: &str, pos: [f64; 3]| Target {
            id,
            uuid: magnetite_command::args::offline_uuid(name),
            name: name.into(),
            kind: "minecraft:player".into(),
            pos,
            rot: [0.0, 0.0],
            game_mode: Some(GameMode::Survival),
        };
        Mock {
            players: vec![
                p(1, "Steve", [0.5, 64.0, 0.5]),
                p(2, "Alex", [10.5, 64.0, 0.5]),
            ],
            others: vec![Target {
                id: 3,
                uuid: Uuid::nil(),
                name: "Cow".into(),
                kind: "minecraft:cow".into(),
                pos: [3.0, 64.0, 3.0],
                rot: [0.0; 2],
                game_mode: None,
            }],
            out: Vec::new(),
            kicked: Vec::new(),
            world: WorldState::default(),
            lists: Lists::load(&dir, false, 4),
            stopped: false,
            blocks: Default::default(),
            dir,
        }
    }

    fn source(&self, id: i32) -> Source {
        let p = self.players.iter().find(|p| p.id == id).unwrap();
        Source {
            player: Some(id),
            name: p.name.clone(),
            uuid: Some(p.uuid),
            level: self.lists.level(p.uuid),
            selectors: false,
            pos: p.pos,
            rot: p.rot,
        }
    }

    fn lines(&self, to: Option<i32>) -> Vec<String> {
        self.out
            .iter()
            .filter(|(t, _)| *t == to)
            .map(|(_, l)| l.clone())
            .collect()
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
        self.players.iter().chain(&self.others).cloned().collect()
    }
    fn tell(&mut self, player: i32, msg: Component) {
        self.out.push((Some(player), render(&msg)));
    }
    fn console(&mut self, line: String) {
        self.out.push((None, line));
    }
    fn kick(&mut self, player: i32, _reason: Component, _: &str) {
        self.kicked.push(player);
    }
    fn ping(&self, player: i32) -> Option<i32> {
        Some(40 + player)
    }
    fn set_game_mode(&mut self, player: i32, mode: GameMode) -> ModeChange {
        self.players
            .iter_mut()
            .find(|p| p.id == player)
            .unwrap()
            .game_mode = Some(mode);
        ModeChange::Done
    }
    fn teleport(&mut self, id: i32, pos: [f64; 3], rot: Option<[f32; 2]>) {
        if let Some(p) = self.players.iter_mut().find(|p| p.id == id) {
            p.pos = pos;
            if let Some(r) = rot {
                p.rot = r;
            }
        }
    }
    fn summon(
        &mut self,
        kind: &str,
        pos: [f64; 3],
    ) -> Result<Target, magnetite_command::dispatch::CommandError> {
        let t = Target {
            id: 100,
            uuid: Uuid::nil(),
            name: kind.into(),
            kind: kind.into(),
            pos,
            rot: [0.0; 2],
            game_mode: None,
        };
        self.others.push(t.clone());
        Ok(t)
    }
    fn kill(&mut self, id: i32) {
        self.others.retain(|o| o.id != id);
    }
    fn set_block(&mut self, pos: [i32; 3], state: u32) -> bool {
        self.blocks.insert(pos, state).unwrap_or(0) != state
    }
    fn block(&self, pos: [i32; 3]) -> Option<u32> {
        Some(*self.blocks.get(&pos).unwrap_or(&0))
    }
    fn set_spawn(&mut self, _: i32, _: [i32; 3], _: [f32; 2]) {}
    fn transfer(&mut self, _: i32, _: &str, _: i32) {}
    fn title(&mut self, _: i32, _: TitleKind) {}
    fn stop(&mut self) {
        self.stopped = true;
    }
    fn save(&mut self, _: bool) -> bool {
        true
    }
    fn max_players(&self) -> usize {
        20
    }
    fn online_mode(&self) -> bool {
        false
    }
    fn ip(&self, player: i32) -> Option<String> {
        Some(format!("10.0.0.{player}"))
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
        TpsReport {
            tps: [20.0, 19.98, 19.7],
            mspt: [3.2, 1.1, 9.8],
            percentiles: [3.0, 6.0, 9.0],
            workers: 8,
            workers_busy: 6,
            tiles: 12,
            hot_tiles: vec![([0, 0], 0.8), ([1, -1], 0.4)],
            phases: [0.1, 0.0, 1.2, 0.3, 0.8, 0.0, 0.2, 0.6],
            players: 2,
            entities: 41,
            chunks: 625,
            plugin_ms: 0.21,
            plugins: true,
            uptime: 3725,
        }
    }
    fn environment_attribute(
        &self,
        id: &str,
        pos: [f64; 3],
    ) -> Option<magnetite_command::server::AttributeLayers> {
        use magnetite_command::server::{AttributeLayer, AttributeLayers};
        let layer = |index, kind: &str, modifier: Option<&str>, value: &str| AttributeLayer {
            index,
            kind: kind.into(),
            modifier: modifier.map(str::to_owned),
            value: value.into(),
            disabled: false,
        };
        Some(AttributeLayers {
            value: format!("{id} at {} {} {}", pos[0], pos[1], pos[2]),
            layers: vec![
                layer(None, "Base value", None, "15.0000"),
                layer(Some(0), "Timeline", Some("multiply(0.2667)"), "4.0000"),
            ],
        })
    }
}

#[test]
fn vanilla_tree_has_all_dedicated_commands() {
    let names = Tree::vanilla(4).names();
    assert_eq!(names.len(), 92);
    for n in [
        "gamemode",
        "tp",
        "whitelist",
        "stop",
        "ban-ip",
        "execute",
        "time",
        "version",
    ] {
        assert!(names.contains(&n), "{n}");
    }
    let player = Tree::vanilla(0).names();
    assert!(player.contains(&"msg") && player.contains(&"help") && !player.contains(&"gamemode"));
    let d = Dispatcher::new();
    assert!(d.tree(2).names().contains(&"tps") && !d.tree(0).names().contains(&"tps"));
}

#[test]
fn walk_picks_the_vanilla_branch() {
    let t = Tree::vanilla(4);
    let w = walk(t, "tp Steve Alex");
    assert!(w.consumed && w.executable);
    assert_eq!(w.command(t), Some("teleport"));
    assert_eq!(w.arg(t, "tp Steve Alex", "targets"), Some("Steve"));
    assert_eq!(w.arg(t, "tp Steve Alex", "destination"), Some("Alex"));
    let line = "tp @a ~ ~10 ~";
    let w = walk(t, line);
    assert!(w.executable && w.consumed);
    assert_eq!(w.arg(t, line, "location"), Some("~ ~10 ~"));
    let w = walk(t, "gamemode bogus");
    assert!(!w.consumed);
    let w = walk(t, "give");
    assert!(w.consumed && !w.executable);
    let line = "execute as @a run say hi";
    assert!(walk(t, line).executable);
}

#[test]
fn players_without_op_cannot_use_admin_commands() {
    let d = Dispatcher::new();
    let mut m = Mock::new("noop");
    let src = m.source(1);
    d.execute(&mut m, &src, "gamemode creative");
    let lines = m.lines(Some(1));
    assert_eq!(
        lines[0],
        "Unknown or incomplete command. See below for error"
    );
    assert_eq!(lines[1], "gamemode creative<--[HERE]");
    assert_eq!(m.players[0].game_mode, Some(GameMode::Survival));
}

#[test]
fn console_ops_a_player_who_then_changes_game_mode() {
    let d = Dispatcher::new();
    let mut m = Mock::new("op");
    d.execute(&mut m, &Source::console(), "op Steve");
    assert_eq!(m.lines(None), ["Made Steve a server operator"]);
    assert!(
        std::fs::read_to_string(m.dir.join("ops.json"))
            .unwrap()
            .contains("Steve")
    );
    let src = m.source(1);
    assert_eq!(src.level, 4);
    d.execute(&mut m, &src, "gamemode creative");
    assert_eq!(m.players[0].game_mode, Some(GameMode::Creative));
    assert_eq!(
        m.lines(Some(1)),
        [
            "[Server: Made Steve a server operator]",
            "Set own game mode to Creative Mode"
        ]
    );
    assert!(
        m.lines(None)
            .contains(&"[Steve: Set own game mode to Creative Mode]".to_string())
    );
    d.execute(&mut m, &src, "gamemode adventure Alex");
    assert_eq!(
        m.lines(Some(2)),
        ["Your game mode has been updated to Adventure Mode"]
    );
    d.execute(&mut m, &Source::console(), "op Steve");
    assert_eq!(
        m.lines(None).last().unwrap(),
        "Nothing changed. The player is already an operator"
    );
}

#[test]
fn list_teleport_and_kill() {
    let d = Dispatcher::new();
    let mut m = Mock::new("tp");
    let console = Source::console();
    d.execute(&mut m, &console, "list");
    assert_eq!(
        m.lines(None)[0],
        "There are 2 of a max of 20 players online: Steve, Alex"
    );
    d.execute(&mut m, &console, "tp Steve 100 70 -20");
    assert_eq!(m.players[0].pos, [100.5, 70.0, -19.5]);
    assert_eq!(
        m.lines(None)[1],
        "Teleported Steve to 100.500000, 70.000000, -19.500000"
    );
    d.execute(&mut m, &console, "tp Alex Steve");
    assert_eq!(m.players[1].pos, [100.5, 70.0, -19.5]);
    d.execute(&mut m, &console, "kill @e[type=cow]");
    assert!(m.others.is_empty());
    assert_eq!(m.lines(None).last().unwrap(), "Killed Cow");
    d.execute(&mut m, &console, "summon minecraft:pig 1 2 3");
    assert_eq!(m.others[0].pos, [1.5, 2.0, 3.5]);
}

#[test]
fn bans_whitelist_and_messages() {
    let d = Dispatcher::new();
    let mut m = Mock::new("ban");
    let console = Source::console();
    d.execute(&mut m, &console, "ban Alex griefing");
    assert_eq!(m.kicked, [2]);
    assert_eq!(m.lines(None)[0], "Banned Alex: griefing");
    d.execute(&mut m, &console, "banlist");
    assert_eq!(m.lines(None)[2], "Alex was banned by Server: griefing");
    d.execute(&mut m, &console, "pardon Alex");
    assert_eq!(m.lines(None)[3], "Unbanned Alex");
    d.execute(&mut m, &console, "whitelist add Steve");
    d.execute(&mut m, &console, "whitelist list");
    assert_eq!(m.lines(None)[5], "There are 1 whitelisted player(s): Steve");
    let src = m.source(1);
    d.execute(&mut m, &src, "msg Alex hello there");
    assert_eq!(m.lines(Some(2)), ["Steve whispers to you: hello there"]);
    assert_eq!(m.lines(Some(1)), ["You whisper to Alex: hello there"]);
}

#[test]
fn time_weather_and_difficulty() {
    let d = Dispatcher::new();
    let mut m = Mock::new("time");
    let console = Source::console();
    d.execute(&mut m, &console, "time set 1000");
    assert_eq!(m.world.day_time(), 1000);
    d.execute(&mut m, &console, "time set minecraft:night");
    assert_eq!(m.world.day_time(), 13000);
    d.execute(&mut m, &console, "time add 1d");
    assert_eq!(m.world.day_time(), 37000);
    d.execute(&mut m, &console, "time query minecraft:day");
    assert_eq!(
        m.lines(None).last().unwrap(),
        "Timeline minecraft:day is at 13000 tick(s)"
    );
    d.execute(&mut m, &console, "weather thunder 10s");
    let w = m.world.weather;
    assert_eq!(
        (
            w.clear_time,
            w.rain_time,
            w.thunder_time,
            w.raining,
            w.thundering
        ),
        (0, 200, 200, true, true)
    );
    d.execute(&mut m, &console, "weather clear 30s");
    let w = m.world.weather;
    assert_eq!(
        (
            w.clear_time,
            w.rain_time,
            w.thunder_time,
            w.raining,
            w.thundering
        ),
        (600, 0, 0, false, false)
    );
    // The sky only follows the flags over the next ticks.
    assert_eq!(w.shown(), Weather::Clear);
    d.execute(&mut m, &console, "difficulty hard");
    assert_eq!(m.world.difficulty, Difficulty::Hard);
    assert_eq!(
        m.lines(None).last().unwrap(),
        "The difficulty has been set to Hard"
    );
}

#[test]
fn setblock_and_fill() {
    let d = Dispatcher::new();
    let mut m = Mock::new("fill");
    let console = Source::console();
    d.execute(&mut m, &console, "setblock 1 2 3 minecraft:oak_log[axis=x]");
    let log = magnetite_data::blocks::by_name("oak_log")
        .unwrap()
        .state_with(&[("axis", "x")])
        .unwrap();
    assert_eq!(m.blocks[&[1, 2, 3]], log);
    d.execute(&mut m, &console, "fill 0 0 0 2 2 2 stone hollow");
    let stone = magnetite_data::blocks::default_state("stone").unwrap();
    assert_eq!(m.blocks[&[0, 0, 0]], stone);
    assert_eq!(
        m.lines(None).last().unwrap(),
        "Successfully filled 26 block(s)"
    );
}

#[test]
fn server_suggestions() {
    let d = Dispatcher::new();
    let mut m = Mock::new("suggest");
    let console = Source::console();
    let s = d.suggest(&mut m, &console, "/op St");
    assert_eq!(
        (s.start, s.length, s.list.clone()),
        (4, 2, vec!["Steve".to_string()])
    );
    let s = d.suggest(&mut m, &console, "/time set ");
    assert!(s.list.contains(&"minecraft:noon".to_string()));
    let s = d.suggest(&mut m, &console, "/time set no");
    assert_eq!(s.list, ["minecraft:noon"]);
}

#[test]
fn tps_report_renders() {
    let d = Dispatcher::new();
    let mut m = Mock::new("tps");
    d.execute(&mut m, &Source::console(), "tps");
    let out = m.lines(None).join("\n");
    assert!(out.contains("Magnetite  ▪  up "));
    assert!(!out.contains("server health"));
    assert!(out.contains("8 workers"));
}

#[test]
fn ping_shows_own_and_other_latency() {
    let d = Dispatcher::new();
    assert!(d.tree(0).names().contains(&"ping"));
    assert!(
        !Dispatcher::with_ping(false)
            .tree(4)
            .names()
            .contains(&"ping")
    );
    let mut m = Mock::new("ping");
    let steve = m.source(1);
    d.execute(&mut m, &steve, "ping");
    d.execute(&mut m, &steve, "ping Alex");
    assert_eq!(
        m.lines(Some(1)),
        ["Your ping is 41 ms", "Alex's ping is 42 ms"]
    );
    d.execute(&mut m, &Source::console(), "ping Steve");
    assert_eq!(m.lines(None), ["Steve's ping is 41 ms"]);
}

#[test]
fn environment_attribute_lists_layers_for_game_masters() {
    let d = Dispatcher::new();
    assert!(d.tree(2).names().contains(&"environmentattribute"));
    assert!(!d.tree(1).names().contains(&"environmentattribute"));
    let mut m = Mock::new("envattr");
    let console = Source::console();
    d.execute(
        &mut m,
        &console,
        "environmentattribute visual/sky_color get 1 2 3.5",
    );
    assert_eq!(
        m.lines(None),
        [
            "minecraft:visual/sky_color = minecraft:visual/sky_color at 1.5 2 3.5",
            "  Base value -> 15.0000",
            "  0. Timeline multiply(0.2667) -> 4.0000",
        ]
    );
    let src = m.source(1);
    d.execute(
        &mut m,
        &src,
        "environmentattribute minecraft:gameplay/sky_light_level get",
    );
    assert_eq!(
        m.lines(Some(1))[0],
        "Unknown or incomplete command. See below for error"
    );
    d.execute(
        &mut m,
        &console,
        "environmentattribute minecraft:visual/nope get",
    );
    assert_eq!(
        m.lines(None).iter().rev().nth(1).unwrap(),
        "Can't find element 'minecraft:visual/nope' of type 'minecraft:environment_attribute'"
    );
    d.execute(&mut m, &console, "op Steve");
    let src = m.source(1);
    d.execute(
        &mut m,
        &src,
        "environmentattribute minecraft:gameplay/sky_light_level get",
    );
    assert_eq!(
        m.lines(Some(1)).last().unwrap(),
        "  0. Timeline multiply(0.2667) -> 4.0000"
    );
    assert!(
        m.lines(Some(1))
            .iter()
            .any(|l| l == "minecraft:gameplay/sky_light_level = minecraft:gameplay/sky_light_level at 0.5 64 0.5")
    );
}

#[test]
fn texts_of_commands_fill_in_their_parts() {
    let d = Dispatcher::new();
    let mut m = Mock::new("texts");
    let con = Source::console();
    d.execute(&mut m, &con, "scoreboard objectives add kills dummy");
    d.execute(&mut m, &con, "scoreboard players set Steve kills 4");
    d.execute(&mut m, &con, "scoreboard players set Alex kills 9");
    m.out.clear();
    let line = "tellraw @a [{selector:\"@a\"},\" \",{score:{name:\"*\",objective:\"kills\"}}]";
    assert_eq!(d.execute(&mut m, &con, line), 2);
    assert_eq!(m.lines(Some(1)), ["Steve, Alex 4"]);
    assert_eq!(m.lines(Some(2)), ["Steve, Alex 9"]);
    let line = "bossbar add test:bar {score:{name:\"Alex\",objective:\"kills\"}}";
    d.execute(&mut m, &con, line);
    let bar = m.cmd().bossbars.get("test:bar").unwrap();
    assert_eq!(render(&bar.name), "9");
}

#[test]
fn feedback_goes_to_who_ran_the_command() {
    let d = Dispatcher::new();
    let mut m = Mock::new("receiver");
    let con = Source::console();
    d.execute(&mut m, &con, "op Steve");
    d.execute(&mut m, &con, "op Alex");
    m.out.clear();
    let steve = m.source(1);
    d.execute(&mut m, &steve, "execute as Alex run time set 100");
    assert_eq!(m.lines(Some(1)).len(), 1);
    assert!(!m.lines(Some(1))[0].starts_with('['));
    assert!(m.lines(Some(2))[0].starts_with("[Alex: "));
    m.out.clear();
    d.execute(
        &mut m,
        &steve,
        "execute as Alex run data get storage a:b nope",
    );
    assert_eq!((m.lines(Some(1)).len(), m.lines(Some(2)).len()), (0, 0));
    m.out.clear();
    d.execute(&mut m, &con, "execute as Steve run time set 200");
    assert_eq!(m.lines(None).len(), 1);
    assert!(m.lines(Some(1))[0].starts_with("[Steve: "));
}

#[test]
fn score_holders_take_the_name_of_the_player() {
    let d = Dispatcher::new();
    let mut m = Mock::new("holders");
    let con = Source::console();
    d.execute(&mut m, &con, "scoreboard objectives add kills dummy");
    d.execute(&mut m, &con, "scoreboard players set sTEVE kills 4");
    d.execute(&mut m, &con, "scoreboard players set #steve kills 5");
    let board = &m.cmd().scoreboard;
    assert_eq!(board.value("Steve", "kills"), 4);
    assert!(board.get("sTEVE", "kills").is_none());
    assert_eq!(board.value("#steve", "kills"), 5);
    d.execute(&mut m, &con, "scoreboard players reset *");
    assert_eq!(d.execute(&mut m, &con, "scoreboard players reset *"), 0);
    assert_eq!(
        m.lines(None).last().unwrap(),
        "No relevant score holders could be found"
    );
}

#[test]
fn data_modify_stores_computed_numbers() {
    let d = Dispatcher::new();
    let mut m = Mock::new("computed");
    let con = Source::console();
    d.execute(&mut m, &con, "scoreboard objectives add kills dummy");
    d.execute(&mut m, &con, "scoreboard players set Alex kills 9");
    let mut put = |line: &str| {
        let line = format!("data modify storage a:b {line}");
        d.execute(&mut m, &con, &line);
        let data = m.cmd().storage_get("a:b");
        magnetite_nbt::Tag::Compound(data).to_string()
    };
    let sum = "n set compute default integer {type:\"add\",inputs:[2,3]}";
    assert_eq!(put(sum), "{n:5}");
    let half = "n set compute default float {type:\"div\",left:1,right:2}";
    assert_eq!(put(half), "{n:0.5f}");
    let zero = "n set compute default integer {type:\"div\",left:1,right:0}";
    assert_eq!(put(zero), "{n:0}");
    let target = "n set compute entity Alex integer \
                  {type:\"score\",target:\"target_entity\",score:\"kills\"}";
    assert_eq!(put(target), "{n:9}");
    let list = "l append compute block 0 0 0 integer {type:\"constant\",value:4}";
    assert_eq!(put(list), "{n:9,l:[4]}");
}

#[test]
fn a_server_without_a_jvm_answers_plugins_and_restart() {
    let mut m = Mock::new("no-jvm");
    let c = Source::console();
    Dispatcher::with_options(true, false, true).execute(&mut m, &c, "restart");
    assert!(!m.stopped);
    let d = Dispatcher::with_options(true, false, false);
    m.out.clear();
    d.execute(&mut m, &c, "plugins");
    assert!(m.lines(None)[0].starts_with("No Bukkit or Paper plugins are loaded"));
    d.execute(&mut m, &c, "restart");
    assert!(m.stopped);
}

#[test]
fn short_names_run_the_full_command_without_a_jvm() {
    let mut m = Mock::new("short-names");
    let c = Source::console();
    let d = Dispatcher::with_options(true, true, false);
    let mut answer = |line: &str| {
        m.out.clear();
        d.execute(&mut m, &c, line);
        m.lines(None)
    };
    for (short, full) in [
        ("ver", "version"),
        ("about", "version"),
        ("pl", "plugins"),
        ("?", "help"),
    ] {
        let expected = answer(full);
        assert!(!expected.is_empty(), "{full}");
        assert_eq!(answer(short), expected, "{short}");
        assert_eq!(answer(&format!("bukkit:{short}")), expected, "{short}");
        for level in 0..=4 {
            let tree = d.player_tree(level, None);
            let has = |label: &str| tree.literal(tree.root, label).is_some();
            assert_eq!(has(short), has(full), "{short} at level {level}");
        }
    }
}

#[test]
fn stop_and_restart_need_the_same_level() {
    let d = Dispatcher::with_options(true, false, false);
    for level in 0..=4 {
        let tree = d.player_tree(level, None);
        let has = |label: &str| tree.literal(tree.root, label).is_some();
        assert_eq!(has("restart"), has("stop"), "level {level}");
        assert_eq!(has("restart"), level == 4);
    }
}
