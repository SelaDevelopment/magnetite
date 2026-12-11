#![doc = "Container helpers for the headless bot, opening menus, clicking slots and reading contents."]

use crate::Bot;
use anyhow::Result;
use magnetite_data::packets::play;
use magnetite_protocol::packets::play::{
    ContainerClick, ContainerClose, ContainerSetContent, ContainerSetData, ContainerSetSlot,
    OpenScreen, SetCursorItem, UpdateRecipes, UseItemOn,
};
use magnetite_protocol::types::{BlockPos, HashedStack, ItemStack};
use magnetite_protocol::{Decode, Packet};
use std::collections::HashMap;
use std::time::Duration;

/// Container facts the bot has seen.
#[derive(Debug, Default, Clone)]
pub struct ContainerSeen {
    /// Window id and menu type of the last opened screen.
    pub open: Option<(i32, i32)>,
    /// Slots per window id as the server last told.
    pub slots: HashMap<i32, Vec<ItemStack>>,
    /// Latest state id per window.
    pub state: HashMap<i32, i32>,
    /// Stack on the cursor.
    pub carried: ItemStack,
    /// Windows the server closed.
    pub closed: Vec<i32>,
    /// Recipe book add packets received.
    pub recipe_adds: usize,
    /// Villager offers of the last merchant screen.
    pub offers: Vec<magnetite_protocol::types::MerchantOffer>,
    /// Container properties per window id and property id.
    pub data: HashMap<i32, HashMap<i32, i32>>,
    /// Stonecutter options from the recipe update, in server order.
    pub stonecutter: Vec<magnetite_protocol::types::recipe::StonecutterOption>,
}

impl ContainerSeen {
    pub(crate) fn record(&mut self, id: i32, body: &[u8]) {
        let b = &mut &body[..];
        match id {
            play::clientbound::OPEN_SCREEN => {
                if let Ok(o) = OpenScreen::decode(b) {
                    self.open = Some((o.container_id, o.menu));
                }
            }
            play::clientbound::CONTAINER_SET_CONTENT => {
                if let Ok(c) = ContainerSetContent::decode(b) {
                    self.state.insert(c.container_id, c.state_id);
                    self.slots.insert(c.container_id, c.items);
                    self.carried = c.carried;
                }
            }
            play::clientbound::CONTAINER_SET_SLOT => {
                if let Ok(s) = ContainerSetSlot::decode(b) {
                    self.state.insert(s.container_id, s.state_id);
                    let v = self.slots.entry(s.container_id).or_default();
                    let i = s.slot.max(0) as usize;
                    if v.len() <= i {
                        v.resize(i + 1, ItemStack::empty());
                    }
                    v[i] = s.item;
                }
            }
            play::clientbound::SET_CURSOR_ITEM => {
                if let Ok(s) = SetCursorItem::decode(b) {
                    self.carried = s.item;
                }
            }
            play::clientbound::CONTAINER_CLOSE => {
                if let Ok(c) = ContainerClose::decode(b) {
                    self.closed.push(c.container_id);
                    if self.open.is_some_and(|o| o.0 == c.container_id) {
                        self.open = None;
                    }
                }
            }
            play::clientbound::CONTAINER_SET_DATA => {
                if let Ok(d) = ContainerSetData::decode(b) {
                    self.data
                        .entry(d.container_id)
                        .or_default()
                        .insert(i32::from(d.id), i32::from(d.value));
                }
            }
            play::clientbound::UPDATE_RECIPES => {
                if let Ok(u) = UpdateRecipes::decode(b) {
                    self.stonecutter = u.stonecutter;
                }
            }
            play::clientbound::RECIPE_BOOK_ADD => self.recipe_adds += 1,
            play::clientbound::MERCHANT_OFFERS => {
                if let Ok(o) = magnetite_protocol::packets::play::MerchantOffers::decode(b) {
                    self.offers = o.offers;
                }
            }
            _ => {}
        }
    }
}

impl Bot {
    /// A slot of a window as the server last told, empty when unknown.
    pub fn slot(&self, window: i32, slot: usize) -> ItemStack {
        self.containers
            .slots
            .get(&window)
            .and_then(|v| v.get(slot))
            .cloned()
            .unwrap_or_default()
    }

    /// Sends a container click and lets the server answer.
    pub async fn click(&mut self, window: i32, slot: i16, button: i8, input: i32) -> Result<()> {
        let state_id = self.containers.state.get(&window).copied().unwrap_or(0);
        let pkt = ContainerClick {
            container_id: window,
            state_id,
            slot,
            button,
            input,
            changed_slots: Vec::new(),
            carried: if self.containers.carried.is_empty() {
                HashedStack::Empty
            } else {
                HashedStack::Item {
                    item: self.containers.carried.item,
                    count: self.containers.carried.count,
                    components: Default::default(),
                }
            },
        };
        self.w.push_raw(&pkt.to_bytes());
        self.w.flush().await?;
        self.poll_for(Duration::from_millis(250)).await
    }

    /// Closes a window.
    pub async fn close_window(&mut self, window: i32) -> Result<()> {
        let pkt = magnetite_protocol::packets::play::ContainerCloseIn {
            container_id: window,
        };
        self.w.push_raw(&pkt.to_bytes());
        self.w.flush().await?;
        self.poll_for(Duration::from_millis(200)).await
    }

    /// Right clicks a block, such as a chest, with the main hand.
    pub async fn use_block(&mut self, pos: [i32; 3], face: i32) -> Result<()> {
        let pkt = UseItemOn {
            hand: 0,
            pos: BlockPos {
                x: pos[0],
                y: pos[1],
                z: pos[2],
            },
            face,
            click_x: 0.5,
            click_y: 0.5,
            click_z: 0.5,
            inside: false,
            world_border: false,
            sequence: 1,
        };
        self.w.push_raw(&pkt.to_bytes());
        self.w.flush().await?;
        self.poll_for(Duration::from_millis(400)).await
    }
}
