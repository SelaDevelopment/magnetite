// The indexed judgement against the old one over randomized play.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_protocol::types::ItemStack;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeSet;

// One judgement, tick, player, old hits, new hits.
type Judged = (u64, i32, Vec<(String, String)>, Vec<(String, String)>);

thread_local! {
    // Judgements seen while a differential test runs on this thread.
    static SHADOW: RefCell<Option<Vec<Judged>>> = const { RefCell::new(None) };
}

/// Judges the events again the old way when a differential test asks for it.
pub(super) fn shadow(
    game: &Game,
    id: i32,
    reg: &Arc<Registry>,
    events: &[Event],
    hits: &[(String, String)],
) {
    SHADOW.with(|s| {
        if let Some(log) = s.borrow_mut().as_mut() {
            let old = game.adv_hits_old(id, reg, events);
            log.push((game.tick, id, old, hits.to_vec()));
        }
    });
}

impl Game {
    // The judgement before the index, every criterion of the trigger in registry order.
    fn adv_hits_old(
        &self,
        id: i32,
        reg: &Arc<Registry>,
        events: &[Event],
    ) -> Vec<(String, String)> {
        let table = compiled(reg);
        let Some(e) = self.adv_peek(id) else {
            return Vec::new();
        };
        let Some(p) = e.player() else {
            return Vec::new();
        };
        let dim = crate::dimension::name(e.dim);
        let cx = pred::Cx::new(self, e, dim);
        let mut hits: Vec<(String, String)> = Vec::new();
        for ev in events {
            let (Some(list), Some(t)) = (
                reg.by_trigger.get(ev.trigger),
                table.by_trigger.get(ev.trigger),
            ) else {
                continue;
            };
            for ((a_id, crit), pred) in list.iter().zip(&t.preds) {
                if p.adv.progress.has(a_id, crit)
                    || !pred.as_ref().is_some_and(|c| c.matches(&cx, ev))
                {
                    continue;
                }
                let Some(a) = reg.map.get(a_id) else { continue };
                if !p.adv.progress.is_done(a) && !hits.iter().any(|(x, y)| x == a_id && y == crit) {
                    hits.push((a_id.clone(), crit.clone()));
                }
            }
        }
        hits
    }
}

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

    fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.next(list.len())]
    }
}

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

// Every string a condition mentions, as written and with the namespace dropped.
fn words(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) => {
            let s = s.trim_start_matches('#');
            out.insert(s.to_owned());
            out.insert(s.trim_start_matches("minecraft:").to_owned());
        }
        Value::Array(a) => a.iter().for_each(|x| words(x, out)),
        Value::Object(o) => o.values().for_each(|x| words(x, out)),
        _ => {}
    }
}

