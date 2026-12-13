// Raw noise columns used by structure placement.

use crate::generator::WorldGenerator;
use crate::terrain::NoiseColumn;

/// One column of the noise with solid cells unresolved.
pub struct Column(NoiseColumn);

impl Column {
    /// True when the noise left the cell solid.
    pub fn is_solid(&self, y: i32) -> bool {
        self.0.is_solid(y)
    }

    /// True when the noise left the cell empty.
    pub fn is_empty(&self, y: i32) -> bool {
        self.0.is_empty(y)
    }
}

/// Computes the noise column at a position.
pub fn column(g: &WorldGenerator, x: i32, z: i32) -> Column {
    Column(g.base_column(x, z))
}
