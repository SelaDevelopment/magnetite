// The indexed judgement against the old one over randomized play.

use super::*;
use std::cell::RefCell;

// One judgement.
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
    // The judgement before the index.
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
