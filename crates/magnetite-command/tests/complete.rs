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

const VILLAGES: &[&str] = &[
    "minecraft:village_desert",
    "minecraft:village_plains",
    "minecraft:village_savanna",
    "minecraft:village_snowy",
    "minecraft:village_taiga",
];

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
fn structures_with_tags_and_offsets() {
    let d = Dispatcher::new();
    let mut m = Mock::new("structures");
    let c = Source::console();
    let (start, len, all) = run(&d, &mut m, &c, "/locate structure ");
    assert_eq!((start, len), (18, 0));
    assert!(all.contains(&"minecraft:ancient_city".to_string()));
    assert!(all.contains(&"#minecraft:village".to_string()));
    assert!(all.contains(&"#minecraft:mineshaft".to_string()));
    assert_eq!(
        run(&d, &mut m, &c, "/locate structure vil"),
        (18, 3, strs(VILLAGES))
    );
    // matchesSubStr also matches after an underscore.
    assert!(
        list(&d, &mut m, &c, "/locate structure plains")
            .contains(&"minecraft:village_plains".into())
    );
    assert_eq!(
        list(&d, &mut m, &c, "/locate structure minecraft:vil"),
        strs(VILLAGES)
    );
    let tags = list(&d, &mut m, &c, "/locate structure #");
    assert!(tags.iter().all(|t| t.starts_with("#minecraft:")));
    assert!(tags.contains(&"#minecraft:village".to_string()));
    // Nested inside execute run the offsets follow the inner command.
    assert_eq!(
        run(&d, &mut m, &c, "/execute run locate structure vil"),
        (30, 3, strs(VILLAGES))
    );
    assert_eq!(
        run(
            &d,
            &mut m,
            &c,
            "/execute as @a at @s run locate structure vil"
        ),
        (42, 3, strs(VILLAGES))
    );
    assert_eq!(
        list(&d, &mut m, &c, "/place structure minecraft:village_p"),
        strs(&["minecraft:village_plains"])
    );
}

#[test]
fn reloadable_and_worldgen_registries() {
    let d = Dispatcher::new();
    let mut m = Mock::new("registries");
    let c = Source::console();
    let pools = list(&d, &mut m, &c, "/place jigsaw minecraft:village/plains/str");
    assert_eq!(pools, strs(&["minecraft:village/plains/streets"]));
    // What is typed already is never suggested back.
    let oak = list(&d, &mut m, &c, "/place feature minecraft:oak");
    assert!(
        oak.contains(&"minecraft:oak_leaf_litter".into()) && !oak.contains(&"minecraft:oak".into())
    );
    let loot = list(
        &d,
        &mut m,
        &c,
        "/loot give @s loot minecraft:chests/village/village_w",
    );
    assert_eq!(
        loot,
        strs(&["minecraft:chests/village/village_weaponsmith"])
    );
    let adv = list(
        &d,
        &mut m,
        &c,
        "/advancement grant @s only minecraft:story/ro",
    );
    assert_eq!(adv, strs(&["minecraft:story/root"]));
    // Special recipes are not learnable.
    let recipes = list(&d, &mut m, &c, "/recipe give @s minecraft:");
    assert!(recipes.contains(&"minecraft:crafting_table".to_string()));
    assert!(!recipes.contains(&"minecraft:repair_item".to_string()));
    assert!(!recipes.contains(&"minecraft:firework_rocket".to_string()));
    assert!(!recipes.contains(&"minecraft:decorated_pot".to_string()));
    let tmpl = list(&d, &mut m, &c, "/place template minecraft:igloo/");
    assert_eq!(
        tmpl,
        strs(&[
            "minecraft:igloo/bottom",
            "minecraft:igloo/middle",
            "minecraft:igloo/top"
        ])
    );
    // World templates from the generated folder join the list.
    let made = m.dir.join("generated/demo/structure/hut");
    std::fs::create_dir_all(&made).unwrap();
    std::fs::write(made.join("small.nbt"), b"").unwrap();
    assert_eq!(
        list(&d, &mut m, &c, "/place template demo:"),
        strs(&["demo:hut/small"])
    );
    assert_eq!(list(&d, &mut m, &c, "/test run al"), strs(&["always_pass"]));
    let timelines = list(&d, &mut m, &c, "/time query ");
    assert!(timelines.contains(&"minecraft:day".to_string()));
}

