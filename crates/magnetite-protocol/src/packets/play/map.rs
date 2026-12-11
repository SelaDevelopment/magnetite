// Map item data.

use super::rid;
use crate::samples::{Sample, add};
use crate::types::ByteArray;
use crate::{Decode, DecodeResult, Encode, packet, read_varint, write_varint};
use magnetite_data::packets::play::clientbound as cb;
use magnetite_text::Component;

/// Map marker.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MapDecoration {
    /// Map decoration type registry id.
    #[mc(varint)]
    pub kind: i32,
    /// X on the map.
    pub x: i8,
    /// Y on the map.
    pub y: i8,
    /// Rotation from 0 to 15.
    pub rotation: i8,
    /// Label.
    pub name: Option<Component>,
}

/// Changed rectangle of map colors.
#[derive(Debug, Clone, PartialEq)]
pub struct MapColorPatch {
    /// Width, never zero.
    pub width: u8,
    pub height: u8,
    pub start_x: u8,
    pub start_y: u8,
    /// Color ids.
    pub colors: ByteArray,
}

/// Map contents.
#[derive(Debug, Clone, PartialEq)]
pub struct MapItemData {
    pub map_id: i32,
    /// Zoom level.
    pub scale: i8,
    /// Map is locked.
    pub locked: bool,
    /// Markers, none to leave unchanged.
    pub decorations: Option<Vec<MapDecoration>>,
    /// Color changes.
    pub color_patch: Option<MapColorPatch>,
}

impl Encode for MapItemData {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.map_id);
        self.scale.encode(w);
        self.locked.encode(w);
        self.decorations.encode(w);
        match &self.color_patch {
            Some(p) => {
                p.width.encode(w);
                p.height.encode(w);
                p.start_x.encode(w);
                p.start_y.encode(w);
                p.colors.encode(w);
            }
            None => w.push(0),
        }
    }
}

impl Decode for MapItemData {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let map_id = read_varint(r)?;
        let scale = i8::decode(r)?;
        let locked = bool::decode(r)?;
        let decorations = Decode::decode(r)?;
        let width = u8::decode(r)?;
        let color_patch = if width == 0 {
            None
        } else {
            Some(MapColorPatch {
                width,
                height: u8::decode(r)?,
                start_x: u8::decode(r)?,
                start_y: u8::decode(r)?,
                colors: ByteArray::decode(r)?,
            })
        };
        Ok(Self {
            map_id,
            scale,
            locked,
            decorations,
            color_patch,
        })
    }
}
packet!(MapItemData, Play, Clientbound, cb::MAP_ITEM_DATA);

pub(crate) fn samples(out: &mut Vec<Sample>) {
    use magnetite_data::registries as reg;
    let _id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    let marker = MapDecoration {
        kind: rid(&reg::MAP_DECORATION_TYPE, "minecraft:player"),
        x: 10,
        y: -20,
        rotation: 8,
        name: Some(Component::text("Home")),
    };
    add(
        out,
        "play/map_item_data",
        MapItemData {
            map_id: 5,
            scale: 2,
            locked: false,
            decorations: Some(vec![
                marker.clone(),
                MapDecoration {
                    name: None,
                    rotation: 0,
                    ..marker
                },
            ]),
            color_patch: Some(MapColorPatch {
                width: 2,
                height: 2,
                start_x: 4,
                start_y: 6,
                colors: ByteArray(vec![1, 2, 3, 4]),
            }),
        },
    );
    add(
        out,
        "play/map_item_data_bare",
        MapItemData {
            map_id: 300,
            scale: 0,
            locked: true,
            decorations: None,
            color_patch: None,
        },
    );
}
