use super::*;
use crate::state::CommandState;

#[derive(Default)]
struct World {
    cmd: CommandState,
    level: i32,
    earned: Vec<String>,
}

impl Facts for World {
    fn cmd(&self) -> &CommandState {
        &self.cmd
    }

    fn nbt(&self, id: i32) -> Option<Compound> {
        crate::snbt::parse_compound(&format!("{{Id:{id}}}")).ok()
    }

    fn body(&self, t: &Target) -> [[f64; 3]; 2] {
        let [x, y, z] = t.pos;
        [[x - 0.5, y, z - 0.5], [x + 0.5, y + 2.0, z + 0.5]]
    }

    fn level(&self, _player: i32) -> i32 {
        self.level
    }

    fn earned(&self, _player: i32, advancement: &Advancement, criterion: Option<&str>) -> bool {
        criterion.is_none() && self.earned.contains(&advancement.id)
    }

    fn holds(&self, predicate: &str, t: &Target) -> Option<bool> {
        (predicate == "test:even").then_some(t.id % 2 == 0)
    }
}

fn target(id: i32, kind: &str, x: f64) -> Target {
    Target {
        id,
        uuid: Uuid::from_u128(id as u128),
        name: format!("n{id}"),
        kind: format!("minecraft:{kind}"),
        pos: [x, 64.0, 0.0],
        rot: [f32::from(id as i16) * 80.0, 0.0],
        game_mode: (kind == "player").then_some(GameMode::Survival),
    }
}

fn source() -> Source {
    Source {
        player: Some(3),
        pos: [0.0, 64.0, 0.0],
        ..Source::console()
    }
}

fn pick(world: &World, text: &str) -> Vec<i32> {
    let all = [
        target(1, "pig", 1.0),
        target(2, "cow", 5.0),
        target(3, "player", 3.0),
        target(4, "player", 9.0),
    ];
    let sel = Selector::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
    let src = source();
    let near: Vec<Target> = all
        .into_iter()
        .filter(|t| {
            let b = Brief {
                id: t.id,
                uuid: t.uuid,
                kind: &t.kind,
                pos: t.pos,
                alive: t.id != 2,
                dim: "minecraft:overworld",
            };
            sel.may_match(&b, &src, "minecraft:overworld")
        })
        .collect();
    let found = sel.resolve(&src, &near, 1, world);
    found.iter().map(|t| t.id).collect()
}

fn wrong(text: &str) -> (Option<usize>, String) {
    let e = Selector::parse(text).expect_err(text);
    (e.at, e.to_string())
}

#[test]
fn kinds_of_selectors_pick_their_entities() {
    let w = World::default();
    assert_eq!(pick(&w, "@e"), [1, 3, 4], "only living ones");
    assert_eq!(pick(&w, "@a"), [3, 4]);
    assert_eq!(pick(&w, "@p"), [3]);
    assert_eq!(pick(&w, "@n"), [1]);
    assert_eq!(pick(&w, "@s"), [3]);
    assert_eq!(pick(&w, "@s[type=pig]"), [] as [i32; 0]);
    assert_eq!(pick(&w, "N4"), [4], "names ignore case");
    assert_eq!(pick(&w, "0-0-0-0-2"), [2]);
    assert_eq!(pick(&w, "@e[sort=furthest,limit=2]"), [4, 3]);
}

#[test]
fn filters_look_at_the_entity() {
    let mut w = World {
        level: 7,
        ..World::default()
    };
    w.cmd
        .set_tags(Uuid::from_u128(1), ["marked".to_owned()].into());
    assert_eq!(pick(&w, "@e[tag=marked]"), [1]);
    assert_eq!(pick(&w, "@e[tag=]"), [3, 4]);
    assert_eq!(pick(&w, "@e[tag=!]"), [1]);
    assert_eq!(pick(&w, "@e[type=!player]"), [1]);
    assert_eq!(
        pick(&w, "@e[type=#minecraft:can_breathe_under_water]"),
        [] as [i32; 0]
    );
    assert_eq!(pick(&w, "@e[nbt={Id:4}]"), [4]);
    assert_eq!(pick(&w, "@e[name=!\"n1\"]"), [3, 4]);
    assert_eq!(pick(&w, "@e[level=5..]"), [3, 4]);
    assert_eq!(pick(&w, "@a[level=..5]"), [] as [i32; 0]);
    assert_eq!(pick(&w, "@a[gamemode=!creative]"), [3, 4]);
    assert_eq!(pick(&w, "@e[predicate=test:even]"), [4]);
    assert_eq!(pick(&w, "@e[predicate=!test:even]"), [1, 3]);
    assert_eq!(pick(&w, "@e[predicate=!test:other]"), [] as [i32; 0]);
    assert_eq!(pick(&w, "@e[y_rotation=-130..-110]"), [3]);
    assert_eq!(pick(&w, "@e[y_rotation=200..90]"), [1, 3, 4]);
}

