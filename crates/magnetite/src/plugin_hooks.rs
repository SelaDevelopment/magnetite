// Game side of the plugin hooks in magnetite-entity.

use magnetite_entity::plugin_hooks::{self as hooks, PluginHooks};
use parking_lot::Mutex;

// Records of batched events.
static BATCH: Mutex<Vec<(u16, Vec<u8>)>> = Mutex::new(Vec::new());

/// Connects the hooks of block and entity code to the bridge.
pub(crate) fn install() {
    hooks::set_plugin_hooks(PluginHooks {
        listening: crate::plugin_events::listening,
        needs_result,
        fire,
        queue,
        dim: crate::plugin_events::current_dim,
    });
}

fn needs_result(kind: u16) -> bool {
    crate::plugin_events::flags(kind) & 4 != 0
}

fn fire(kind: u16, payload: Vec<u8>) -> Option<Vec<u8>> {
    crate::plugin_events::fire_payload(kind, &payload)
}

fn queue(kind: u16, record: Vec<u8>) {
    BATCH.lock().push((kind, record));
}

/// Asks plugins whether fire may light at a block. True when cancelled.
pub(crate) fn ignite(
    entities: &mut magnetite_entity::Store<crate::game::GameEntity>,
    pos: [i32; 3],
    cause: i32,
    by: Option<i32>,
) -> bool {
    if !hooks::listening(hooks::ids::BLOCK_IGNITE) {
        return false;
    }
    let who = by.and_then(|id| {
        let e = entities.get(id)?;
        Some(magnetite_block::plugin::Who {
            id,
            kind: e.kind.name,
            pos: [e.pos.x, e.pos.y, e.pos.z],
        })
    });
    magnetite_block::plugin::ignite(pos, cause, None, who)
}

/// Sends the queued records as one batch event. Runs in the main window.
pub(crate) fn flush() {
    if !crate::plugin_events::on_main() {
        return;
    }
    let records = std::mem::take(&mut *BATCH.lock());
    if records.is_empty() {
        return;
    }
    let mut w = magnetite_jvm::wire::WireWriter::new();
    w.int(records.len() as i32);
    for (kind, r) in &records {
        w.int(i32::from(*kind)).bytes(r);
    }
    crate::plugin_events::fire_payload(magnetite_jvm::events::BATCH, &w.finish());
}

#[cfg(test)]
#[path = "tile_state_tests.rs"]
mod tile_state_tests;

#[cfg(test)]
#[path = "life_hook_tests.rs"]
mod life_hook_tests;
#[cfg(test)]
#[path = "ride_end_tests.rs"]
mod ride_end_tests;
#[cfg(test)]
#[path = "work_event_tests.rs"]
mod work_event_tests;

#[cfg(test)]
mod tests {
    use magnetite_entity::plugin_hooks::ids;
    use magnetite_jvm::events as ev;

    #[test]
    fn hook_ids_match_the_bridge_ids() {
        let pairs = [
            (ids::BLOCK_SPREAD, ev::BLOCK_SPREAD),
            (ids::BLOCK_FORM, ev::BLOCK_FORM),
            (ids::BLOCK_GROW, ev::BLOCK_GROW),
            (ids::BLOCK_FADE, ev::BLOCK_FADE),
            (ids::BLOCK_IGNITE, ev::BLOCK_IGNITE),
            (ids::BLOCK_PHYSICS, ev::BLOCK_PHYSICS),
            (ids::BLOCK_DISPENSE, ev::BLOCK_DISPENSE),
            (ids::BLOCK_FERTILIZE, ev::BLOCK_FERTILIZE),
            (ids::BLOCK_CAN_BUILD, ev::BLOCK_CAN_BUILD),
            (ids::FLUID_LEVEL, ev::FLUID_LEVEL),
            (ids::SPONGE_ABSORB, ev::SPONGE_ABSORB),
            (ids::MOISTURE_CHANGE, ev::MOISTURE_CHANGE),
            (ids::NOTE_PLAY, ev::NOTE_PLAY),
            (ids::ENTITY_TARGET, ev::ENTITY_TARGET),
            (ids::ENTITY_CHANGE_BLOCK, ev::ENTITY_CHANGE_BLOCK),
            (ids::REGAIN_HEALTH, ev::REGAIN_HEALTH),
            (ids::SHOOT_BOW, ev::SHOOT_BOW),
            (ids::PROJECTILE_LAUNCH, ev::PROJECTILE_LAUNCH),
            (ids::PROJECTILE_HIT, ev::PROJECTILE_HIT),
            (ids::ENTITY_TELEPORT, ev::ENTITY_TELEPORT),
            (ids::COMBUST, ev::COMBUST),
            (ids::POTION_EFFECT, ev::POTION_EFFECT),
            (ids::POTION_SPLASH, ev::POTION_SPLASH),
            (ids::BREED_TAME, ev::BREED_TAME),
            (ids::ITEM_SPAWN, ev::ITEM_SPAWN),
            (ids::ITEM_DESPAWN, ev::ITEM_DESPAWN),
            (ids::ITEM_MERGE, ev::ITEM_MERGE),
            (ids::EXPLOSION_PRIME, ev::EXPLOSION_PRIME),
            (ids::MOB_ITEM, ev::MOB_ITEM),
            (ids::AIR_CHANGE, ev::AIR_CHANGE),
            (ids::VILLAGER_TRADE, ev::VILLAGER_TRADE),
            (ids::TRANSFORM, ev::TRANSFORM),
            (ids::VEHICLE, ev::VEHICLE),
            (ids::VEHICLE_MOVE, ev::VEHICLE_MOVE),
            (ids::HANGING, ev::HANGING),
            (ids::WEATHER, ev::WEATHER),
            (ids::WORLD_CHANGE, ev::WORLD_CHANGE),
            (ids::SERVER_PING, ev::SERVER_PING),
            (ids::RAID, ev::RAID),
            (ids::BATCH, ev::BATCH),
            (ids::LOOT_GENERATE, ev::LOOT_GENERATE),
            (ids::ITEM_FRAME, ev::ITEM_FRAME),
            (ids::POSE, ev::POSE),
        ];
        for (a, b) in pairs {
            assert_eq!(a, b);
        }
    }

    // The bridge compares its own table with the same rows.
    #[test]
    fn the_hook_table_matches_the_documentation() {
        let docs = include_str!("../../../docs/src/architecture/jvm-abi.md");
        for (at, &(name, id)) in ids::TABLE.iter().enumerate() {
            assert_eq!(id, ev::END + at as u16, "{name} follows the one before");
            assert!(
                usize::from(id) < magnetite_jvm::EVENT_KINDS,
                "{name} has a flag"
            );
            let row = format!("| {id} | {} |", name.replace('_', "")).to_lowercase();
            let listed = docs.lines().any(|l| l.to_lowercase().starts_with(&row));
            assert!(listed, "{name} has a row");
        }
    }
}
