// Criteria of one trigger grouped by the ids they need, so judging only looks at likely ones.

use super::facts::{Arg, Event};
use super::pred::{Cx, Need, TriggerP, norm};
use std::collections::HashMap;

/// Criteria grouped by an id, with those not narrowed down by it.
#[derive(Default)]
struct Ids {
    open: Vec<u32>,
    by_id: HashMap<String, Vec<u32>>,
}

impl Ids {
    fn put(&mut self, i: u32, ids: Option<Vec<String>>) {
        match ids {
            None => self.open.push(i),
            Some(ids) => ids
                .into_iter()
                .for_each(|id| self.by_id.entry(id).or_default().push(i)),
        }
    }

    fn of_id(&self, id: &str, out: &mut Vec<u32>) {
        let hit = if id.contains(':') {
            self.by_id.get(id)
        } else {
            self.by_id.get(&norm(id))
        };
        out.extend(hit.into_iter().flatten());
    }
}

/// Criteria that need the first value of one name.
struct ByArg {
    key: String,
    all: Vec<u32>,
    strs: Ids,
    item: Ids,
    items: Ids,
}

/// The compiled criteria of one trigger in registry order, with the index over them.
pub(super) struct Table {
    pub preds: Vec<Option<TriggerP>>,
    open: Vec<u32>,
    by_arg: Vec<ByArg>,
    biome: Ids,
}

impl Table {
    pub(super) fn new(preds: Vec<Option<TriggerP>>) -> Table {
        let (mut open, mut by_arg, mut biome) = (Vec::new(), Vec::<ByArg>::new(), Ids::default());
        for (i, p) in preds.iter().enumerate() {
            let i = i as u32;
            // A criterion that is not there never holds.
            let Some(p) = p else { continue };
            match p.need() {
                None => open.push(i),
                Some(Need::Biome(ids)) => biome.put(i, Some(ids)),
                Some(Need::Arg {
                    key,
                    str_ids,
                    item_ids,
                    items_ids,
                }) => {
                    let at = match by_arg.iter().position(|a| a.key == key) {
                        Some(at) => at,
                        None => {
                            by_arg.push(ByArg {
                                key,
                                all: Vec::new(),
                                strs: Ids::default(),
                                item: Ids::default(),
                                items: Ids::default(),
                            });
                            by_arg.len() - 1
                        }
                    };
                    let a = &mut by_arg[at];
                    a.all.push(i);
                    a.strs.put(i, str_ids);
                    a.item.put(i, item_ids);
                    a.items.put(i, items_ids);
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

    /// The criteria that can hold for an event in registry order, none for every one.
    pub(super) fn candidates(&self, cx: &Cx, ev: &Event) -> Option<Vec<u32>> {
        if self.by_arg.is_empty() && self.biome.by_id.is_empty() {
            return None;
        }
        let mut out = self.open.clone();
        for a in &self.by_arg {
            // Like the checks, only the first value of a name counts and a missing one fails.
            match ev.args.iter().find(|(n, _)| *n == a.key).map(|(_, v)| v) {
                None => {}
                Some(Arg::Str(s)) => {
                    out.extend(&a.strs.open);
                    a.strs.of_id(s, &mut out);
                }
                Some(Arg::Item(it)) => {
                    out.extend(&a.item.open);
                    if !it.is_empty() {
                        a.item.of_id(&it.id, &mut out);
                    }
                }
                Some(Arg::Items(list)) => {
                    out.extend(&a.items.open);
                    for it in list.iter().filter(|it| !it.is_empty()) {
                        a.items.of_id(&it.id, &mut out);
                    }
                }
                Some(_) => out.extend(&a.all),
            }
        }
        if !self.biome.by_id.is_empty() {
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