#[test]
fn advancement_criteria_with_greedy_offsets() {
    let d = Dispatcher::new();
    let mut m = Mock::new("criteria");
    let c = Source::console();
    let line = "/advancement grant Steve only minecraft:story/root ";
    assert_eq!(
        run(&d, &mut m, &c, line),
        (line.len(), 0, strs(&["crafting_table"]))
    );
    let line = "/advancement grant Steve only minecraft:adventure/kill_a_mob minecraft:zom";
    let (start, _, got) = run(&d, &mut m, &c, line);
    assert_eq!(start, line.len() - "minecraft:zom".len());
    assert!(got.contains(&"minecraft:zombie".to_string()), "{got:?}");
    assert!(got.contains(&"minecraft:zombie_villager".to_string()));
}

#[test]
fn explicit_providers() {
    let d = Dispatcher::new();
    let mut m = Mock::new("providers");
    let c = Source::console();
    {
        let cmd = m.cmd_mut();
        cmd.stopwatches.insert("minecraft:lap".into(), 0);
        cmd.stopwatches.insert("race:total".into(), 0);
        cmd.storage_set("demo:data", Default::default());
        cmd.schedule("demo:tick", 50, false);
        cmd.schedule("#demo:tagged", 60, false);
    }
    assert_eq!(
        list(&d, &mut m, &c, "/stopwatch query "),
        strs(&["minecraft:lap", "race:total"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/execute if stopwatch ra"),
        strs(&["race:total"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/data get storage "),
        strs(&["demo:data"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/execute store result storage d"),
        strs(&["demo:data"])
    );
    // Schedule clear lists scheduled ids.
    assert_eq!(
        list(&d, &mut m, &c, "/schedule clear "),
        strs(&["demo:tick"])
    );
    // Literal siblings join the answer.
    assert_eq!(
        list(&d, &mut m, &c, "/tick sprint "),
        strs(&["1d", "3d", "60s", "stop"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/tick step "),
        strs(&["1s", "1t", "stop"])
    );
    assert_eq!(list(&d, &mut m, &c, "/tick rate "), strs(&["20"]));
    assert_eq!(
        list(
            &d,
            &mut m,
            &c,
            "/attribute Steve minecraft:max_health modifier remove "
        ),
        strs(&["minecraft:boost", "plugin:extra"])
    );
    assert_eq!(
        list(
            &d,
            &mut m,
            &c,
            "/attribute Steve minecraft:max_health modifier value get ex"
        ),
        strs(&["plugin:extra"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/time set no"),
        strs(&["minecraft:noon"])
    );
}

#[test]
fn datapack_names_are_quoted() {
    let d = Dispatcher::new();
    let mut m = Mock::new("packs");
    let c = Source::console();
    {
        let lib = &mut m.cmd_mut().library;
        lib.packs = vec![
            ("vanilla".into(), String::new()),
            ("file/alpha".into(), String::new()),
        ];
        lib.available = vec![
            ("file/alpha".into(), String::new()),
            ("file/beta pack".into(), String::new()),
        ];
    }
    assert_eq!(
        list(&d, &mut m, &c, "/datapack enable "),
        strs(&["\"file/beta pack\""])
    );
    // An open quote does not parse.
    let line = "/datapack enable \"file/be";
    assert_eq!(
        run(&d, &mut m, &c, line),
        (17, 8, strs(&["\"file/beta pack\""]))
    );
    assert_eq!(
        list(&d, &mut m, &c, "/datapack disable "),
        strs(&["\"file/alpha\"", "vanilla"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/datapack enable \"file/beta pack\" after "),
        strs(&["\"file/alpha\"", "vanilla"])
    );
}

#[test]
fn tags_triggers_and_scores() {
    let d = Dispatcher::new();
    let mut m = Mock::new("tags");
    let steve = m.player(1, 4);
    let uuid = m.players[0].uuid;
    {
        let cmd = m.cmd_mut();
        cmd.set_tags(
            uuid,
            ["alpha".to_string(), "beta".to_string()]
                .into_iter()
                .collect(),
        );
    }
    assert_eq!(
        list(&d, &mut m, &steve, "/tag @s remove "),
        strs(&["alpha", "beta"])
    );
    assert_eq!(
        list(&d, &mut m, &steve, "/execute as @a run tag @s remove b"),
        strs(&["beta"])
    );
    let c = Source::console();
    d.execute(&mut m, &c, "scoreboard objectives add t1 trigger");
    d.execute(&mut m, &c, "scoreboard objectives add t2 trigger");
    d.execute(&mut m, &c, "scoreboard objectives add kills dummy");
    d.execute(&mut m, &c, "scoreboard players enable Steve t1");
    // Trigger lists the unlocked trigger objectives of the player.
    assert_eq!(list(&d, &mut m, &steve, "/trigger "), strs(&["t1"]));
    // Enable lists triggers some target still has locked or unset.
    assert_eq!(
        list(&d, &mut m, &c, "/scoreboard players enable Steve "),
        strs(&["t2"])
    );
    let (start, _, sel) = run(&d, &mut m, &c, "/scoreboard players set @");
    assert_eq!(start, 24);
    assert_eq!(sel, strs(&["@a", "@e", "@n", "@p", "@r", "@s"]));
    let keys = list(&d, &mut m, &c, "/scoreboard players set @e[");
    // parseOptions replaces the key or close state at once.
    assert!(!keys.contains(&"]".to_string()) && keys.contains(&"limit=".to_string()));
    assert_eq!(
        list(&d, &mut m, &c, "/scoreboard players set @e[sort=ne"),
        strs(&["nearest"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/scoreboard players get St"),
        strs(&["Steve"])
    );
}

#[test]
fn players_and_lists() {
    let d = Dispatcher::new();
    let mut m = Mock::new("lists");
    let c = Source::console();
    assert_eq!(run(&d, &mut m, &c, "/op St"), (4, 2, strs(&["Steve"])));
    d.execute(&mut m, &c, "op Steve");
    assert_eq!(list(&d, &mut m, &c, "/deop "), strs(&["Steve"]));
    assert_eq!(list(&d, &mut m, &c, "/op "), strs(&["Alex"]));
    d.execute(&mut m, &c, "whitelist add Alex");
    assert_eq!(list(&d, &mut m, &c, "/whitelist remove "), strs(&["Alex"]));
    assert_eq!(list(&d, &mut m, &c, "/whitelist add "), strs(&["Steve"]));
    d.execute(&mut m, &c, "ban-ip 10.1.2.3");
    assert_eq!(list(&d, &mut m, &c, "/pardon-ip "), strs(&["10.1.2.3"]));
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

#[test]
fn coordinates_and_types() {
    let d = Dispatcher::new();
    let mut m = Mock::new("types");
    let c = Source::console();
    assert_eq!(
        list(&d, &mut m, &c, "/setblock "),
        strs(&["~", "~ ~", "~ ~ ~"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/setblock 1 "),
        strs(&["1 ~", "1 ~ ~"])
    );
    let (start, _, got) = run(&d, &mut m, &c, "/setblock 1 2 ");
    assert_eq!((start, got), (10, strs(&["1 2 ~"])));
    assert_eq!(list(&d, &mut m, &c, "/setblock ^"), strs(&["^ ^", "^ ^ ^"]));
    assert_eq!(
        list(
            &d,
            &mut m,
            &c,
            "/environmentattribute minecraft:visual/sky_c"
        ),
        strs(&["minecraft:visual/sky_color"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/environmentattribute visual/sky_color "),
        strs(&["get"])
    );
    assert_eq!(
        list(&d, &mut m, &c, "/gamerule keep_inventory "),
        strs(&["false", "true"])
    );
    // Time units start after the number.
    assert_eq!(
        run(&d, &mut m, &c, "/weather clear 5"),
        (16, 0, strs(&["d", "s", "t"]))
    );
    assert_eq!(
        list(&d, &mut m, &c, "/locate poi minecraft:arm"),
        strs(&["minecraft:armorer"])
    );
}

#[test]
fn blocks_offer_their_properties() {
    let d = Dispatcher::new();
    let mut m = Mock::new("blocks");
    let c = Source::console();
    let mut after = |text: &str| list(&d, &mut m, &c, &format!("/setblock 1 2 3 {text}"));
    assert_eq!(after("lever"), strs(&["["]));
    assert_eq!(after("chest"), strs(&["[", "{"]));
    assert_eq!(after("stone"), strs(&[]));
    let keys = strs(&["]", "face=", "facing=", "powered="]);
    assert_eq!(after("lever["), keys);
    assert_eq!(after("lever[fa"), strs(&["face=", "facing="]));
    assert_eq!(after("lever[face"), strs(&["="]));
    // The client picks the values that fit.
    let values = strs(&["ceiling", "floor", "wall"]);
    assert_eq!(after("lever[face="), values);
    assert_eq!(after("lever[face=w"), values);
    assert_eq!(after("lever[face=wall"), strs(&[",", "]"]));
    assert_eq!(after("lever[face=wall,"), strs(&["facing=", "powered="]));
    let full = "lever[face=wall,facing=east,powered=true";
    assert_eq!(after(full), strs(&["]"]));
    assert_eq!(after("lever[face=wall]"), strs(&[]));
    assert_eq!(after("chest[facing=east]"), strs(&["{"]));
}

#[test]
fn block_tags_offer_the_properties_of_their_blocks() {
    let d = Dispatcher::new();
    let mut m = Mock::new("tags");
    let c = Source::console();
    let mut after = |text: &str| {
        let line = format!("/execute if block 1 2 3 #minecraft:{text}");
        run(&d, &mut m, &c, &line)
    };
    assert_eq!(after("buttons").2, strs(&["["]));
    let keys = strs(&["]", "face=", "facing=", "powered="]);
    assert_eq!(after("buttons[").2, keys);
    assert_eq!(after("buttons[facing=east,fa").2, strs(&["face="]));
    // A value of a tag may go on or end.
    let (start, length, found) = after("buttons[face=wall");
    assert_eq!((start, length), (48, 4));
    assert_eq!(found, strs(&[",", "]", "ceiling", "floor"]));
}

#[test]
fn items_offer_components_that_can_be_saved() {
    let d = Dispatcher::new();
    let mut m = Mock::new("items");
    let c = Source::console();
    let mut after = |text: &str| list(&d, &mut m, &c, &format!("/give Steve {text}"));
    assert_eq!(after("minecraft:stone"), strs(&["["]));
    let open = after("stone[");
    assert_eq!(open[0], "!");
    assert!(open[1..].iter().all(|o| o.ends_with('=')), "{open:?}");
    assert!(open.contains(&"minecraft:max_stack_size=".to_string()));
    assert_eq!(
        after("stone[max_st"),
        strs(&["!", "minecraft:max_stack_size="])
    );
    assert_eq!(after("stone[!max_st"), strs(&["minecraft:max_stack_size"]));
    assert_eq!(after("stone[creative_slot"), strs(&["!"]));
    assert_eq!(after("stone[damage"), strs(&["="]));
    assert_eq!(after("stone[damage="), strs(&[]));
    assert_eq!(after("stone[damage=3"), strs(&[",", "]"]));
    assert_eq!(after("stone[!damage"), strs(&[",", "]"]));
    assert_eq!(after("stone[damage=3]"), strs(&[]));
}

#[test]
fn item_tests_offer_what_fits() {
    let d = Dispatcher::new();
    let mut m = Mock::new("preds");
    let c = Source::console();
    let mut after = |text: &str| run(&d, &mut m, &c, &format!("/clear Steve {text}"));
    let start = after("").2;
    assert_eq!(start[..2], strs(&["#", "*"]));
    assert!(start.contains(&"minecraft:acacia_boat".to_string()));
    assert_eq!(after("*").2, strs(&["["]));
    let tag = after("#minecraft:plank");
    assert_eq!(tag, (14, 15, strs(&["minecraft:planks"])));
    let open = after("stone[").2;
    assert_eq!(open[..2], strs(&["!", "]"]));
    // Tests that are no components are offered too.
    assert!(open.contains(&"minecraft:count".to_string()));
    assert!(open.contains(&"minecraft:villager/variant".to_string()));
    assert_eq!(after("stone[max_st").2, strs(&["minecraft:max_stack_size"]));
    let signs = strs(&[",", "=", "]", "|", "~"]);
    assert_eq!(after("stone[damage"), (25, 0, signs));
    assert_eq!(after("stone[damage=3").2, strs(&[",", "]", "|"]));
    // Another choice may be turned around but not closed.
    let choice = after("stone[damage=3|").2;
    assert_eq!(choice[0], "!");
    assert!(!choice.contains(&"]".to_string()));
    assert!(!after("stone[!").2.contains(&"!".to_string()));
    assert_eq!(after("stone[damage=3]").2, strs(&[]));
}
