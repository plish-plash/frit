use std::io::{BufRead, Error as IoError, ErrorKind, Seek};

use frit_color::{Rgba, Rgba8Gamma};
use png::*;

/// A position in a bitmap, in pixels.
pub type BitmapPoint = euclid::Point2D<u32, Bitmap>;
/// A size of a bitmap, in pixels.
pub type BitmapSize = euclid::Size2D<u32, Bitmap>;
/// A part of a bitmap, in pixels.
pub type BitmapRect = euclid::Box2D<u32, Bitmap>;

/// Decoded pixels: an 8-bit RGBA image in memory, gamma-encoded (sRGB) with straight alpha, stored row by row.
///
/// Bitmaps have no GPU types. Crates that draw them upload the [`data`](Self::data) to a texture themselves, in an sRGB
/// RGBA format (`Rgba8UnormSrgb` in wgpu). To show one, or an [`Svg`](crate::Svg), make it an [`Image`](crate::Image).
#[derive(Clone)]
pub struct Bitmap {
    size: BitmapSize,
    data: Vec<u8>,
}

impl Bitmap {
    /// Creates a transparent black image.
    pub fn new(width: usize, height: usize) -> Self {
        Bitmap {
            size: BitmapSize::new(width as u32, height as u32),
            data: vec![0; width * height * 4],
        }
    }
    /// Decodes a PNG.
    ///
    /// Every color type is accepted. Greyscale, RGB and paletted images are given an alpha channel (opaque unless the
    /// image has transparency), and grayscale is expanded to RGBA. Bit depths below 8 are expanded to 8, and 16 bits
    /// per channel are reduced to 8.
    pub fn read<R: BufRead + Seek>(reader: R) -> Result<Self, DecodingError> {
        let mut decoder = Decoder::new(reader);
        decoder.set_transformations(Transformations::ALPHA | Transformations::STRIP_16);
        let mut image_reader = decoder.read_info()?;
        let mut data = vec![0; image_reader.output_buffer_size().unwrap()];
        let info = image_reader.next_frame(&mut data)?;
        data.truncate(info.buffer_size());
        assert_eq!(info.bit_depth, BitDepth::Eight);
        match info.color_type {
            ColorType::Rgba => {}
            ColorType::GrayscaleAlpha => {
                data = data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|x| [x[0], x[0], x[0], x[1]])
                    .collect();
            }
            _ => {
                return Err(DecodingError::IoError(IoError::new(
                    ErrorKind::Unsupported,
                    format!("unsupported color type {:?}", info.color_type),
                )));
            }
        }
        Ok(Bitmap {
            size: BitmapSize::new(info.width, info.height),
            data,
        })
    }
    /// The bitmap scaled down to `width` by `height` pixels: each pixel is the average of the ones it covers, so detail
    /// too fine to see becomes an even color rather than a pattern. A side that would be larger stays as it is, and a
    /// side of 0 is 1. This is the best way to scale a bitmap down; [`Image::render`](crate::Image::render) uses it, and
    /// scales up too.
    ///
    /// Colors are averaged as light (not gamma-encoded), weighted by their alpha. Every pixel is read, so a large
    /// photo takes a while: an app can make its thumbnails with this on another thread.
    pub fn reduced(&self, width: u32, height: u32) -> Bitmap {
        let size = BitmapSize::new(width, height).max(BitmapSize::new(1, 1)).min(self.size);
        if size == self.size || size.is_empty() {
            return self.clone();
        }
        let columns: Vec<_> = (0..self.size.width)
            .map(|x| Coverage::new(x, self.size.width, size.width))
            .collect();
        // Colors premultiplied by their alpha.
        let mut row = vec![[0.0f32; 4]; size.width as usize];
        let mut sums = vec![[0.0f32; 4]; size.width as usize * size.height as usize];
        for (y, pixels) in self.color_data().chunks_exact(self.width()).enumerate() {
            row.fill([0.0; 4]);
            for (pixel, column) in pixels.iter().zip(&columns) {
                let color = Rgba::from(*pixel);
                let color = [color.r * color.a, color.g * color.a, color.b * color.a, color.a];
                column.add(&mut row, 1, |_| color);
            }
            Coverage::new(y as u32, self.size.height, size.height).add(&mut sums, row.len(), |x| row[x]);
        }
        let mut reduced = Bitmap::new(size.width as usize, size.height as usize);
        for (out, [r, g, b, a]) in reduced.color_data_mut().iter_mut().zip(sums) {
            if a > 0.0 {
                *out = Rgba::new(r / a, g / a, b / a, a.min(1.0)).into();
            }
        }
        reduced
    }

    /// The width in pixels.
    pub fn width(&self) -> usize {
        self.size.width as usize
    }
    /// The height in pixels.
    pub fn height(&self) -> usize {
        self.size.height as usize
    }
    /// The size in pixels.
    pub fn size(&self) -> BitmapSize {
        self.size
    }
    /// The raw bytes: four per pixel (R, G, B, A), row by row.
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    /// The raw bytes, mutably.
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }
    /// The pixels as colors, row by row.
    pub fn color_data(&self) -> &[Rgba8Gamma] {
        bytemuck::cast_slice(&self.data)
    }
    /// The pixels as colors, mutably.
    pub fn color_data_mut(&mut self) -> &mut [Rgba8Gamma] {
        bytemuck::cast_slice_mut(&mut self.data)
    }
}

