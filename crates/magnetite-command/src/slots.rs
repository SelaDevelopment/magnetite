// Slot source arguments of the item and execute commands, like SlotSourceArgument.

use crate::dispatch::CommandError;
use crate::lang::{text, tr};
use crate::server::Server;
use crate::util::{err, failed};
use magnetite_entity::slot_source::{SlotOwner, SlotSource, SlotStore, slot_range};
use magnetite_nbt::Compound;
use serde_json::Value;

/// A parsed slot source argument with the name errors show, like SlotResult.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotArg {
    /// The slot source.
    pub source: SlotSource,
    /// Slot range name or registered id, none for an inline definition.
    pub name: Option<String>,
}

/// Reads a slot source argument, a slot range, a registered id or an inline definition.
pub fn parse(server: &dyn Server, raw: &str) -> Result<SlotArg, CommandError> {
    if let Some(slots) = slot_range(raw) {
        return Ok(SlotArg {
            source: SlotSource::Range {
                source: "container".into(),
                name: raw.into(),
                slots,
            },
            name: Some(raw.into()),
        });
    }
    // Anything that reads as an identifier is a registry id, like the grammar of ResourceOrIdArgument.
    if raw.starts_with(['{', '[', '"', '\'']) {
        let tag = crate::snbt::parse(raw)
            .map_err(|e| failed("argument.resource_or_id.failed_to_parse", text(&e)))?;
        let source = SlotSource::parse(&crate::util::definition_json(&tag))
            .map_err(|e| failed("argument.resource_or_id.failed_to_parse", text(&e)))?;
        return Ok(SlotArg { source, name: None });
    }
    let id = crate::state::normalize(raw);
    if server.cmd().library.json("slot_source", &id).is_none() {
        return Err(tr(
            "argument.resource_or_id.no_such_element",
            vec![text(&id), text("minecraft:slot_source")],
        )
        .into());
    }
    Ok(SlotArg {
        source: SlotSource::Named(id.clone()),
        name: Some(id),
    })
}

/// Checks the source reads only what a command gives, like validateAndGet with the command slot source set.
pub fn validate(server: &dyn Server, arg: &SlotArg) -> Result<(), CommandError> {
    let named = |id: &str| server.cmd().library.json("slot_source", id).cloned();
    let mut params = Vec::new();
    arg.source.params(&named, &mut params);
    if params.iter().any(|p| p != "container" && p != "this") {
        return Err(err("argument.resource.validation_failed"));
    }
    Ok(())
}

/// Slots as a command sees them, the container is the target and this is the source entity.
pub struct CmdStore<'s> {
    /// The game.
    pub server: &'s mut dyn Server,
    /// Owner of the container slots.
    pub container: SlotOwner,
    /// Entity running the command.
    pub this: Option<i32>,
    /// Item modifier the modify mode runs on each stack, with who runs it.
    pub modifier: Option<(&'s Value, &'s crate::selector::Source)>,
}

impl SlotStore for CmdStore<'_> {
    fn get(&self, owner: SlotOwner, slot: i32) -> Option<Compound> {
        self.server.item_slot(owner, slot)
    }

    fn set(&mut self, owner: SlotOwner, slot: i32, item: &Compound) -> bool {
        self.server.set_item_slot(owner, slot, item)
    }

    fn put(&mut self, owner: SlotOwner, slot: i32, item: &Compound) {
        self.server.put_item_slot(owner, slot, item);
    }

    fn owner(&self, source: &str) -> Option<SlotOwner> {
        match source {
            "container" => Some(self.container),
            "this" => self.this.map(SlotOwner::Entity),
            _ => None,
        }
    }

    fn named(&self, id: &str) -> Option<Value> {
        self.server.cmd().library.json("slot_source", id).cloned()
    }

    fn open(&mut self, owner: SlotOwner) {
        self.server.open_slots(owner);
    }

    fn transform(&mut self, item: &mut Compound) {
        if let Some((m, source)) = self.modifier {
            crate::item_cmd::apply_modifier(&*self.server, source, m, item);
        }
    }
}

/// Copies of the stacks a slot source reaches in each owner, empty slots included, like itemCopies.
pub fn copies(
    server: &mut dyn Server,
    this: Option<i32>,
    arg: &SlotArg,
    owners: &[SlotOwner],
) -> Vec<Compound> {
    let mut items = Vec::new();
    for &container in owners {
        let mut store = CmdStore {
            server: &mut *server,
            container,
            this,
            modifier: None,
        };
        let coll = arg.source.provide(&store);
        coll.open(&mut store, false);
        items.extend(coll.copies(&store));
    }
    items
}

/// Number of slots a slot source reaches in each owner, like size.
pub fn count(
    server: &mut dyn Server,
    this: Option<i32>,
    arg: &SlotArg,
    owners: &[SlotOwner],
) -> usize {
    let mut size = 0;
    for &container in owners {
        let mut store = CmdStore {
            server: &mut *server,
            container,
            this,
            modifier: None,
        };
        let coll = arg.source.provide(&store);
        coll.open(&mut store, true);
        size += coll.size(&store);
    }
    size
}
