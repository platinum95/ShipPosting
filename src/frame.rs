//! A black and white image. Every output shows exactly these pixels.

use std::convert::Infallible;

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;

/// `BinaryColor::On` is black ink and `Off` is white paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    width: u32,
    height: u32,
    /// Rows of whole bytes, leftmost pixel in the highest bit, 1 for ink.
    bits: Vec<u8>,
}

impl Frame {
    /// The panel, held upright.
    pub const WIDTH: u32 = 480;
    pub const HEIGHT: u32 = 800;

    /// A blank frame the size of the panel.
    pub fn new() -> Self {
        Self::with_size(Self::WIDTH, Self::HEIGHT)
    }

    pub fn with_size(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            bits: vec![0; (width.div_ceil(8) * height) as usize],
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn bits(&self) -> &[u8] {
        &self.bits
    }

    /// Turned a quarter anticlockwise, so that the top edge ends up on the left.
    pub fn rotated_left(&self) -> Self {
        let mut rotated = Self::with_size(self.height, self.width);
        let row_bytes = rotated.width.div_ceil(8) as usize;
        for (i, _) in self.pixels().enumerate().filter(|(_, ink)| *ink) {
            let (x, y) = (i % self.width as usize, i / self.width as usize);
            let row = self.width as usize - 1 - x;
            rotated.bits[row * row_bytes + y / 8] |= 0x80 >> (y % 8);
        }
        rotated
    }

    /// Whether each pixel is ink, row by row from the top left.
    pub fn pixels(&self) -> impl Iterator<Item = bool> + '_ {
        let row_bytes = self.width.div_ceil(8) as usize;
        self.bits
            .chunks(row_bytes)
            .flat_map(|row| (0..self.width as usize).map(|x| row[x / 8] & (0x80 >> (x % 8)) != 0))
    }
}

impl Default for Frame {
    fn default() -> Self {
        Self::new()
    }
}

impl OriginDimensions for Frame {
    fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }
}

impl DrawTarget for Frame {
    type Color = BinaryColor;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Infallible>
    where
        I: IntoIterator<Item = Pixel<BinaryColor>>,
    {
        for Pixel(point, color) in pixels {
            if !self.bounding_box().contains(point) {
                continue;
            }
            let (x, y) = (point.x as u32, point.y as u32);
            let byte = &mut self.bits[(y * self.width.div_ceil(8) + x / 8) as usize];
            let mask = 0x80 >> (x % 8);
            match color {
                BinaryColor::On => *byte |= mask,
                BinaryColor::Off => *byte &= !mask,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_and_clips() {
        let mut frame = Frame::with_size(10, 2);
        let points = [(0, 0), (9, 1), (10, 0), (-1, 0), (0, 2)];
        frame
            .draw_iter(points.map(|(x, y)| Pixel(Point::new(x, y), BinaryColor::On)))
            .unwrap();
        assert_eq!(frame.bits(), [0b1000_0000, 0, 0, 0b0100_0000]);
        let ink: Vec<usize> = frame
            .pixels()
            .enumerate()
            .filter_map(|(i, ink)| ink.then_some(i))
            .collect();
        assert_eq!(ink, [0, 19]);
    }

    #[test]
    fn rotates_left() {
        let ink = |frame: &Frame| -> Vec<(usize, usize)> {
            let width = frame.width() as usize;
            let pixels = frame.pixels().enumerate();
            pixels
                .filter_map(|(i, ink)| ink.then_some((i % width, i / width)))
                .collect()
        };
        let mut frame = Frame::new();
        // An L in the top left corner, so that a mirrored result differs too.
        let points = [(0, 0), (0, 1), (0, 2), (1, 2)];
        frame
            .draw_iter(points.map(|(x, y)| Pixel(Point::new(x, y), BinaryColor::On)))
            .unwrap();
        let rotated = frame.rotated_left();
        assert_eq!((rotated.width(), rotated.height()), (800, 480));
        assert_eq!(ink(&rotated), [(2, 478), (0, 479), (1, 479), (2, 479)]);
        let full_turn = rotated.rotated_left().rotated_left().rotated_left();
        assert_eq!(full_turn, frame);
    }

    #[test]
    fn panel_frame_is_48000_bytes() {
        assert_eq!(Frame::new().bits().len(), 48_000);
    }
}
