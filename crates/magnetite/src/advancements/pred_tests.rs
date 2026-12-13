// Differential test of compiled predicates against the old JSON interpreter with generated facts.

use super::super::facts::LocF;
use super::super::pred_oracle as old;
use super::*;
use crate::game::test_server::TestServer;
use magnetite_nbt::{Compound, Tag};
use std::collections::BTreeSet;

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.next(100) < percent
    }

    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next(10_000) as f64 / 10_000.0
    }
}

// Words and numbers a condition mentions, so generated facts often match it.
#[derive(Default)]
struct Vocab {
    words: Vec<String>,
    keys: Vec<String>,
    nums: Vec<f64>,
}

impl Vocab {
    fn of(v: &Value) -> Vocab {
        let (mut words, mut keys) = (BTreeSet::new(), BTreeSet::new());
        let mut nums = Vec::new();
        let mut stack = vec![v];
        while let Some(v) = stack.pop() {
            match v {
                Value::String(s) => {
                    let s = s.trim_start_matches('#');
                    words.insert(s.to_owned());
                    if !s.contains(':') {
                        words.insert(format!("minecraft:{s}"));
                    }
                }
                Value::Number(n) => nums.extend(n.as_f64()),
                Value::Array(a) => stack.extend(a),
                Value::Object(o) => o.iter().for_each(|(k, x)| {
                    keys.insert(k.clone());
                    stack.push(x);
                }),
                _ => {}
            }
        }
        Vocab {
            words: words.into_iter().collect(),
            keys: keys.into_iter().collect(),
            nums,
        }
    }

    // The words of one condition with tag members added.
    fn local(v: &Value) -> Vocab {
        let mut out = Vocab::of(v);
        out.words.extend(TAG_MEMBERS.map(str::to_owned));
        out
    }
}

struct Gen<'a> {
    rng: Rng,
    local: Vocab,
    global: &'a Vocab,
    y: f64,
}

