// The blocks that golems and withers are built from.

use crate::level::{Dir, Pos};
use crate::state;
use crate::ticking::in_tag;

/// Something that comes alive from blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    /// A snow golem.
    Snow,
    /// An iron golem.
    Iron,
    /// A copper golem.
    Copper,
    /// A wither.
    Wither,
}

/// Where the blocks of a build stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    origin: Pos,
    right: Pos,
    up: Pos,
    /// Direction across the build.
    pub forwards: Dir,
}

impl Found {
    /// Position of a column and of a row counted from the top.
    pub fn at(&self, x: i32, y: i32) -> Pos {
        let of = |i: usize| self.origin[i] - self.up[i] * y + self.right[i] * x;
        [of(0), of(1), of(2)]
    }
}

fn cross(a: Pos, b: Pos) -> Pos {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl Build {
    // Rows from the top with heads, bodies and air.
    fn rows(self) -> &'static [&'static [u8]] {
        match self {
            Build::Snow => &[b"^", b"#", b"#"],
            Build::Iron => &[b"~^~", b"###", b"~#~"],
            Build::Copper => &[b"^", b"#"],
            Build::Wither => &[b"^^^", b"###", b"~#~"],
        }
    }

    fn is_body(self, s: u32) -> bool {
        match self {
            Build::Snow => state::is(s, "minecraft:snow_block"),
            Build::Iron => state::is(s, "minecraft:iron_block"),
            Build::Copper => in_tag(s, "minecraft:copper"),
            Build::Wither => in_tag(s, "minecraft:wither_summon_base_blocks"),
        }
    }

    /// True for a block that can be the head.
    pub fn is_head(self, s: u32) -> bool {
        let name = state::name(s);
        if self == Build::Wither {
            return matches!(
                name,
                "minecraft:wither_skeleton_skull" | "minecraft:wither_skeleton_wall_skull"
            );
        }
        matches!(
            name,
            "minecraft:carved_pumpkin" | "minecraft:jack_o_lantern"
        )
    }

    /// Looks for the build in every direction from a position.
    pub fn find(self, block: &dyn Fn(Pos) -> u32, near: Pos) -> Option<Found> {
        self.search(block, near, &|s| self.is_head(s))
    }

    /// Looks for a build that only misses its head.
    pub fn find_base(self, block: &dyn Fn(Pos) -> u32, near: Pos) -> Option<Found> {
        self.search(block, near, &|_| true)
    }

    fn search(
        self,
        block: &dyn Fn(Pos) -> u32,
        near: Pos,
        head: &dyn Fn(u32) -> bool,
    ) -> Option<Found> {
        let rows = self.rows();
        let size = rows.len().max(rows[0].len()) as i32;
        let fits = |f: &Found| {
            (0..).zip(rows).all(|(y, row)| {
                (0..).zip(*row).all(|(x, want)| {
                    let s = block(f.at(x, y));
                    match want {
                        b'^' => head(s),
                        b'#' => self.is_body(s),
                        _ => state::is_air(s),
                    }
                })
            })
        };
        for i in 0..size * size * size {
            let d = [i % size, i / size % size, i / (size * size)];
            let origin = [near[0] + d[0], near[1] + d[1], near[2] + d[2]];
            for forwards in Dir::ALL {
                for up in Dir::ALL {
                    if up == forwards || up == forwards.opposite() {
                        continue;
                    }
                    let found = Found {
                        origin,
                        right: cross(forwards.step(), up.step()),
                        up: up.step(),
                        forwards,
                    };
                    if fits(&found) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    /// Every position of a build with its air.
    pub fn cells(self, found: &Found) -> Vec<Pos> {
        let rows = self.rows();
        let (width, height) = (rows[0].len() as i32, rows.len() as i32);
        (0..width)
            .flat_map(|x| (0..height).map(move |y| (x, y)))
            .map(|(x, y)| found.at(x, y))
            .collect()
    }
}
