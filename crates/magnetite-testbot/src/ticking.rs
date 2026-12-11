// Block use helpers for tests of the living world.

use crate::Bot;
use anyhow::Result;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{EntityHand, UseItem, UseItemOn};
use magnetite_protocol::types::BlockPos;

impl Bot {
    /// Uses the main hand item on a face of a block.
    pub async fn use_item_on(&mut self, pos: [i32; 3], face: i32, click: [f32; 3]) -> Result<()> {
        let p = UseItemOn {
            hand: 0,
            pos: BlockPos {
                x: pos[0],
                y: pos[1],
                z: pos[2],
            },
            face,
            click_x: click[0],
            click_y: click[1],
            click_z: click[2],
            inside: false,
            world_border: false,
            sequence: 1,
        };
        self.w.push_raw(&p.to_bytes());
        self.w.flush().await?;
        Ok(())
    }

    /// Uses the main hand item in the air, aimed with the current view.
    pub async fn use_item(&mut self) -> Result<()> {
        let p = UseItem {
            hand: EntityHand::Main,
            sequence: 2,
            yaw: self.yaw,
            pitch: self.pitch,
        };
        self.w.push_raw(&p.to_bytes());
        self.w.flush().await?;
        Ok(())
    }
}