impl Gen<'_> {
    fn word(&mut self) -> String {
        let from = if self.rng.chance(75) && !self.local.words.is_empty() {
            &self.local.words
        } else {
            &self.global.words
        };
        from[self.rng.next(from.len())].clone()
    }

    fn num(&mut self) -> f64 {
        if self.rng.chance(60) && !self.local.nums.is_empty() {
            let n = self.local.nums[self.rng.next(self.local.nums.len())];
            n + [0.0, 0.0, 1.0, -1.0, 0.5][self.rng.next(5)]
        } else {
            self.rng.next(40) as f64
        }
    }

    fn pos(&mut self) -> [f64; 3] {
        [
            self.rng.f(-40.0, 40.0),
            self.y + self.rng.f(-3.0, 4.0),
            self.rng.f(-40.0, 40.0),
        ]
    }

    fn comps(&mut self) -> Compound {
        let mut c = Compound::new();
        if self.rng.chance(40) {
            let mut e = Compound::new();
            for _ in 0..1 + self.rng.next(3) {
                e.insert(self.word(), Tag::Int(1 + self.rng.next(5) as i32));
            }
            let key = ["minecraft:enchantments", "minecraft:stored_enchantments"][self.rng.next(2)];
            c.insert(key.into(), Tag::Compound(e));
        }
        if self.rng.chance(30) {
            c.insert("minecraft:damage".into(), Tag::Int(self.num() as i32));
        }
        if self.rng.chance(20) && !self.local.keys.is_empty() {
            let k = self.local.keys[self.rng.next(self.local.keys.len())].clone();
            let v = if self.rng.chance(50) {
                Tag::Int(self.num() as i32)
            } else {
                Tag::String(self.word())
            };
            c.insert(k, v);
        }
        c
    }

    fn item(&mut self) -> ItemF {
        if self.rng.chance(10) {
            return ItemF {
                id: "minecraft:air".into(),
                ..Default::default()
            };
        }
        ItemF {
            id: self.word(),
            count: if self.rng.chance(50) {
                self.num() as i32
            } else {
                [1, 1, 2, 16, 64, 0][self.rng.next(6)]
            },
            comps: self.comps(),
        }
    }

    fn ent(&mut self, depth: u32) -> EntF {
        let mut nbt = Compound::new();
        if self.rng.chance(40) {
            nbt.insert("variant".into(), Tag::String(self.word()));
        }
        let mut equipment = std::collections::BTreeMap::new();
        for slot in [
            "mainhand", "offhand", "head", "chest", "legs", "feet", "body",
        ] {
            if self.rng.chance(35) {
                equipment.insert(slot, self.item());
            }
        }
        EntF {
            kind: if self.rng.chance(15) {
                "minecraft:player".into()
            } else {
                self.word()
            },
            pos: self.pos(),
            nbt,
            baby: self.rng.chance(30),
            on_fire: self.rng.chance(20),
            sneaking: self.rng.chance(30),
            sprinting: self.rng.chance(30),
            on_ground: self.rng.chance(60),
            equipment,
            vehicle: (depth < 2 && self.rng.chance(25)).then(|| Box::new(self.ent(depth + 1))),
            passengers: (0..self.rng.next(3)).map(|_| self.word()).collect(),
            effects: (0..self.rng.next(3))
                .map(|_| (self.word(), self.rng.next(4) as i32, self.num() as i32 * 20))
                .collect(),
        }
    }

    fn state(&mut self) -> u32 {
        if self.rng.chance(60) {
            let w = self.word();
            if let Some(s) =
                magnetite_data::blocks::default_state(w.trim_start_matches("minecraft:"))
            {
                return s;
            }
        }
        self.rng.next(magnetite_data::blocks::STATE_COUNT as usize) as u32
    }

    fn loc(&mut self) -> LocF {
        let p = self.pos();
        LocF {
            pos: [p[0] as i32, p[1] as i32, p[2] as i32],
            state: self.state(),
            tool: self.rng.chance(50).then(|| self.item()),
        }
    }

    fn dmg(&mut self) -> DmgF {
        DmgF {
            dealt: self.num(),
            taken: self.num(),
            blocked: self.rng.chance(30),
            kind: self.word(),
            source: self.rng.chance(60).then_some(1),
            direct: [Some(1), Some(2), None][self.rng.next(3)],
            source_f: self.rng.chance(60).then(|| self.ent(1)),
            direct_f: self.rng.chance(50).then(|| self.ent(1)),
        }
    }

    // A value for an event key, mostly of the kind the trigger gives under that name.
    fn arg(&mut self, key: &str) -> Arg {
        let usual = match key {
            "item" | "rod" | "tool" => 0,
            "items" => 1,
            "entity" | "victim" | "villager" | "zombie" | "parent" | "partner" | "child"
            | "projectile" | "shooter" | "lightning" | "bystander" | "source" | "target" => 2,
            "location" | "block" | "block_state" => 3,
            "distance"
            | "level"
            | "duration"
            | "unique_entity_types"
            | "durability"
            | "delta"
            | "num_bees_inside"
            | "count" => 4,
            "fluid" | "recipe_id" | "loot_table" | "dimension" | "from" | "to" => 5,
            "start_position" => 6,
            "killing_blow" | "damage" => 7,
            _ => self.rng.next(9),
        };
        let kind = if self.rng.chance(80) {
            usual
        } else {
            self.rng.next(9)
        };
        match kind {
            0 => Arg::Item(self.item()),
            1 => Arg::Items((0..self.rng.next(5)).map(|_| self.item()).collect()),
            2 => Arg::Entity(self.ent(0)),
            3 => Arg::Loc(self.loc()),
            4 => Arg::Num(self.num()),
            5 => Arg::Str(self.word()),
            6 => Arg::Pos(self.pos()),
            7 => Arg::Dmg(self.dmg()),
            _ => Arg::Ents((0..self.rng.next(4)).map(|_| self.ent(0)).collect()),
        }
    }
}

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

// Only chances of zero or one give the same answer twice.
fn uses_chance(v: &Value) -> bool {
    v.to_string().contains("\"minecraft:random_chance\"")
        || v.to_string().contains("\"random_chance\"")
}

// Every condition object or list a loot table holds.
fn loot_conditions(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                let held = matches!(k.as_str(), "condition" | "conditions" | "terms" | "term");
                if held && !x.is_string() {
                    out.push(x.clone());
                }
                loot_conditions(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| loot_conditions(x, out)),
        _ => {}
    }
}

// Members of tags the conditions name, so tag checks also hold sometimes.
const TAG_MEMBERS: [&str; 9] = [
    "minecraft:oak_log",
    "minecraft:skeleton",
    "minecraft:stray",
    "minecraft:pillager",
    "minecraft:arrow",
    "minecraft:in_fire",
    "minecraft:water",
    "minecraft:plains",
    "minecraft:shears",
];

fn props(p: Value) -> Value {
    serde_json::json!({"condition": "minecraft:entity_properties", "entity": "this", "predicate": p})
}

