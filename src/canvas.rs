//! The canvas: fixed dimensions, one byte per pixel, and the byte is an index into the palette.
//!
//! Storing indices rather than RGB is what makes the palette a real constraint. A pixel cannot
//! be "nearly" a palette colour; it either names one or it is wrong, and the gate (C1) can count
//! the wrong ones with an integer comparison.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::hash::sha256_hex;

/// A pixel nothing has been painted on. Not a palette colour, and not a C1 failure: a blank
/// canvas is not off-palette, it is empty.
pub const EMPTY: u8 = 255;

/// A guard against a script that asks for a canvas the machine cannot hold. Maps are "larger"
/// but nobody has asked for more than a few thousand pixels on a side.
pub const MAX_SIDE: u32 = 8192;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Canvas {
    pub fn blank(width: u32, height: u32) -> Result<Canvas> {
        check_size(width, height)?;
        Ok(Canvas {
            width,
            height,
            pixels: vec![EMPTY; (width as usize) * (height as usize)],
        })
    }

    /// Build a canvas from existing pixels, for a snapshot read off disk. Nothing here checks
    /// the pixels against a palette: that is the gate's job, and a canvas that fails it must
    /// still be loadable so the gate can say why.
    pub fn from_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Result<Canvas> {
        check_size(width, height)?;
        let expected = (width as usize) * (height as usize);
        if pixels.len() != expected {
            return Err(Error::Canvas(format!(
                "{width}x{height} needs {expected} pixels, found {}",
                pixels.len()
            )));
        }
        Ok(Canvas {
            width,
            height,
            pixels,
        })
    }

    pub fn from_json(text: &str) -> Result<Canvas> {
        // Deserialize first, then run the same length check a hand-built canvas gets.
        let raw: Canvas =
            serde_json::from_str(text).map_err(|e| Error::json("canvas is not valid JSON", e))?;
        Canvas::from_pixels(raw.width, raw.height, raw.pixels)
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| Error::json("cannot encode the canvas", e))
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The position of `(x, y)` in `pixels`, or `None` if it is off the canvas.
    pub fn index(&self, x: u32, y: u32) -> Option<usize> {
        (x < self.width && y < self.height)
            .then(|| (y as usize) * (self.width as usize) + (x as usize))
    }

    pub fn get(&self, x: u32, y: u32) -> Option<u8> {
        self.index(x, y).map(|i| self.pixels[i])
    }

    /// Overwrite one pixel by position and hand back what was there, which is exactly what an
    /// undo needs to put it back.
    pub(crate) fn set_index(&mut self, index: usize, value: u8) -> u8 {
        std::mem::replace(&mut self.pixels[index], value)
    }

    /// Replace every pixel at once, for `flip` and `rotate`, and hand back `(position, old
    /// value)` for just the pixels that changed. That is the same shape every other tool's undo
    /// record has, so one-step undo needs no special case for whole-canvas operations.
    pub(crate) fn replace_pixels(&mut self, new: &[u8]) -> Vec<(usize, u8)> {
        debug_assert_eq!(new.len(), self.pixels.len());
        let mut previous = Vec::new();
        for (index, (&old, &value)) in self.pixels.iter().zip(new).enumerate() {
            if old != value {
                previous.push((index, old));
            }
        }
        self.pixels.copy_from_slice(new);
        previous
    }

    /// Put pixels back as they were. Applied in reverse so a pixel touched twice by one op
    /// ends where it started.
    pub(crate) fn restore(&mut self, previous: &[(usize, u8)]) {
        for &(index, value) in previous.iter().rev() {
            self.pixels[index] = value;
        }
    }

    /// The canvas hash. It covers the size and every pixel and nothing else, so two canvases
    /// with the same hash are the same picture.
    pub fn hash(&self) -> String {
        // The domain separator keeps the old name on purpose (K54): logs already on disk
        // record hashes made with it, and replay recomputes them.
        sha256_hex(&[
            b"ochre-canvas-v1\0",
            &self.width.to_le_bytes(),
            &self.height.to_le_bytes(),
            &self.pixels,
        ])
    }
}

fn check_size(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(Error::Canvas(format!(
            "{width}x{height} is out of range, each side must be 1 to {MAX_SIDE}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_canvas_is_all_empty() {
        let canvas = Canvas::blank(4, 3).unwrap();
        assert_eq!(canvas.pixels().len(), 12);
        assert!(canvas.pixels().iter().all(|&p| p == EMPTY));
    }

    #[test]
    fn index_is_row_major_and_bounded() {
        let canvas = Canvas::blank(4, 3).unwrap();
        assert_eq!(canvas.index(0, 0), Some(0));
        assert_eq!(canvas.index(3, 2), Some(11));
        assert_eq!(canvas.index(4, 0), None);
        assert_eq!(canvas.index(0, 3), None);
    }

    #[test]
    fn hash_changes_with_a_pixel_and_with_the_shape() {
        let a = Canvas::blank(4, 4).unwrap();
        let mut b = a.clone();
        b.set_index(5, 7);
        assert_ne!(a.hash(), b.hash());
        // Same pixel count, different shape: must not collide.
        assert_ne!(
            Canvas::blank(2, 8).unwrap().hash(),
            Canvas::blank(8, 2).unwrap().hash()
        );
    }

    #[test]
    fn restore_undoes_a_change_even_when_a_pixel_was_touched_twice() {
        let mut canvas = Canvas::blank(2, 2).unwrap();
        let before = canvas.hash();
        let previous = vec![(0, canvas.set_index(0, 1)), (0, canvas.set_index(0, 2))];
        canvas.restore(&previous);
        assert_eq!(canvas.hash(), before);
    }

    #[test]
    fn json_round_trips_and_a_short_pixel_list_is_refused() {
        let mut canvas = Canvas::blank(3, 2).unwrap();
        canvas.set_index(4, 9);
        let back = Canvas::from_json(&canvas.to_json().unwrap()).unwrap();
        assert_eq!(back, canvas);
        assert!(Canvas::from_json(r#"{"width":3,"height":2,"pixels":[1,2]}"#).is_err());
    }

    #[test]
    fn absurd_sizes_are_refused() {
        assert!(Canvas::blank(0, 4).is_err());
        assert!(Canvas::blank(MAX_SIDE + 1, 4).is_err());
    }
}
