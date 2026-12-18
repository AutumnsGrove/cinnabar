//! The layout: where the doors are and which cells can be walked on.
//!
//! This is the stand-in for `layout.png` ingestion (milestone 5), settled as O11: a sitting
//! declares its doors as rectangles and supplies a walkable mask, and C6 checks that they agree.
//! The mask is a layer *behind* the paint, which is what "walkable cells in the mask behind it"
//! in `SPEC.md` means, so a door is judged by the mask cells under its own rectangle.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::hash::sha256_hex;

/// A door, as a rectangle in canvas pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub doors: Vec<Door>,
    /// One string per canvas row, one character per pixel: `.` walkable, `#` blocked. Text
    /// rather than numbers so a layout can be drawn by hand and diffed by eye.
    pub walkable: Vec<String>,
}

impl Layout {
    pub fn from_json(text: &str) -> Result<Layout> {
        serde_json::from_str(text).map_err(|e| Error::json("layout is not valid JSON", e))
    }

    /// Check the layout fits a canvas. Done once, up front, so the gate can index the mask
    /// without a bounds question and a malformed layout is an error rather than a quiet pass.
    pub fn check(&self, width: u32, height: u32) -> Result<()> {
        if self.walkable.len() != height as usize {
            return Err(Error::Canvas(format!(
                "layout has {} mask rows for a canvas {height} tall",
                self.walkable.len()
            )));
        }
        for (y, row) in self.walkable.iter().enumerate() {
            if row.len() != width as usize || !row.bytes().all(|b| b == b'.' || b == b'#') {
                return Err(Error::Canvas(format!(
                    "mask row {y} must be {width} characters of `.` or `#`"
                )));
            }
        }
        for (i, door) in self.doors.iter().enumerate() {
            // u64 so a huge `x + w` is an error and not an overflow.
            let fits = door.w > 0
                && door.h > 0
                && u64::from(door.x) + u64::from(door.w) <= u64::from(width)
                && u64::from(door.y) + u64::from(door.h) <= u64::from(height);
            if !fits {
                return Err(Error::Canvas(format!(
                    "door {i} does not fit a {width}x{height} canvas"
                )));
            }
        }
        Ok(())
    }

    /// Whether the mask says `(x, y)` can be walked on. Off the mask is not walkable.
    pub fn is_walkable(&self, x: u32, y: u32) -> bool {
        self.walkable
            .get(y as usize)
            .and_then(|row| row.as_bytes().get(x as usize))
            .is_some_and(|&b| b == b'.')
    }

    /// A hash of the layout, logged at the start of a sitting like the brief's (K20).
    pub fn hash(&self) -> String {
        // Struct fields serialise in declaration order, so this string is stable.
        // The old name stays in the prefix on purpose (K54): existing logs hash with it.
        let canonical = serde_json::to_string(self).unwrap_or_default();
        sha256_hex(&[b"ochre-layout-v1\0", canonical.as_bytes()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        Layout::from_json(
            "{\"doors\":[{\"x\":1,\"y\":0,\"w\":2,\"h\":1}],\"walkable\":[\"#..#\",\"####\"]}",
        )
        .unwrap()
    }

    #[test]
    fn reads_the_mask_with_dot_walkable_and_hash_blocked() {
        let l = layout();
        assert!(l.is_walkable(1, 0));
        assert!(!l.is_walkable(0, 0));
        assert!(!l.is_walkable(1, 1));
        assert!(!l.is_walkable(9, 9), "off the mask is not walkable");
    }

    #[test]
    fn accepts_a_layout_that_fits_and_refuses_ones_that_do_not() {
        assert!(layout().check(4, 2).is_ok());
        assert!(layout().check(4, 3).is_err(), "wrong row count");
        assert!(layout().check(5, 2).is_err(), "wrong row width");

        let mut bad_char = layout();
        bad_char.walkable[0] = "#.x#".into();
        assert!(bad_char.check(4, 2).is_err());

        let mut outside = layout();
        outside.doors[0].x = 3;
        assert!(outside.check(4, 2).is_err(), "door runs off the canvas");

        let mut empty = layout();
        empty.doors[0].w = 0;
        assert!(empty.check(4, 2).is_err());
    }

    #[test]
    fn the_hash_changes_when_a_door_or_the_mask_does() {
        let mut moved = layout();
        moved.doors[0].x = 0;
        let mut blocked = layout();
        blocked.walkable[0] = "####".into();
        assert_ne!(layout().hash(), moved.hash());
        assert_ne!(layout().hash(), blocked.hash());
    }
}
