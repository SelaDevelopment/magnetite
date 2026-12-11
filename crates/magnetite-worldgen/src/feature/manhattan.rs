// Positions within a box ordered by manhattan distance like vanilla.

use super::pos::{Pos, p};

/// Iterator over positions by growing manhattan distance.
pub struct Manhattan {
    o: Pos,
    reach: (i32, i32, i32),
    max_depth: i32,
    depth: i32,
    max_x: i32,
    max_y: i32,
    x: i32,
    y: i32,
    z_mirror: bool,
    cursor: Pos,
}

/// Creates the iterator for a box of reaches around an origin.
pub fn within_box_manhattan(o: Pos, rx: i32, ry: i32, rz: i32) -> Manhattan {
    Manhattan {
        o,
        reach: (rx, ry, rz),
        max_depth: rx + ry + rz,
        depth: 0,
        max_x: 0,
        max_y: 0,
        x: 0,
        y: 0,
        z_mirror: false,
        cursor: o,
    }
}

impl Iterator for Manhattan {
    type Item = Pos;
    fn next(&mut self) -> Option<Pos> {
        if self.z_mirror {
            self.z_mirror = false;
            self.cursor.z = self.o.z - (self.cursor.z - self.o.z);
            return Some(self.cursor);
        }
        let mut found = None;
        while found.is_none() {
            if self.y > self.max_y {
                self.x += 1;
                if self.x > self.max_x {
                    self.depth += 1;
                    if self.depth > self.max_depth {
                        return None;
                    }
                    self.max_x = self.reach.0.min(self.depth);
                    self.x = -self.max_x;
                }
                self.max_y = self.reach.1.min(self.depth - self.x.abs());
                self.y = -self.max_y;
            }
            let (xx, yy) = (self.x, self.y);
            let zz = self.depth - xx.abs() - yy.abs();
            if zz <= self.reach.2 {
                self.z_mirror = zz != 0;
                self.cursor = p(self.o.x + xx, self.o.y + yy, self.o.z + zz);
                found = Some(self.cursor);
            }
            self.y += 1;
        }
        found
    }
}
