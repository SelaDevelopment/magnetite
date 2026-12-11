#![doc = "Interaction helpers for the headless bot, digging, placing and using items."]

use crate::Bot;
use anyhow::Result;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{PlayerAction, SetCarriedItem, UseItem, UseItemOn};
use magnetite_protocol::types::BlockPos;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

static SEQUENCE: AtomicI32 = AtomicI32::new(1);

fn next_sequence() -> i32 {
    SEQUENCE.fetch_add(1, Ordering::Relaxed)
}

fn block_pos(p: [i32; 3]) -> BlockPos {
    BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

impl Bot {
    /// Sends a player action packet about a block, with a fresh sequence.
    pub async fn dig_action(&mut self, action: i32, pos: [i32; 3], face: u8) -> Result<()> {
        let p = PlayerAction {
            action,
            pos: block_pos(pos),
            face,
            sequence: next_sequence(),
        };
        self.w.push_raw(&p.to_bytes());
        self.w.flush().await?;
        Ok(())
    }

    /// Starts digging a block.
    pub async fn start_dig(&mut self, pos: [i32; 3], face: u8) -> Result<()> {
        self.dig_action(0, pos, face).await
    }

    /// Reports that digging finished on the client.
    pub async fn stop_dig(&mut self, pos: [i32; 3], face: u8) -> Result<()> {
        self.dig_action(3, pos, face).await
    }

    /// Cancels digging.
    pub async fn abort_dig(&mut self, pos: [i32; 3], face: u8) -> Result<()> {
        self.dig_action(2, pos, face).await
    }

    /// Uses the item in a hand on the middle of a block face.
    pub async fn use_on(&mut self, pos: [i32; 3], face: i32, hand: i32) -> Result<()> {
        let (x, y, z) = match face {
            0 => (0.5, 0.0, 0.5),
            1 => (0.5, 1.0, 0.5),
            2 => (0.5, 0.5, 0.0),
            3 => (0.5, 0.5, 1.0),
            4 => (0.0, 0.5, 0.5),
            _ => (1.0, 0.5, 0.5),
        };
        let p = UseItemOn {
            hand,
            pos: block_pos(pos),
            face,
            click_x: x,
            click_y: y,
            click_z: z,
            inside: false,
            world_border: false,
            sequence: next_sequence(),
        };
        self.w.push_raw(&p.to_bytes());
        self.w.flush().await?;
        Ok(())
    }

    /// Uses the item in a hand in the air.
    pub async fn use_in_air(&mut self, hand: i32) -> Result<()> {
        let p = UseItem {
            hand: if hand == 0 {
                magnetite_protocol::packets::play::EntityHand::Main
            } else {
                magnetite_protocol::packets::play::EntityHand::Off
            },
            sequence: next_sequence(),
            yaw: self.yaw,
            pitch: self.pitch,
        };
        self.w.push_raw(&p.to_bytes());
        self.w.flush().await?;
        Ok(())
    }

    /// Selects a hotbar slot.
    pub async fn select_slot(&mut self, slot: i16) -> Result<()> {
        self.w.push_raw(&SetCarriedItem { slot }.to_bytes());
        self.w.flush().await?;
        Ok(())
    }

    /// Lets the server tick a number of times.
    pub async fn ticks(&mut self, n: u32) -> Result<()> {
        for _ in 0..n {
            self.poll_for(Duration::from_millis(50)).await?;
        }
        Ok(())
    }

    /// Polls until a block update for a position matches, true when it did within the time.
    pub async fn wait_block(
        &mut self,
        pos: [i32; 3],
        want: impl Fn(i32) -> bool,
        within: Duration,
    ) -> Result<bool> {
        let end = std::time::Instant::now() + within;
        while std::time::Instant::now() < end {
            if self.blocks.get(&pos).is_some_and(|&s| want(s)) {
                return Ok(true);
            }
            self.poll_for(Duration::from_millis(50)).await?;
        }
        Ok(self.blocks.get(&pos).is_some_and(|&s| want(s)))
    }
}
