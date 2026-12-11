// Plugin events of entities joining a world, like Paper addFreshEntity. Saved ones fire none.

use crate::game::GameEntity;
use magnetite_entity::projectile_hooks::{self as hooks, Named};
use parking_lot::Mutex;
use std::cell::Cell;
use std::convert::Infallible;

thread_local! {
    // Saved entities loading on this thread.
    static LOADING: Cell<u32> = const { Cell::new(0) };
}

// Projectiles whose launch event already ran where a player threw them.
static ASKED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// Asks plugins about a thrown projectile before the item is used. True when cancelled.
pub(crate) fn launch_now(e: &magnetite_entity::Entity<Infallible>) -> bool {
    if !hooks::launch_listening() {
        return false;
    }
    let shooter = e.thing().and_then(|t| t.owner);
    if hooks::launch(Named::of(e), shooter) {
        return true;
    }
    let mut asked = ASKED.lock();
    // Throws that never reached the world are forgotten after a while.
    if asked.len() >= 4096 {
        asked.clear();
    }
    asked.push(e.id);
    false
}

// True when the launch event of a projectile already ran, forgetting it.
fn asked_before(id: i32) -> bool {
    let mut asked = ASKED.lock();
    match asked.iter().position(|&x| x == id) {
        Some(i) => {
            asked.swap_remove(i);
            true
        }
        None => false,
    }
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

/// True for entity types whose adds fire their own event in place of the spawn event.
pub(crate) fn own_event(kind: &str) -> bool {
    kind == "minecraft:item" || hooks::is_projectile(kind)
}

/// Asks plugins about a fresh item or projectile. False when cancelled, a changed stack applies.
pub(crate) fn admit(e: &mut GameEntity) -> bool {
    if LOADING.with(Cell::get) > 0 {
        return true;
    }
    if e.kind.name == "minecraft:item" {
        let verdict = match e.item() {
            Some(i) => hooks::item_spawn(Named::of(e), &i.stack),
            None => return true,
        };
        return match verdict {
            None => false,
            Some(Some(stack)) => {
                e.set_item_stack(stack);
                true
            }
            Some(None) => true,
        };
    }
    if hooks::is_projectile(e.kind.name) && hooks::launch_listening() {
        if asked_before(e.id) {
            return true;
        }
        let shooter = e.thing().and_then(|t| t.owner);
        return !hooks::launch(Named::of(e), shooter);
    }
    true
}
