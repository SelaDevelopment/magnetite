// Lodestone compasses lose their target when the lodestone is gone, like LodestoneTracker.tick.

use crate::game::Game;
use magnetite_inventory::stack;
use magnetite_protocol::packets::play::SetPlayerInventory;
use magnetite_protocol::types::{ComponentValue, LodestoneTracker};

impl Game {
    /// Checks the tracked lodestones of the compasses in every player inventory.
    pub(crate) fn compass_tick(&mut self) {
        let Some(compass) = magnetite_data::registries::ITEM.id("minecraft:compass") else {
            return;
        };
        let ids: Vec<i32> = self.views.keys().copied().collect();
        for id in ids {
            let dim = self.dim_of(id);
            let Some(p) = self.ent(id).and_then(|e| e.player()) else {
                continue;
            };
            let lost: Vec<usize> = p
                .inventory
                .slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.item == compass as i32)
                .filter_map(|(i, s)| match stack::component(s, "lodestone_tracker") {
                    Some(ComponentValue::Lodestone(LodestoneTracker {
                        target: Some(g),
                        tracked: true,
                    })) if g.dimension == crate::dimension::name(dim) => {
                        let pos = [g.pos.x, g.pos.y, g.pos.z];
                        (!self.lodestone_at(dim, pos)).then_some(i)
                    }
                    _ => None,
                })
                .collect();
            for i in lost {
                let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) else {
                    break;
                };
                let mut s = p.inventory.slots[i].clone();
                stack::set_component(
                    &mut s,
                    "lodestone_tracker",
                    ComponentValue::Lodestone(LodestoneTracker {
                        target: None,
                        tracked: true,
                    }),
                );
                p.inventory.slots[i] = s.clone();
                p.host.inventory.lock()[i] = s.clone();
                p.link.send(&SetPlayerInventory {
                    slot: i as i32,
                    item: s,
                });
            }
        }
    }

    // A lodestone point of interest, true while its chunk is not loaded since it cannot be checked.
    fn lodestone_at(&self, dim: u8, pos: [i32; 3]) -> bool {
        if !crate::dimension::in_build_height(dim, pos[1]) {
            return false;
        }
        let cpos = crate::dimension::chunk_of(pos);
        if !self
            .chunk_map_of(dim)
            .is_some_and(|m| m.contains_key(&cpos))
        {
            return true;
        }
        self.pois_of(dim).is_some_and(|p| {
            p.in_chunk(cpos)
                .iter()
                .any(|r| r.pos == pos && r.kind.name == "minecraft:lodestone")
        })
    }
}
