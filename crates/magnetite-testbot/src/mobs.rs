#![doc = "Mob helpers for the headless bot, using an item on an entity."]

use crate::{Bot, raw};
use anyhow::Result;
use magnetite_data::packets::play;
use magnetite_protocol::Encode;
use magnetite_protocol::packets::play::{EntityHand, Interact};
use magnetite_protocol::types::LpVec3;

impl Bot {
    /// Uses the main hand item on a tracked entity, like a right click.
    pub async fn interact_entity(&mut self, id: i32) -> Result<()> {
        let packet = Interact {
            entity_id: id,
            hand: EntityHand::Main,
            location: LpVec3::default(),
            secondary_action: false,
        };
        self.w
            .push_raw(&raw(play::serverbound::INTERACT, |b| packet.encode(b)));
        self.swing().await
    }
}
