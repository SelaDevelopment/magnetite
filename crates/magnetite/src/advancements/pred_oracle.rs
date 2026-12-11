// The JSON interpreter the compiled predicates replaced, kept as the oracle of their test.

use super::facts::{Arg, DmgF, EntF, Event, ItemF};
use crate::game::Game;
use magnetite_command::cond::in_tag;
use magnetite_command::util::nbt_to_json;
use serde_json::Value;

/// What conditions can look at.
pub(crate) struct Cx<'a> {
    pub game: &'a Game,
    pub player: &'a EntF,
    pub dim: &'a str,
}

#[derive(Clone, Copy, Default)]
struct Subject<'a> {
    this: Option<&'a EntF>,
    origin: Option<[f64; 3]>,
    state: Option<u32>,
    tool: Option<&'a ItemF>,
}

fn norm(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

fn split_id(s: &str) -> (&str, &str) {
    s.split_once(':').unwrap_or(("minecraft", s))
}

// Same as comparing both normalized ids, without building strings.
fn same_id(a: &str, b: &str) -> bool {
    split_id(a) == split_id(b)
}

fn air() -> ItemF {
    ItemF {
        id: "minecraft:air".into(),
        ..Default::default()
    }
}

// An id, a tag or a list of them against one id.
fn id_match(v: &Value, id: &str, kind: &str) -> bool {
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(t) => in_tag(kind, t, id),
            None => same_id(s, id),
        },
        Value::Array(a) => a.iter().any(|x| id_match(x, id, kind)),
        _ => false,
    }
}

fn range(v: &Value, x: f64) -> bool {
    match v {
        Value::Number(n) => n.as_f64() == Some(x),
        Value::Object(o) => {
            o.get("min").and_then(Value::as_f64).is_none_or(|m| x >= m)
                && o.get("max").and_then(Value::as_f64).is_none_or(|m| x <= m)
        }
        _ => false,
    }
}

// Every part of the wanted value is in the actual one.
fn subset(want: &Value, have: &Value) -> bool {
    match (want, have) {
        (Value::Object(w), Value::Object(h)) => w
            .iter()
            .all(|(k, v)| h.get(k).is_some_and(|x| subset(v, x))),
        (Value::Array(w), Value::Array(h)) => {
            w.len() == h.len() && w.iter().zip(h).all(|(a, b)| subset(a, b))
        }
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::String(a), Value::String(b)) => same_id(a, b),
        (a, b) => a == b,
    }
}

fn enchant_levels(it: &ItemF, key: &str) -> Vec<(String, i64)> {
    match it.comps.get(key) {
        Some(magnetite_nbt::Tag::Compound(c)) => c
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_i64()?)))
            .collect(),
        _ => Vec::new(),
    }
}

