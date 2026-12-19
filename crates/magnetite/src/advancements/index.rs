// Criteria of one trigger grouped by the ids they need.

use super::facts::{Arg, Event, ItemF};
use super::pred::{Cx, Need, TriggerP, norm};
use std::collections::HashMap;

/// Criteria grouped by an id.
#[derive(Default)]
struct ById(HashMap<String, Vec<u32>>);

impl ById {
    fn put(&mut self, i: u32, ids: Vec<String>) {
        for id in ids {
            self.0.entry(id).or_default().push(i);
        }
    }

    fn of_id(&self, id: &str, out: &mut Vec<u32>) {
        let hit = if id.contains(':') {
            self.0.get(id)
        } else {
            self.0.get(&norm(id))
        };
        out.extend(hit.into_iter().flatten());
    }
}

/// Criteria that need the value of one name.
#[derive(Default)]
struct ByArg {
    key: &'static str,
    all: Vec<u32>,
    ids: ById,
}

/// The compiled criteria of one trigger in registry order.
pub(super) struct Table {
    pub preds: Vec<Option<TriggerP>>,
    open: Vec<u32>,
    by_arg: Vec<ByArg>,
    biome: ById,
}

impl Table {
    pub(super) fn new(preds: Vec<Option<TriggerP>>) -> Table {
        let (mut open, mut by_arg) = (Vec::new(), Vec::<ByArg>::new());
        let mut biome = ById::default();
        for (i, p) in preds.iter().enumerate() {
            let i = i as u32;
            // A criterion that is not there never holds.
            let Some(p) = p else { continue };
            match p.need() {
                None => open.push(i),
                Some(Need::Biome(ids)) => biome.put(i, ids),
                Some(Need::Arg(key, ids)) => {
                    let at = by_arg.iter().position(|a| a.key == key);
                    let at = at.unwrap_or_else(|| {
                        by_arg.push(ByArg {
                            key,
                            ..Default::default()
                        });
                        by_arg.len() - 1
                    });
                    by_arg[at].all.push(i);
                    by_arg[at].ids.put(i, ids);
                }
            }
        }
        Table {
            preds,
            open,
            by_arg,
            biome,
        }
    }

    /// The criteria that can hold for an event in registry order.
    pub(super) fn candidates(&self, cx: &Cx, ev: &Event) -> Option<Vec<u32>> {
        if self.by_arg.is_empty() && self.biome.0.is_empty() {
            return None;
        }
        let mut out = self.open.clone();
        let item = |a: &ByArg, it: &ItemF, out: &mut Vec<u32>| {
            if !it.is_empty() {
                a.ids.of_id(&it.id, out);
            }
        };
        for a in &self.by_arg {
            // Only the first value of a name counts and a missing one fails.
            match ev.args.iter().find(|(n, _)| *n == a.key).map(|(_, v)| v) {
                None => {}
                Some(Arg::Str(s)) => a.ids.of_id(s, &mut out),
                Some(Arg::Item(it)) => item(a, it, &mut out),
                Some(Arg::Items(list)) => list.iter().for_each(|it| item(a, it, &mut out)),
                Some(_) => out.extend(&a.all),
            }
        }
        if !self.biome.0.is_empty() {
            cx.player_biome(|b| {
                if let Some(b) = b {
                    self.biome.of_id(b, &mut out);
                }
            });
        }
        out.sort_unstable();
        out.dedup();
        Some(out)
    }
}
