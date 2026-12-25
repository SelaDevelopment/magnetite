// A plain template piece with its place settings.

use crate::structure::geom::{BoundingBox, Direction, Mirror, Pos, Rotation};
use crate::structure::template::Template;
use crate::structure::{Piece, PieceData};
use std::sync::{Arc, Mutex};

/// Which blocks of the template are skipped on placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ignore {
    /// Skips structure blocks only.
    StructureBlock,
    /// Skips structure blocks and air.
    StructureAndAir,
}

/// Piece specific settings used when placing.
#[derive(Debug, Clone)]
pub enum Special {
    /// Nothing special.
    None,
    /// Ruined portal settings.
    Portal {
        /// Vertical placement name.
        placement: String,
        /// Cold biome.
        cold: bool,
        mossiness: f32,
        air_pocket: bool,
        overgrown: bool,
        vines: bool,
        /// Replace with blackstone.
        blackstone: bool,
    },
    /// Ocean ruin settings.
    OceanRuin {
        /// Warm biome variant.
        warm: bool,
        /// Large ruin.
        large: bool,
    },
    /// Shipwreck settings.
    Shipwreck {
        /// Beached variant.
        beached: bool,
    },
    /// End city piece.
    EndCity(bool),
    /// Nether fossil that may add a dried ghast.
    NetherFossil,
    /// Igloo piece.
    Igloo,
    /// Woodland mansion piece.
    Mansion,
}

/// Data needed to place a template piece.
#[derive(Debug, Clone)]
pub struct TemplatePiece {
    /// Template name.
    pub template: String,
    /// Position of the template origin.
    pub pos: Pos,
    pub rotation: Rotation,
    pub mirror: Mirror,
    /// Rotation pivot.
    pub pivot: Pos,
    /// Block skipping mode.
    pub ignore: Ignore,
    /// True when waterlogging is ignored.
    pub liquid_ignore: bool,
    /// Extra settings such as integrity for ocean ruins.
    pub integrity: Option<f32>,
    /// Piece specific settings.
    pub special: Special,
    /// Height chosen on first placement.
    pub adjusted: Arc<Mutex<Option<i32>>>,
}

impl TemplatePiece {
    // True once the first placement chose the height.
    pub(in crate::structure) fn begun(&self) -> bool {
        self.adjusted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Piece with default settings.
    pub fn new(template: &str, pos: Pos, rotation: Rotation) -> TemplatePiece {
        TemplatePiece {
            template: template.to_owned(),
            pos,
            rotation,
            mirror: Mirror::None,
            pivot: (0, 0, 0),
            ignore: Ignore::StructureAndAir,
            liquid_ignore: false,
            integrity: None,
            special: Special::None,
            adjusted: Arc::new(Mutex::new(None)),
        }
    }

    /// Bounding box of the placed template.
    pub fn bounding_box(&self) -> BoundingBox {
        match Template::load(&self.template) {
            Some(t) => t.bounding_box(self.pos, self.rotation, self.pivot, self.mirror),
            None => BoundingBox::of_pos(self.pos),
        }
    }

    /// Wraps into a generic piece.
    pub fn into_piece(self, kind: &'static str) -> Piece {
        Piece {
            kind,
            bbox: self.bounding_box(),
            orientation: Some(Direction::North),
            gen_depth: 0,
            data: PieceData::Template(Arc::new(self)),
        }
    }
}