#[test]
fn places_count_from_the_source_or_the_given_point() {
    let w = World::default();
    assert_eq!(pick(&w, "@e[distance=..3]"), [1, 3]);
    assert_eq!(pick(&w, "@e[x=9,distance=..0.5]"), [4]);
    assert_eq!(pick(&w, "@e[dx=0.4]"), [1], "the box touches the body");
    assert_eq!(pick(&w, "@e[x=9,dx=-6]"), [3, 4]);
    let limited = |t: &str| Selector::parse(t).unwrap().world_limited();
    assert!(!limited("@e[limit=1]"));
    assert!(limited("@e[distance=..5]") && limited("@e[x=1]") && limited("@e[dz=1]"));
}

#[test]
fn advancements_and_scores_need_a_holder_that_has_them() {
    let mut w = World::default();
    let root = "minecraft:story/root";
    assert_eq!(pick(&w, "@a[advancements={story/root=false}]"), [3, 4]);
    w.earned.push(root.to_owned());
    assert_eq!(pick(&w, "@a[advancements={story/root=true}]"), [3, 4]);
    let one = "@a[advancements={story/root={crafting_table=false}}]";
    assert_eq!(pick(&w, one), [3, 4]);
    for unknown in ["story/none=false", "story/root={other=false}"] {
        let text = format!("@a[advancements={{{unknown}}}]");
        assert_eq!(pick(&w, &text), [] as [i32; 0]);
    }
    assert_eq!(pick(&w, "@e[scores={none=1..}]"), [] as [i32; 0]);
    assert_eq!(pick(&w, "@e[scores={}]"), [1, 3, 4]);
}

#[test]
fn what_a_selector_can_match_follows_its_options() {
    let sel = |t: &str| Selector::parse(t).unwrap();
    assert!(sel("@e").multiple() && !sel("@e").players_only());
    assert!(!sel("@e[limit=1]").multiple());
    for t in ["@e[type=player]", "@e[level=1]", "@e[gamemode=creative]"] {
        assert!(sel(t).players_only(), "{t}");
    }
    assert!(!sel("@e[type=!player]").players_only());
    assert!(sel("@s").is_self() && !sel("@s").players_only());
}

#[test]
fn wrong_options_name_their_place() {
    let cases = [
        ("@", 1, "argument.entity.selector.missing"),
        ("@x", 1, "argument.entity.selector.unknown"),
        ("@e[foo=1]", 3, "argument.entity.options.unknown"),
        ("@e[tag]", 3, "argument.entity.options.valueless"),
        ("@e[tag=a", 8, "argument.entity.options.unterminated"),
        ("@s[limit=1]", 3, "argument.entity.options.inapplicable"),
        ("@e[x=1,x=2]", 7, "argument.entity.options.inapplicable"),
        (
            "@e[type=pig,type=cow]",
            12,
            "argument.entity.options.inapplicable",
        ),
        ("@e[type=dirt]", 8, "argument.entity.options.type.invalid"),
        ("@e[limit=0]", 9, "argument.entity.options.limit.toosmall"),
        (
            "@e[sort=best]",
            8,
            "argument.entity.options.sort.irreversible",
        ),
        (
            "@e[gamemode=easy]",
            12,
            "argument.entity.options.mode.invalid",
        ),
        (
            "@e[distance=-1]",
            12,
            "argument.entity.options.distance.negative",
        ),
        ("@a[level=3..1]", 9, "argument.range.swapped"),
        ("aVeryLongNameForAPlayer", 0, "argument.entity.invalid"),
        ("", 0, "argument.entity.invalid"),
    ];
    for (text, at, key) in cases {
        let e = Selector::parse(text).expect_err(text);
        assert_eq!(e.at, Some(at), "{text}: {e}");
        let shown = e.message.to_json().to_string();
        assert!(shown.contains(&format!("\"{key}\"")), "{text}: {shown}");
    }
    assert_eq!(wrong("@e[type=!pig,type=!pig,type=cow]").0, Some(28));
}

#[test]
fn suggestions_know_what_was_said_before() {
    let state = |t: &str| trace(t, 0, true);
    assert_eq!(state("").1.state, SelState::NameOrSelector);
    assert_eq!(state("ab").1.state, SelState::Name(0));
    assert_eq!(state("@").1.state, SelState::Selector);
    assert_eq!(state("@e").1.state, SelState::OpenOptions);
    assert_eq!(state("@e[").1.state, SelState::Key);
    assert_eq!(state("@e[type=").1.state, SelState::Value("type"));
    assert_eq!(state("@e[type=pig").1.state, SelState::NextOrClose);
    assert_eq!(state("@e[type=pig]").1.state, SelState::Nothing);
    let (_, t) = state("@e[type=!pig,x=1,");
    assert!(t.usable("type") && t.usable("y") && !t.usable("x"));
    assert!(!state("@e[type=pig,").1.usable("type"));
    assert!(!state("@s[").1.usable("limit"));
}