// Conditions that reach every check the compiler knows, past what vanilla data uses.
fn synthetic() -> Vec<(String, Value)> {
    use serde_json::json;
    let item = json!({
        "items": "#minecraft:logs",
        "count": {"min": 2, "max": 16},
        "components": {"minecraft:damage": 3, "custom_name": "minecraft:x"},
        "predicates": {
            "minecraft:enchantments": [{"enchantments": "minecraft:sharpness", "levels": {"min": 2}}],
            "minecraft:stored_enchantments": [{"levels": 1}],
            "minecraft:damage": {"damage": {"max": 5}}
        }
    });
    let entity = json!({
        "type": "#minecraft:skeletons",
        "flags": {"is_baby": true, "is_on_fire": false, "is_sneaking": true,
            "is_sprinting": false, "is_on_ground": true},
        "equipment": {"head": {"items": "minecraft:carved_pumpkin"}, "mainhand": {"count": 1}},
        "vehicle": {"type": "minecraft:pig", "flags": {"is_baby": false}},
        "passenger": {"minecraft:entity_type": "minecraft:zombie"},
        "distance": {"horizontal": {"max": 20}, "y": {"min": 1}, "absolute": 3},
        "effects": {"minecraft:speed": {"amplifier": {"min": 1}, "duration": {"max": 200}}},
        "stepping_on": {"block": {"blocks": "minecraft:stone"}},
        "location": {"position": {"y": {"min": -61}}, "dimension": "minecraft:overworld",
            "fluid": {"fluids": "#minecraft:water"}, "smokey": true, "can_see_sky": true,
            "light": {}, "biomes": "minecraft:plains", "structures": "minecraft:village"},
        "minecraft:components": {"minecraft:cat/variant": "minecraft:black"}
    });
    let flags = |f: &str| props(json!({"flags": {f: true}}));
    let loc = json!([
        {"condition": "minecraft:location_check", "offsetY": -1,
            "predicate": {"block": {"blocks": ["minecraft:campfire"], "state": {"lit": "true", "signal_fire": false}}}},
        {"condition": "minecraft:match_tool", "predicate": {"items": "minecraft:diamond_pickaxe"}},
        {"condition": "minecraft:block_state_property", "block": "campfire", "properties": {"lit": "true"}},
        {"condition": "minecraft:match_block", "blocks": "#minecraft:logs"},
        {"condition": "minecraft:reference", "name": "minecraft:tool/can_shear"}
    ]);
    let damage = json!({
        "dealt": {"min": 3}, "taken": 2, "blocked": false,
        "source_entity": {"type": "minecraft:zombie"},
        "type": {"tags": [{"id": "minecraft:is_projectile", "expected": true}, {"id": "minecraft:is_fire", "expected": false}],
            "direct_entity": {}, "is_direct": false}
    });
    let list = [
        (
            "minecraft:inventory_changed",
            json!({"item": item, "items": [item, {"items": ["minecraft:diamond", "minecraft:stick"]}],
            "slots": {"empty": {"min": 3}, "full": 0, "occupied": {"max": 30}}}),
        ),
        (
            "minecraft:inventory_changed",
            json!({"items": {"count": {"min": 3}}, "item": {"count": 2}}),
        ),
        (
            "minecraft:player_killed_entity",
            json!({"entity": [props(entity.clone())],
            "killing_blow": {"tags": [{"id": "minecraft:is_fire", "expected": false}], "is_direct": false}}),
        ),
        (
            "minecraft:player_killed_entity",
            json!({"entity": props(entity.clone()), "player": [props(entity.clone())]}),
        ),
        (
            "minecraft:tick",
            json!({"player": [flags("is_baby"), flags("is_on_fire")]}),
        ),
        (
            "minecraft:tick",
            json!({"player": [flags("is_sneaking")], "entity": [flags("is_sprinting")], "victim": [flags("is_on_ground")]}),
        ),
        (
            "minecraft:item_used_on_block",
            json!({"location": loc.clone()}),
        ),
        (
            "minecraft:entity_hurt_player",
            json!({"damage": damage.clone()}),
        ),
        (
            "minecraft:entity_hurt_player",
            json!({"damage": {"taken": {"max": 5}, "dealt": {"min": 3},
            "type": {"source_entity": null, "tags": [{"id": "minecraft:is_fire", "expected": false}]}}}),
        ),
        (
            "minecraft:player_hurt_entity",
            json!({"damage": damage, "entity": {"condition": "minecraft:any_of",
            "terms": [props(entity), {"condition": "minecraft:inverted", "term": props(json!({"type": "minecraft:cow"}))}]}}),
        ),
        (
            "minecraft:location",
            json!({"player": [{"condition": "minecraft:weather_check", "raining": false, "thundering": false},
            {"condition": "minecraft:all_of", "terms": [{"condition": "minecraft:killed_by_player"},
                props(json!({"location": {"block": {"state": {"age": {"min": 1, "max": 3}}}}}))]}],
            "effects": {"minecraft:night_vision": {}}}),
        ),
        (
            "minecraft:nether_travel",
            json!({"distance": {"horizontal": {"min": 7}, "x": {"max": 30}, "z": {"min": 1}},
            "start_position": {"position": {"x": {"min": 0}}}}),
        ),
        (
            "minecraft:levitation",
            json!({"distance": {"y": {"min": 4}}, "duration": {"min": 10}}),
        ),
        (
            "minecraft:placed_block",
            json!({"state": {"lit": true, "age": {"min": 1}}, "location": loc}),
        ),
        (
            "minecraft:kill_mob_near_sculk_catalyst",
            json!({"block": "minecraft:stone", "entity_type": "#minecraft:skeletons",
            "recipe_id": "minecraft:stick", "fluid": "#minecraft:water"}),
        ),
        (
            "minecraft:killed_by_arrow",
            json!({"victims": [props(json!({"type": "minecraft:pig"})),
            props(json!({"type": "minecraft:cow", "vehicle": {}}))], "unique_entity_types": {"min": 2}}),
        ),
        (
            "minecraft:channeled_lightning",
            json!({"victims": props(json!({"type": "#minecraft:raiders"})), "count": 5}),
        ),
    ];
    list.into_iter().map(|(t, v)| (t.to_owned(), v)).collect()
}

