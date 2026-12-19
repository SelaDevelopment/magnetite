// Plugin events of entities joining a world. Saved ones fire none.

use crate::game::GameEntity;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::fresh::{self, Fresh};
use magnetite_entity::mob_hooks::dragon_phase_listening;
use magnetite_entity::projectile_hooks as hooks;
use magnetite_entity::{Ext, spawned, unspawned, vehicle_events};
use std::cell::Cell;

thread_local! {
    // Saved entities loading on this thread.
    static LOADING: Cell<u32> = const { Cell::new(0) };
}

/// Asks plugins about a thrown projectile before the item is used. None when it does not fly.
pub(crate) fn launch_now(mut e: Fresh) -> Option<Fresh> {
    e.birth.asked = true;
    if !hooks::launch_listening() {
        return Some(e);
    }
    let shooter = e.thing().and_then(|t| t.owner);
    let (e, denied) = fresh::show(None, e, |shot| hooks::launch(shot, shooter))?;
    if denied {
        crate::fresh::forget(e.id);
        return None;
    }
    Some(e)
}

/// Keeps entity adds on this thread quiet while it lives.
pub(crate) struct Loading;

impl Drop for Loading {
    fn drop(&mut self) {
        LOADING.with(|l| l.set(l.get().saturating_sub(1)));
    }
}

/// Marks saved entities loading until the guard drops.
pub(crate) fn loading() -> Loading {
    LOADING.with(|l| l.set(l.get() + 1));
    Loading
}

// Event an entity fires when it joins.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Event {
    Item,
    Launch,
    Vehicle,
    Bolt,
    Spawn,
}

fn event_of<P>(e: &magnetite_entity::Entity<P>) -> Event {
    if e.item().is_some() {
        Event::Item
    } else if hooks::is_projectile(e.kind.name) {
        Event::Launch
    } else if matches!(e.ext(), Some(Ext::Boat(_) | Ext::Cart(_))) {
        Event::Vehicle
    } else if e.kind.name == "minecraft:lightning_bolt" {
        Event::Bolt
    } else {
        Event::Spawn
    }
}

// True when some plugin listens to the event.
fn listening(event: Event) -> bool {
    match event {
        Event::Item => hooks::item_spawn_listening(),
        Event::Launch => hooks::launch_listening(),
        Event::Vehicle => vehicle_events::listening(),
        Event::Bolt => crate::world_events::lightning_listening(),
        Event::Spawn => crate::plugin_events::spawn_listening() || dragon_phase_listening(),
    }
}

// Why a bolt strikes in the words of the lightning event.
fn bolt_cause(reason: SpawnReason) -> &'static str {
    match reason {
        SpawnReason::Command
        | SpawnReason::Custom
        | SpawnReason::Spawner
        | SpawnReason::Trap
        | SpawnReason::Trident
        | SpawnReason::Enchantment => reason.name(),
        _ => "UNKNOWN",
    }
}

/// Asks plugins about an entity that is about to join a world. None when it does not.
pub(crate) fn ask(mut e: Fresh, dim: u8) -> Option<Fresh> {
    if e.birth.asked {
        return Some(e);
    }
    e.birth.asked = true;
    match event_of(&e) {
        Event::Item => {
            let stack = e.item()?.stack.clone();
            let (mut e, verdict) =
                fresh::show(Some(dim), e, |item| hooks::item_spawn(item, &stack))?;
            let Some(changed) = verdict else {
                crate::fresh::forget(e.id);
                return None;
            };
            if let Some(stack) = changed {
                e.set_item_stack(stack);
            }
            Some(e)
        }
        Event::Launch => launch_now(e),
        Event::Vehicle => {
            let id = e.id;
            let e = vehicle_events::create_fresh(e);
            if e.is_none() {
                crate::fresh::forget(id);
            }
            e
        }
        Event::Bolt => {
            let cause = bolt_cause(e.birth.heard());
            let cancelled = crate::world_events::lightning(dim, e.id, e.pos.to_array(), cause);
            (!cancelled).then_some(e)
        }
        Event::Spawn => {
            let reason = e.birth.heard();
            match e.birth.trial.take() {
                Some(at) => crate::plugin_events::spawned_by(e, dim, reason, at).ok(),
                None => crate::plugin_events::spawn(e, reason, Some(dim)),
            }
        }
    }
}

/// Asks plugins about an entity the game adds. None when it does not join.
pub(crate) fn admit(mut e: GameEntity, dim: u8) -> Option<GameEntity> {
    if e.is_player() || e.birth.asked {
        return Some(e);
    }
    if LOADING.with(Cell::get) > 0 || !listening(event_of(&e)) {
        e.birth.asked = true;
        return Some(e);
    }
    ask(unspawned(e)?, dim).map(spawned)
}