// What a trigger is judged on, the names its criteria test with the kind of value they expect.
struct Shape {
    trigger: &'static str,
    keys: Vec<(&'static str, usize)>,
    words: Vec<String>,
}

fn shapes(reg: &Registry) -> Vec<Shape> {
    let mut names: Vec<&String> = reg.by_trigger.keys().collect();
    names.sort();
    names
        .into_iter()
        .map(|t| {
            let (mut keys, mut found) = (Vec::new(), BTreeSet::new());
            for (a, c) in &reg.by_trigger[t] {
                let Some(c) = reg.map[a].criteria.iter().find(|x| &x.name == c) else {
                    continue;
                };
                words(&c.conditions, &mut found);
                for (k, v) in c.conditions.as_object().into_iter().flatten() {
                    let kind = match v {
                        Value::String(_) => 0,
                        Value::Array(a) if a.first().is_some_and(|x| x.get("items").is_some()) => 2,
                        Value::Object(o) if o.contains_key("items") || o.contains_key("count") => 1,
                        Value::Number(_) => 4,
                        _ => 3,
                    };
                    if !keys.iter().any(|(n, _)| n == k) {
                        keys.push((leak(k), kind));
                    }
                }
            }
            Shape {
                trigger: leak(t),
                keys,
                words: found.into_iter().collect(),
            }
        })
        .collect()
}

fn item(rng: &mut Rng, words: &[String]) -> ItemF {
    ItemF {
        id: if rng.chance(8) {
            "minecraft:air".into()
        } else {
            rng.pick(words).clone()
        },
        count: [1, 1, 1, 2, 64, 0][rng.next(6)],
        comps: Default::default(),
    }
}

// A value of a kind, mostly from the words of the trigger.
fn value(rng: &mut Rng, kind: usize, words: &[String], y: f64) -> Arg {
    let pos = |rng: &mut Rng| {
        [
            rng.next(90) as f64 - 45.0,
            y + rng.next(4) as f64,
            rng.next(90) as f64 - 45.0,
        ]
    };
    match kind {
        0 => Arg::Str(rng.pick(words).clone()),
        1 => Arg::Item(item(rng, words)),
        2 => Arg::Items((0..rng.next(6)).map(|_| item(rng, words)).collect()),
        3 => Arg::Entity(EntF {
            kind: rng.pick(words).clone(),
            pos: pos(rng),
            ..Default::default()
        }),
        4 => Arg::Num(rng.next(12) as f64),
        5 => Arg::Pos(pos(rng)),
        _ => Arg::Ents(Vec::new()),
    }
}

fn event(rng: &mut Rng, shapes: &[Shape], all_words: &[String], y: f64) -> Event {
    let s = rng.pick(shapes);
    let mut args = Vec::new();
    for &(k, kind) in &s.keys {
        if rng.chance(15) {
            continue;
        }
        let kind = if rng.chance(80) { kind } else { rng.next(7) };
        let words = if rng.chance(85) && !s.words.is_empty() {
            &s.words
        } else {
            all_words
        };
        args.push((k, value(rng, kind, words, y)));
    }
    Event {
        trigger: s.trigger,
        args,
    }
}

#[test]
fn judged_grants_match_the_old_path() {
    let mut s = TestServer::new("adv-judge");
    let reg = adv::registry();
    let shapes = shapes(&reg);
    let mut all_words: BTreeSet<String> = BTreeSet::new();
    shapes
        .iter()
        .for_each(|x| all_words.extend(x.words.iter().cloned()));
    let all_words: Vec<String> = all_words.into_iter().collect();
    let mut rng = Rng(11);
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(magnetite_world::ChunkPos::new(x, z));
        }
    }
    // Biome cells and powder snow, so the location criteria have things to find.
    let y = s.game.spawn[1];
    let biomes = magnetite_data::biomes::names();
    let mut cells = Vec::new();
    for x in (-48..48).step_by(4) {
        for z in (-48..48).step_by(4) {
            for dy in (-8..8).step_by(4) {
                cells.push(([x, y as i32 + dy, z], rng.next(biomes.len()) as u32));
            }
        }
    }
    s.game.set_biomes(&cells);
    let snow = magnetite_data::blocks::default_state("powder_snow").expect("powder snow");
    let writes: Vec<([i32; 3], u32)> = (0..300)
        .map(|_| {
            let (x, z) = (rng.next(96) as i32 - 48, rng.next(96) as i32 - 48);
            ([x, y as i32 - 1, z], snow)
        })
        .collect();
    s.game.set_blocks_with_light(&writes);
    let items: Vec<u32> = all_words
        .iter()
        .filter_map(|w| magnetite_data::registries::ITEM.id(w.trim_start_matches("minecraft:")))
        .collect();
    let ids: Vec<&String> = reg.map.keys().collect();
    SHADOW.with(|x| *x.borrow_mut() = Some(Vec::new()));
    let (mut joined, mut judged, mut granted) = (0, 0usize, 0usize);
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let places = &reg.by_trigger["minecraft:location"];
    let mut placed = 0;
    for tick in 0..240 {
        if joined < 120 && tick % 2 == 0 {
            s.join(joined, 6, false);
            joined += 6;
        }
        s.ingest();
        let mut online: Vec<i32> = s.game.views.keys().copied().collect();
        online.sort();
        for &id in &online {
            if rng.chance(30)
                && let Some(e) = s.game.entities.get_mut(id)
            {
                e.pos.x = rng.next(100) as f64 - 50.0 + 0.5;
                e.pos.y = y + rng.next(3) as f64 - 1.0;
                e.pos.z = rng.next(100) as f64 - 50.0 + 0.5;
            }
            if rng.chance(15)
                && let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut())
            {
                let slot = [0, 1, 2, 9, 36, 36, 40][rng.next(7)];
                p.inventory.slots[slot] = if rng.chance(20) {
                    ItemStack::default()
                } else {
                    ItemStack::new(*rng.pick(&items) as i32, 1 + rng.next(3) as i32)
                };
            }
            if rng.chance(4) {
                let a = &reg.map[*rng.pick(&ids)];
                let crit = a.criteria.get(rng.next(a.criteria.len() + 1));
                let crit = crit.map(|c| c.name.as_str());
                if rng.chance(70) {
                    s.game.adv_award(id, &a.id, crit);
                } else {
                    s.game.adv_revoke(id, &a.id, crit);
                }
            }
            for _ in 0..rng.next(4) {
                let ev = event(&mut rng, &shapes, &all_words, y);
                if let Some(e) = s.game.entities.get_mut(id) {
                    push(e, ev);
                }
            }
        }
        s.game.advancements_tick();
        s.drain();
        let log = SHADOW.with(|x| std::mem::take(x.borrow_mut().as_mut().expect("shadow log")));
        for (at, id, old, new) in log {
            assert_eq!(new, old, "player {id} at tick {at}");
            judged += 1;
            granted += new.len();
            placed += new.iter().filter(|h| places.contains(h)).count();
            seen.extend(new.into_iter().map(|(a, _)| a));
        }
    }
    SHADOW.with(|x| *x.borrow_mut() = None);
    println!(
        "{judged} judgements, {granted} grants of {} advancements alike, {placed} by location",
        seen.len()
    );
    assert!(
        judged > 5000 && granted > 500 && seen.len() > 100 && placed > 50,
        "play must reach many criteria"
    );
}
