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