// A world with blocks the location checks can find near the origin.
fn world() -> TestServer {
    let mut s = TestServer::new("predicates");
    for x in -4..=4 {
        for z in -4..=4 {
            s.game.ensure_chunk(magnetite_world::ChunkPos::new(x, z));
        }
    }
    let y = s.game.spawn[1] as i32;
    let state = |n: &str| magnetite_data::blocks::default_state(n).expect("vanilla block");
    let blocks = [
        magnetite_block::state::with(state("campfire"), "lit", "true"),
        state("water"),
        state("lava"),
        state("sculk_catalyst"),
        state("stone"),
        state("oak_log"),
        state("snow"),
        state("chest"),
        state("bee_nest"),
    ];
    let mut rng = Rng(3);
    let mut writes = Vec::new();
    for x in -40..40 {
        for z in -40..40 {
            for dy in 0..3 {
                if rng.chance(12) {
                    writes.push(([x, y + dy, z], blocks[rng.next(blocks.len())]));
                }
            }
        }
    }
    s.game.set_blocks_with_light(&writes);
    s
}

#[test]
fn attribute_checks_read_the_world_of_the_subject() {
    let mut s = world();
    let home = s.game.spawn;
    let check = |name: &str| {
        let attribute = format!("minecraft:gameplay/{name}");
        Cond::of(&serde_json::json!({
            "type": "minecraft:environment_attribute_check",
            "attribute": attribute,
            "value": true
        }))
    };
    let holds = |s: &TestServer, c: &Cond, dim: u8, origin| {
        let cx = Cx::of_roll(&s.game, dim, home);
        let subject = Subject {
            origin,
            ..Default::default()
        };
        c.test(&cx, &subject)
    };
    let (burn, dry) = (check("monsters_burn"), check("water_evaporates"));
    s.game.world.day_time = 6000;
    assert!(holds(&s, &burn, 0, Some(home)));
    // Without a place the attribute keeps its default, like vanilla.
    assert!(!holds(&s, &burn, 0, None));
    assert!(!holds(&s, &dry, 0, Some(home)));
    assert!(holds(&s, &dry, 1, Some(home)));
    s.game.world.day_time = 18000;
    assert!(!holds(&s, &burn, 0, Some(home)));
}