/// Which pixels a row or column of a larger bitmap is part of in a smaller one, and how much of them it is.
struct Coverage {
    /// The first pixel.
    first: usize,
    /// How much of the first pixel it is, from 0 to 1.
    weight: f32,
    /// How much of the next one it is: 0 unless it is across the edge between them.
    next_weight: f32,
}

impl Coverage {
    /// Where row or column `index` of `length` goes when scaled down to `reduced`.
    fn new(index: u32, length: u32, reduced: u32) -> Self {
        // In units of which a source pixel has `reduced` and a reduced one `length`, everything is whole.
        let (index, length, reduced) = (index as u64, length as u64, reduced as u64);
        let (start, end) = (index * reduced, (index + 1) * reduced);
        let first = start / length;
        let edge = ((first + 1) * length).min(end);
        Coverage {
            first: first as usize,
            weight: (edge - start) as f32 / length as f32,
            next_weight: (end - edge) as f32 / length as f32,
        }
    }
    /// Adds the colors of a row or column, `color`, to `sums`, in which each reduced row or column has `stride` colors.
    fn add(&self, sums: &mut [[f32; 4]], stride: usize, color: impl Fn(usize) -> [f32; 4]) {
        for (index, weight) in [(self.first, self.weight), (self.first + 1, self.next_weight)] {
            if weight > 0.0 {
                for (x, sum) in sums[index * stride..][..stride].iter_mut().enumerate() {
                    let color = color(x);
                    for channel in 0..4 {
                        sum[channel] += color[channel] * weight;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bitmap(width: usize, height: usize, color: impl Fn(usize, usize) -> Rgba8Gamma) -> Bitmap {
        let mut bitmap = Bitmap::new(width, height);
        for (index, pixel) in bitmap.color_data_mut().iter_mut().enumerate() {
            *pixel = color(index % width, index / width);
        }
        bitmap
    }

    #[test]
    fn fine_detail_becomes_an_even_color() {
        let checks = bitmap(300, 200, |x, y| {
            if (x + y) % 2 == 0 {
                Rgba8Gamma::WHITE
            } else {
                Rgba8Gamma::BLACK
            }
        });
        let reduced = checks.reduced(30, 10);
        assert_eq!(reduced.size(), BitmapSize::new(30, 10));
        // Half the light, gamma-encoded.
        let gray = Rgba8Gamma::from(Rgba::new(0.5, 0.5, 0.5, 1.0));
        assert!(reduced.color_data().iter().all(|pixel| *pixel == gray));
    }

    #[test]
    fn pixels_count_by_how_much_of_them_is_covered() {
        // Three pixels become two, of which each has a whole one and half of the middle one.
        let row = bitmap(3, 1, |x, _| Rgba8Gamma::new(255, 255, 255, [0, 255, 255][x]));
        let alphas: Vec<_> = row.reduced(2, 1).color_data().iter().map(|pixel| pixel.a).collect();
        assert_eq!(alphas, [85, 255]);
    }

    #[test]
    fn transparent_pixels_have_no_color_to_mix_in() {
        let half = bitmap(2, 2, |x, _| {
            if x == 0 {
                Rgba8Gamma::new(255, 0, 0, 255)
            } else {
                Rgba8Gamma::new(0, 255, 0, 0)
            }
        });
        assert_eq!(half.reduced(1, 1).color_data(), [Rgba8Gamma::new(255, 0, 0, 128)]);
    }

    #[test]
    fn sides_are_never_enlarged() {
        let wide = bitmap(8, 2, |_, _| Rgba8Gamma::WHITE);
        assert_eq!(wide.reduced(4, 10).size(), BitmapSize::new(4, 2));
        assert_eq!(wide.reduced(0, 0).size(), BitmapSize::new(1, 1));
        assert!(Bitmap::new(0, 5).reduced(3, 3).data().is_empty());
    }
}
