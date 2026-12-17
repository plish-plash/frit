use std::io::{BufRead, Error as IoError, ErrorKind, Seek};

use frit_color::Rgba8Gamma;
use png::*;

/// A position in a bitmap, in pixels.
pub type BitmapPoint = euclid::Point2D<u32, Bitmap>;
/// A size of a bitmap, in pixels.
pub type BitmapSize = euclid::Size2D<u32, Bitmap>;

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