#[test]
fn compiled_predicates_match_the_interpreter() {
    let s = world();
    let game = &s.game;
    let reg = magnetite_command::advancement::registry();
    let mut criteria: Vec<(String, Value)> = Vec::new();
    for a in reg.map.values() {
        for c in &a.criteria {
            criteria.push((c.trigger.clone(), c.conditions.clone()));
        }
    }
    let mut loot = Vec::new();
    for path in magnetite_data::files::list("loot_table/") {
        if let Some(v) = magnetite_data::files::data_json(&path) {
            loot_conditions(&v, &mut loot);
        }
    }
    for path in magnetite_data::files::list("predicate/") {
        if let Some(v) = magnetite_data::files::data_json(&path) {
            loot.push(v);
        }
    }
    let global = Vocab::of(&Value::Array(
        criteria
            .iter()
            .map(|(_, v)| v.clone())
            .chain(loot.iter().cloned())
            .collect(),
    ));
    let dims = [
        "minecraft:overworld",
        "minecraft:the_nether",
        "minecraft:the_end",
    ];
    let y = game.spawn[1];
    let (mut runs, mut held, mut skipped) = (0usize, 0usize, 0usize);
    let made = synthetic();
    let first_made = criteria.len();
    criteria.extend(made);
    for (i, (trigger, cond)) in criteria.iter().enumerate() {
        if uses_chance(cond) {
            skipped += 1;
            continue;
        }
        let compiled = TriggerP::of(cond);
        let keys: Vec<String> = cond
            .as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        let mut g = Gen {
            rng: Rng(i as u64 * 7919 + 1),
            local: Vocab::local(cond),
            global: &global,
            y,
        };
        let rounds = if i >= first_made { 600 } else { 24 };
        for _ in 0..rounds {
            let mut args: Vec<(&'static str, Arg)> = Vec::new();
            for k in &keys {
                match k.as_str() {
                    "player" | "effects" => {}
                    "state" => args.push(("block_state", g.arg("block_state"))),
                    "slots" => {
                        for n in ["slots_full", "slots_empty", "slots_occupied"] {
                            args.push((n, Arg::Num(g.num())));
                        }
                    }
                    "distance" if g.rng.chance(50) => {
                        args.push(("start_position", Arg::Pos(g.pos())));
                    }
                    k if g.rng.chance(92) => args.push((leak(k), g.arg(k))),
                    _ => {}
                }
            }
            if g.rng.chance(30) {
                let k = ["entity", "item", "location", "distance"][g.rng.next(4)];
                args.push((k, g.arg(k)));
            }
            let ev = Event {
                trigger: leak(trigger),
                args,
            };
            let player = g.ent(0);
            let dim = dims[g.rng.next(3)];
            let want = old::trigger_matches(
                &old::Cx {
                    game,
                    player: &player,
                    dim,
                },
                cond,
                &ev,
            );
            let got = compiled.matches(&Cx::with_player(game, player.clone(), dim), &ev);
            assert_eq!(
                got, want,
                "criterion {cond} on {ev:?} with player {player:?}"
            );
            runs += 1;
            held += usize::from(got);
        }
    }
    let first_made = loot.len();
    loot.extend(synthetic().into_iter().flat_map(|(_, v)| {
        v.as_object()
            .map(|o| o.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    }));
    for (i, cond) in loot.iter().enumerate() {
        if uses_chance(cond) {
            skipped += 1;
            continue;
        }
        let compiled = Cond::of(cond);
        let mut g = Gen {
            rng: Rng(i as u64 * 104_729 + 5),
            local: Vocab::local(cond),
            global: &global,
            y,
        };
        let rounds = if i >= first_made { 300 } else { 24 };
        for _ in 0..rounds {
            let this = g.rng.chance(85).then(|| g.ent(0));
            let origin = g.rng.chance(85).then(|| g.pos());
            let state = g.rng.chance(70).then(|| g.state());
            let tool = g.rng.chance(60).then(|| g.item());
            let player = g.ent(0);
            let dim = dims[g.rng.next(3)];
            let want = old::condition(
                &old::Cx {
                    game,
                    player: &player,
                    dim,
                },
                cond,
                this.as_ref(),
                origin,
                state,
                tool.as_ref(),
            );
            let subject = Subject {
                this: this.as_ref(),
                origin,
                state,
                tool: tool.as_ref(),
            };
            let got = compiled.test(&Cx::with_player(game, player.clone(), dim), &subject);
            assert_eq!(
                got, want,
                "condition {cond} on {this:?} {origin:?} {state:?} {tool:?}"
            );
            runs += 1;
            held += usize::from(got);
        }
    }
    println!(
        "{} criteria and {} loot conditions, {runs} judgements, {held} held, {skipped} with random chances skipped",
        criteria.len(),
        loot.len()
    );
    assert!(
        runs > 50_000 && held > runs / 50,
        "facts must reach both answers"
    );
}