fn item_pred(v: &Value, it: &ItemF) -> bool {
    let Some(o) = v.as_object() else {
        return v.is_null();
    };
    for (k, w) in o {
        let ok = match k.as_str() {
            "items" => id_match(w, &it.id, "item") && !it.is_empty(),
            "count" => range(w, f64::from(it.count)),
            "components" => {
                let have = nbt_to_json(&magnetite_nbt::Tag::Compound(it.comps.clone()));
                w.as_object().is_none_or(|m| {
                    m.iter()
                        .all(|(ck, cv)| have.get(norm(ck)).is_some_and(|x| subset(cv, x)))
                })
            }
            "predicates" => w.as_object().is_none_or(|m| {
                m.iter().all(|(pk, pv)| match pk.as_str() {
                    "minecraft:enchantments" | "minecraft:stored_enchantments" => {
                        let have = enchant_levels(it, pk);
                        pv.as_array().is_none_or(|a| {
                            a.iter().all(|p| {
                                have.iter().any(|(e, l)| {
                                    p.get("enchantments")
                                        .is_none_or(|w| id_match(w, e, "enchantment"))
                                        && p.get("levels").is_none_or(|r| range(r, *l as f64))
                                })
                            })
                        })
                    }
                    "minecraft:damage" => {
                        let d = it
                            .comps
                            .get("minecraft:damage")
                            .and_then(magnetite_nbt::Tag::as_i64)
                            .unwrap_or(0);
                        pv.get("damage").is_none_or(|r| range(r, d as f64))
                    }
                    _ => false,
                })
            }),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn block_at(cx: &Cx, pos: [f64; 3]) -> Option<u32> {
    cx.game.cmd_block([
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ])
}

fn block_pred(v: &Value, state: Option<u32>) -> bool {
    let Some(state) = state else {
        return false;
    };
    let name = magnetite_block::state::name(state);
    if let Some(b) = v.get("blocks")
        && !id_match(b, name, "block")
    {
        return false;
    }
    if let Some(Value::Object(st)) = v.get("state") {
        for (k, w) in st {
            let have = magnetite_block::state::prop(state, k);
            let ok = match w {
                Value::String(s) => have == Some(s.as_str()),
                Value::Bool(b) => have == Some(if *b { "true" } else { "false" }),
                Value::Object(r) => have.and_then(|h| h.parse::<f64>().ok()).is_some_and(|n| {
                    r.get("min").and_then(Value::as_f64).is_none_or(|m| n >= m)
                        && r.get("max").and_then(Value::as_f64).is_none_or(|m| n <= m)
                }),
                _ => false,
            };
            if !ok {
                return false;
            }
        }
    }
    true
}

fn location_pred(cx: &Cx, v: &Value, pos: [f64; 3]) -> bool {
    let Some(o) = v.as_object() else {
        return v.is_null();
    };
    let ipos = [
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ];
    for (k, w) in o {
        let ok = match k.as_str() {
            "biomes" => cx
                .game
                .cmd_biome_at(ipos)
                .is_some_and(|b| id_match(w, &b, "worldgen/biome")),
            "structures" => super::structure_at(cx.game, w, ipos),
            "dimension" => w.as_str().is_some_and(|d| same_id(d, cx.dim)),
            "position" => ["x", "y", "z"]
                .iter()
                .enumerate()
                .all(|(i, a)| w.get(a).is_none_or(|r| range(r, pos[i]))),
            "block" => block_pred(w, block_at(cx, pos)),
            "fluid" => {
                use magnetite_data::blocks::{Fluid, fluid};
                let f = block_at(cx, pos).map_or(Fluid::None, fluid);
                w.get("fluids").is_none_or(|x| {
                    let n = match f {
                        Fluid::Water => "minecraft:water",
                        Fluid::Lava => "minecraft:lava",
                        _ => "minecraft:empty",
                    };
                    id_match(x, n, "fluid")
                })
            }
            "can_see_sky" => {
                let top = cx
                    .game
                    .cmd_height("motion_blocking", ipos[0], ipos[2])
                    .unwrap_or(0);
                w.as_bool() == Some(ipos[1] >= top)
            }
            "smokey" => {
                let smoke = (1..=5).any(|d| {
                    block_at(cx, [pos[0], pos[1] - f64::from(d), pos[2]]).is_some_and(|s| {
                        magnetite_block::state::name(s) == "minecraft:campfire"
                            && magnetite_block::state::prop(s, "lit") == Some("true")
                    })
                });
                w.as_bool() == Some(smoke)
            }
            "light" => true,
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn entity_pred(cx: &Cx, v: &Value, e: &EntF) -> bool {
    let Some(o) = v.as_object() else {
        return v.is_null();
    };
    for (k, w) in o {
        let key = k.strip_prefix("minecraft:").unwrap_or(k);
        let ok = match key {
            "entity_type" => id_match(w, &e.kind, "entity_type"),
            "location" => location_pred(cx, w, e.pos),
            "flags" => w.as_object().is_none_or(|m| {
                m.iter().all(|(fk, fv)| {
                    let have = match fk.as_str() {
                        "is_baby" => e.baby,
                        "is_on_fire" => e.on_fire,
                        "is_sneaking" => e.sneaking,
                        "is_sprinting" => e.sprinting,
                        "is_on_ground" => e.on_ground,
                        _ => false,
                    };
                    fv.as_bool() == Some(have)
                })
            }),
            "equipment" => w.as_object().is_none_or(|m| {
                m.iter().all(|(slot, p)| {
                    let it = e.equipment.get(slot.as_str()).cloned().unwrap_or_else(air);
                    item_pred(p, &it)
                })
            }),
            "components" => w.as_object().is_none_or(|m| {
                m.iter().all(|(ck, cv)| {
                    ck.ends_with("/variant")
                        && e.nbt
                            .get("variant")
                            .and_then(magnetite_nbt::Tag::as_str)
                            .is_some_and(|have| cv.as_str().is_some_and(|c| same_id(c, have)))
                })
            }),
            "vehicle" => e.vehicle.as_ref().is_some_and(|ve| entity_pred(cx, w, ve)),
            "passenger" => e.passengers.iter().any(|k| {
                w.get("minecraft:entity_type")
                    .is_none_or(|t| id_match(t, k, "entity_type"))
            }),
            "distance" => {
                let d = [
                    e.pos[0] - cx.player.pos[0],
                    e.pos[1] - cx.player.pos[1],
                    e.pos[2] - cx.player.pos[2],
                ];
                let horiz = (d[0] * d[0] + d[2] * d[2]).sqrt();
                let abs = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                w.as_object().is_none_or(|m| {
                    m.iter().all(|(dk, r)| match dk.as_str() {
                        "absolute" => range(r, abs),
                        "horizontal" => range(r, horiz),
                        "x" => range(r, d[0].abs()),
                        "y" => range(r, d[1].abs()),
                        "z" => range(r, d[2].abs()),
                        _ => false,
                    })
                })
            }
            "stepping_on" => location_pred(cx, w, [e.pos[0], (e.pos[1] - 0.2).floor(), e.pos[2]]),
            "effects" => w.as_object().is_none_or(|m| {
                m.iter().all(|(en, r)| {
                    e.effects.iter().any(|(n, amp, dur)| {
                        same_id(n, en)
                            && r.get("amplifier").is_none_or(|x| range(x, f64::from(*amp)))
                            && r.get("duration").is_none_or(|x| range(x, f64::from(*dur)))
                    })
                })
            }),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn conditions(cx: &Cx, v: &Value, s: &Subject) -> bool {
    match v {
        Value::Null => true,
        Value::Array(a) => a.iter().all(|c| conditions(cx, c, s)),
        Value::Object(o) => {
            let ty = o
                .get("condition")
                .or_else(|| o.get("type"))
                .and_then(Value::as_str)
                .map_or("", |t| t.strip_prefix("minecraft:").unwrap_or(t));
            let terms = |k: &str| o.get(k).and_then(Value::as_array);
            match ty {
                "entity_properties" => {
                    let who = o.get("entity").and_then(Value::as_str).unwrap_or("this");
                    let ent = match who {
                        "this" | "interacting_entity" | "target_entity" => s.this,
                        _ => None,
                    };
                    match (ent, o.get("predicate")) {
                        (Some(e), Some(p)) => entity_pred(cx, p, e),
                        (Some(_), None) => true,
                        _ => false,
                    }
                }
                "location_check" => {
                    let Some(origin) = s.origin else {
                        return false;
                    };
                    let off = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                    let at = [
                        origin[0] + off("offsetX"),
                        origin[1] + off("offsetY"),
                        origin[2] + off("offsetZ"),
                    ];
                    o.get("predicate").is_none_or(|p| location_pred(cx, p, at))
                }
                "match_block" => block_pred(&Value::Object(o.clone()), s.state),
                "match_tool" => match (o.get("predicate"), s.tool) {
                    (Some(p), Some(t)) => item_pred(p, t),
                    (Some(p), None) => item_pred(p, &air()),
                    (None, _) => true,
                },
                "block_state_property" => {
                    let want = o.get("block").and_then(Value::as_str);
                    let st = s.state;
                    let name_ok = match (want, st) {
                        (Some(b), Some(st)) => norm(b) == magnetite_block::state::name(st),
                        _ => false,
                    };
                    name_ok
                        && o.get("properties")
                            .and_then(Value::as_object)
                            .is_none_or(|m| {
                                m.iter().all(|(k, w)| {
                                    st.and_then(|st| magnetite_block::state::prop(st, k))
                                        == w.as_str()
                                })
                            })
                }
                "all_of" => terms("terms").is_none_or(|t| t.iter().all(|c| conditions(cx, c, s))),
                "any_of" | "alternative" => {
                    terms("terms").is_some_and(|t| t.iter().any(|c| conditions(cx, c, s)))
                }
                "inverted" => o.get("term").is_none_or(|t| !conditions(cx, t, s)),
                "random_chance" => {
                    let p = o.get("chance").and_then(Value::as_f64).unwrap_or(1.0);
                    magnetite_entity::entity_rng().next_double() < p
                }
                "killed_by_player" => true,
                "weather_check" => {
                    let w = cx.game.world.weather;
                    let (raining, thunder) = (w.is_raining(), w.is_thundering());
                    o.get("raining")
                        .and_then(Value::as_bool)
                        .is_none_or(|r| r == raining)
                        && o.get("thundering")
                            .and_then(Value::as_bool)
                            .is_none_or(|r| r == thunder)
                }
                "reference" => {
                    let id = norm(o.get("name").and_then(Value::as_str).unwrap_or(""));
                    let p = cx
                        .game
                        .world
                        .cmd
                        .library
                        .json
                        .get("predicate")
                        .and_then(|m| m.get(&id))
                        .cloned()
                        .or_else(|| {
                            magnetite_data::files::data_json(&format!(
                                "predicate/{}.json",
                                id.strip_prefix("minecraft:").unwrap_or(&id)
                            ))
                        });
                    p.is_some_and(|p| conditions(cx, &p, s))
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// One loot condition about a subject.
pub(crate) fn condition(
    cx: &Cx,
    v: &Value,
    this: Option<&EntF>,
    origin: Option<[f64; 3]>,
    state: Option<u32>,
    tool: Option<&ItemF>,
) -> bool {
    conditions(
        cx,
        v,
        &Subject {
            this,
            origin,
            state,
            tool,
        },
    )
}

// Every predicate of the list needs an entity that satisfies it.
fn ents_match(cx: &Cx, v: &Value, list: &[EntF]) -> bool {
    let one = |p: &Value| {
        list.iter().any(|e| {
            conditions(
                cx,
                p,
                &Subject {
                    this: Some(e),
                    origin: Some(e.pos),
                    ..Default::default()
                },
            )
        })
    };
    match v {
        Value::Array(a) => a.iter().all(one),
        other => one(other),
    }
}

fn distance_pred(v: &Value, a: [f64; 3], b: [f64; 3]) -> bool {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let horiz = (d[0] * d[0] + d[2] * d[2]).sqrt();
    let abs = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    v.as_object().is_none_or(|m| {
        m.iter().all(|(dk, r)| match dk.as_str() {
            "absolute" => range(r, abs),
            "horizontal" => range(r, horiz),
            "x" => range(r, d[0].abs()),
            "y" => range(r, d[1].abs()),
            "z" => range(r, d[2].abs()),
            _ => false,
        })
    })
}

fn ent_opt(cx: &Cx, p: &Value, e: Option<&EntF>) -> bool {
    match e {
        Some(e) => conditions(
            cx,
            p,
            &Subject {
                this: Some(e),
                origin: Some(e.pos),
                ..Default::default()
            },
        ),
        None => p.is_null(),
    }
}

fn damage_pred(cx: &Cx, v: &Value, d: &DmgF) -> bool {
    let Some(o) = v.as_object() else {
        return v.is_null();
    };
    o.iter().all(|(k, w)| match k.as_str() {
        "dealt" => range(w, d.dealt),
        "taken" => range(w, d.taken),
        "blocked" => w.as_bool() == Some(d.blocked),
        "source_entity" => ent_opt(cx, w, d.source_f.as_ref()),
        "type" => w.as_object().is_none_or(|t| {
            t.iter().all(|(tk, tv)| match tk.as_str() {
                "tags" => tv.as_array().is_none_or(|tags| {
                    tags.iter().all(|tag| {
                        let id = tag.get("id").and_then(Value::as_str).unwrap_or("");
                        let want = tag.get("expected").and_then(Value::as_bool).unwrap_or(true);
                        in_tag("damage_type", id, &d.kind) == want
                    })
                }),
                "source_entity" => ent_opt(cx, tv, d.source_f.as_ref()),
                "direct_entity" => ent_opt(cx, tv, d.direct_f.as_ref()),
                "is_direct" => tv.as_bool() == Some(d.source == d.direct),
                _ => false,
            })
        }),
        _ => false,
    })
}

// Whether a sculk catalyst sits within eight blocks of a point.
fn catalyst_near(cx: &Cx, pos: [f64; 3]) -> bool {
    let c = [
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ];
    for x in c[0] - 8..=c[0] + 8 {
        for y in c[1] - 8..=c[1] + 8 {
            for z in c[2] - 8..=c[2] + 8 {
                let (dx, dy, dz) = (
                    f64::from(x) + 0.5 - pos[0],
                    f64::from(y) + 0.5 - pos[1],
                    f64::from(z) + 0.5 - pos[2],
                );
                if dx * dx + dy * dy + dz * dz <= 64.0
                    && cx.game.cmd_block([x, y, z]).is_some_and(|s| {
                        magnetite_block::state::name(s) == "minecraft:sculk_catalyst"
                    })
                {
                    return true;
                }
            }
        }
    }
    false
}

fn str_match(key: &str, v: &Value, have: &str) -> bool {
    let kind = match key {
        "blocks" | "block" => "block",
        "entity_type" => "entity_type",
        _ => "",
    };
    id_match(v, have, kind)
}

/// Whether the conditions of a criterion hold for an event.
pub(crate) fn trigger_matches(cx: &Cx, cond: &Value, ev: &Event) -> bool {
    let Some(o) = cond.as_object() else {
        return true;
    };
    let arg = |k: &str| ev.args.iter().find(|(n, _)| *n == k).map(|(_, a)| a);
    if ev.trigger == "minecraft:kill_mob_near_sculk_catalyst"
        && !matches!(arg("entity"), Some(Arg::Entity(e)) if catalyst_near(cx, e.pos))
    {
        return false;
    }
    for (k, v) in o {
        let ok = match k.as_str() {
            "player" => conditions(
                cx,
                v,
                &Subject {
                    this: Some(cx.player),
                    origin: Some(cx.player.pos),
                    ..Default::default()
                },
            ),
            "effects" => entity_pred(cx, &serde_json::json!({ "effects": v }), cx.player),
            "state" => match arg("block_state") {
                Some(Arg::Loc(l)) => block_pred(&serde_json::json!({ "state": v }), Some(l.state)),
                _ => false,
            },
            "distance" if arg("distance").is_none() => match arg("start_position") {
                Some(Arg::Pos(s)) => distance_pred(v, *s, cx.player.pos),
                _ => false,
            },
            "start_position" => match arg(k) {
                Some(Arg::Pos(s)) => location_pred(cx, v, *s),
                _ => false,
            },
            "killing_blow" => match arg(k) {
                Some(Arg::Dmg(d)) => damage_pred(cx, &serde_json::json!({ "type": v }), d),
                _ => false,
            },
            "damage" => match arg(k) {
                Some(Arg::Dmg(d)) => damage_pred(cx, v, d),
                _ => false,
            },
            "slots" => v.as_object().is_none_or(|m| {
                m.iter().all(|(sk, r)| match arg(&format!("slots_{sk}")) {
                    Some(Arg::Num(n)) => range(r, *n),
                    _ => false,
                })
            }),
            _ => match arg(k) {
                Some(Arg::Entity(e)) => conditions(
                    cx,
                    v,
                    &Subject {
                        this: Some(e),
                        origin: Some(e.pos),
                        ..Default::default()
                    },
                ),
                Some(Arg::Loc(l)) => conditions(
                    cx,
                    v,
                    &Subject {
                        this: Some(cx.player),
                        origin: Some([
                            f64::from(l.pos[0]) + 0.5,
                            f64::from(l.pos[1]) + 0.5,
                            f64::from(l.pos[2]) + 0.5,
                        ]),
                        state: Some(l.state),
                        tool: l.tool.as_ref(),
                    },
                ),
                Some(Arg::Item(i)) => item_pred(v, i),
                Some(Arg::Items(list)) => match v {
                    Value::Array(preds) => {
                        let mut left: Vec<&Value> = preds.iter().collect();
                        for it in list {
                            left.retain(|p| !item_pred(p, it));
                        }
                        left.is_empty()
                    }
                    other => list.iter().any(|i| item_pred(other, i)),
                },
                Some(Arg::Ents(list)) => ents_match(cx, v, list),
                Some(Arg::Num(n)) => range(v, *n),
                Some(Arg::Str(s)) => str_match(k, v, s),
                Some(
                    Arg::Pos(_) | Arg::Dmg(_) | Arg::EntId(_) | Arg::EntIds(_) | Arg::Player(_),
                )
                | None => false,
            },
        };
        if !ok {
            return false;
        }
    }
    true
}
