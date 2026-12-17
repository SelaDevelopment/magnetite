// Lets plugins act on a connection in the configuration phase.

use crate::host::GameHost;
use crate::ui;
use magnetite_data::packets::configuration::clientbound as cb;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::configure::Order;
use magnetite_protocol::packets::config::CustomPayloadOut;
use magnetite_protocol::packets::{
    ClearDialogConfig, ResetChat, ShowDialogConfig, StoreCookieConfig, TransferConfig,
};
use magnetite_protocol::types::ByteArray;
use magnetite_protocol::{Packet, read_varint, write_varint};
use magnetite_text::Component;

/// Host call that acts on a connection in configuration.
pub(crate) const CONFIGURING: i32 = 167;

/// Most bytes of a stored cookie.
const MAX_COOKIE: usize = 5120;

/// What the host call does.
mod sub {
    /// Sends packs, links or report details.
    pub const UI: i32 = 0;
    /// Moves the client to another server.
    pub const TRANSFER: i32 = 1;
    /// Stores a cookie on the client.
    pub const STORE_COOKIE: i32 = 2;
    /// Asks the client for a cookie.
    pub const ASK_COOKIE: i32 = 3;
    /// Ends the connection.
    pub const KICK: i32 = 4;
    /// Sends a plugin message.
    pub const MESSAGE: i32 = 5;
    /// Clears the chat of the client.
    pub const RESET_CHAT: i32 = 6;
    /// Lets a player who came back from the game join again.
    pub const RETURN: i32 = 7;
    /// Shows or closes a dialog.
    pub const DIALOG: i32 = 8;
}

// The configuration copy of a UI packet.
fn ui_packet(kind: i32, data: &[u8]) -> Option<Vec<u8>> {
    let id = match kind {
        ui::kind::PACK_PUSH => cb::RESOURCE_PACK_PUSH,
        ui::kind::PACK_POP => cb::RESOURCE_PACK_POP,
        ui::kind::LINKS => cb::SERVER_LINKS,
        ui::kind::REPORT_DETAILS => cb::CUSTOM_REPORT_DETAILS,
        _ => return None,
    };
    let packet = ui::self_packet(kind, data)?;
    let mut body = packet.as_slice();
    read_varint(&mut body).ok()?;
    let mut out = Vec::with_capacity(packet.len());
    write_varint(&mut out, id);
    out.extend_from_slice(body);
    Some(out)
}

// A dialog goes out whole before the join.
fn dialog_packet(r: &mut WireReader<'_>) -> Option<Vec<u8>> {
    let dialog = match r.int()? {
        0 => return Some(ClearDialogConfig.to_bytes()),
        1 => {
            let key = r.str()?;
            let all = magnetite_data::network::registry("minecraft:dialog")?;
            let entry = all.entries.iter().find(|e| e.id == key)?;
            crate::plugin_client::nbt(&entry.nbt_bytes()?).ok()?
        }
        _ => crate::plugin_client::nbt(r.bytes()?).ok()?,
    };
    Some(ShowDialogConfig { dialog }.to_bytes())
}

fn order(r: &mut WireReader<'_>) -> Option<Order> {
    Some(match r.int()? {
        sub::UI => Order::Send(ui_packet(r.int()?, r.bytes()?)?),
        sub::TRANSFER => Order::Send(
            TransferConfig {
                host: r.str()?.to_owned(),
                port: r.int()?,
                properties: Vec::new(),
            }
            .to_bytes(),
        ),
        sub::STORE_COOKIE => {
            let (key, data) = (r.str()?.to_owned(), r.bytes()?);
            if data.len() > MAX_COOKIE {
                return None;
            }
            let payload = ByteArray(data.to_vec());
            Order::Send(StoreCookieConfig { key, payload }.to_bytes())
        }
        sub::ASK_COOKIE => Order::AskCookie(r.str()?.to_owned()),
        sub::KICK => Order::Kick(Component::from_json_str(r.str()?)),
        sub::MESSAGE => Order::Send(
            CustomPayloadOut {
                channel: r.str()?.to_owned(),
                data: r.bytes()?.to_vec(),
            }
            .to_bytes(),
        ),
        sub::RESET_CHAT => Order::Send(ResetChat.to_bytes()),
        sub::RETURN => Order::Return,
        sub::DIALOG => Order::Send(dialog_packet(r)?),
        _ => return None,
    })
}

impl GameHost {
    /// Acts on a connection in configuration. Writes whether it was still there.
    pub(crate) fn plugin_configuring(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let order = order(r).ok_or(-1)?;
        let sent = self.net.get().is_some_and(|net| net.order(id, order));
        w.int(i32::from(sent));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::decode_exact;
    use magnetite_protocol::packets::ResourcePackPopConfig;
    use uuid::Uuid;

    #[test]
    fn ui_packets_get_their_configuration_id() {
        let mut data = WireWriter::new();
        data.int(1).long(1).long(2);
        let mut body = WireWriter::new();
        body.int(sub::UI)
            .int(ui::kind::PACK_POP)
            .bytes(&data.finish());
        let Some(Order::Send(packet)) = order(&mut WireReader::new(&body.finish())) else {
            panic!("a pack removal is an order");
        };
        let mut b = packet.as_slice();
        assert_eq!(read_varint(&mut b).unwrap(), cb::RESOURCE_PACK_POP);
        let pop: ResourcePackPopConfig = decode_exact(b).unwrap();
        assert_eq!(pop.id, Some(Uuid::from_u64_pair(1, 2)));
        assert!(ui_packet(ui::kind::TITLE, b"{}").is_none(), "play only");
    }

    #[test]
    fn dialogs_go_out_whole_before_the_join() {
        let sent = |build: &dyn Fn(&mut WireWriter)| {
            let mut w = WireWriter::new();
            build(w.int(sub::DIALOG));
            match order(&mut WireReader::new(&w.finish())) {
                Some(Order::Send(packet)) => Some(packet),
                _ => None,
            }
        };
        let id = |packet: &[u8]| read_varint(&mut &packet[..]).unwrap();
        let known = magnetite_data::network::registry("minecraft:dialog").expect("dialogs");
        let key = known.entries[0].id.clone();
        let by_key = sent(&|w| {
            w.int(1).str(&key);
        });
        let by_key = by_key.expect("a dialog of the registry");
        assert_eq!(id(&by_key), cb::SHOW_DIALOG);
        let mut body = by_key.as_slice();
        read_varint(&mut body).unwrap();
        let shown: ShowDialogConfig = decode_exact(body).unwrap();
        assert!(
            shown
                .dialog
                .as_compound()
                .is_some_and(|c| c.contains_key("type"))
        );
        let closed = sent(&|w| {
            w.int(0);
        });
        assert_eq!(id(&closed.expect("a close packet")), cb::CLEAR_DIALOG);
        let unknown = sent(&|w| {
            w.int(1).str("test:missing");
        });
        assert!(unknown.is_none());
    }

    #[test]
    fn broken_orders_are_refused() {
        let mut big = WireWriter::new();
        big.int(sub::STORE_COOKIE)
            .str("a:b")
            .bytes(&vec![0; MAX_COOKIE + 1]);
        assert!(order(&mut WireReader::new(&big.finish())).is_none());
        assert!(order(&mut WireReader::new(&99i32.to_le_bytes())).is_none());
    }
}
