//! Small wgpu helpers that frit draws with: the borrowed device and queue, typed buffers, textures and nine-slice
//! drawing.
//!
//! This crate depends only on `frit-color`, and knows nothing about widgets or layout. `frit` uses it to
//! render. It re-exports [`wgpu`] so dependents use the same version.
//!
//! **This crate is part of frit's implementation.** Depend on `frit`, which re-exports what hosts need from it
//! in `frit::render`, rather than on this crate: its API changes with frit's, without a stability promise of
//! its own.
//!
//! - [`Gpu`] borrows the host's wgpu device and queue. Frit never creates a device: the host owns it.
//! - [`Buffer`] and [`ResizableBuffer`] are vertex buffers typed by their element.
//! - [`Texture`] pairs a wgpu texture with the bind group that samples it, created from a [`TextureConfig`], and
//!   [`MipmapPipeline`] fills the mip levels of one that is drawn smaller than it is.
//! - [`draw`] has [`draw::NineSlice`] and [`draw::draw_border`], which turn a rectangle into quads through the
//!   [`draw::DrawQuad`] trait.
//! - [`SurfaceTarget`] presents frames to a window's surface, and [`request_device`] asks for the device to draw them
//!   with, for the desktop backends.
//!
//! # Example
//!
//! Drawing code is written against [`draw::DrawQuad`], so it can be run without a GPU:
//!
//! ```
//! use euclid::{Box2D, SideOffsets2D, UnknownUnit, point2};
//! use frit_color::Rgba;
//! use frit_wgpu::{TextureRect, TextureSize, UvRect, draw::*};
//!
//! struct CountQuads(usize);
//! impl DrawQuad<i32, UnknownUnit> for CountQuads {
//!     fn draw_quad(&mut self, _rect: Box2D<i32, UnknownUnit>, _uv: UvRect, _color: Rgba) {
//!         self.0 += 1;
//!     }
//! }
//!
//! // A 16x16 image in a 64x64 texture, with 7-pixel corners that are never stretched.
//! let nine_slice = NineSlice::new(
//!     TextureSize::new(64, 64),
//!     TextureRect::new(point2(0, 0), point2(16, 16)),
//!     SideOffsets2D::new_all_same(7),
//! );
//! let mut counter = CountQuads(0);
//! nine_slice.draw(
//!     &mut counter,
//!     Box2D::new(point2(0, 0), point2(128, 32)),
//!     Rgba::WHITE,
//! );
//! assert_eq!(counter.0, 9);
//! ```

#![warn(missing_docs)]

pub mod draw;
mod mipmap;
mod surface;
mod texture;

use std::marker::PhantomData;

use bytemuck::Pod;
use euclid::point2;
pub use wgpu;

pub use crate::{mipmap::MipmapPipeline, surface::*, texture::*};

/// The unit of texture coordinates, normalized so that 0 to 1 covers the whole texture.
pub struct Uv;
/// A rectangle in normalized texture coordinates.
pub type UvRect = euclid::Box2D<f32, Uv>;

impl Uv {
    /// An empty rectangle at the origin.
    pub const ZERO: UvRect = UvRect::new(point2(0.0, 0.0), point2(0.0, 0.0));
    /// The whole texture.
    pub const FULL: UvRect = UvRect::new(point2(0.0, 0.0), point2(1.0, 1.0));
    /// Converts a rectangle in texels to normalized coordinates for a texture of `texture_size`.
    pub fn normalize(rect: TextureRect, texture_size: TextureSize) -> UvRect {
        let size = texture_size.to_f32();
        rect.to_f32().scale(1.0 / size.width, 1.0 / size.height).cast_unit()
    }
    /// Mirrors `rect` horizontally and/or vertically, by swapping its edges.
    pub fn flip(mut rect: UvRect, flip_h: bool, flip_v: bool) -> UvRect {
        if flip_h {
            std::mem::swap(&mut rect.min.x, &mut rect.max.x);
        }
        if flip_v {
            std::mem::swap(&mut rect.min.y, &mut rect.max.y);
        }
        rect
    }
}

/// The unit of a render target's size: physical pixels.
pub struct Target;
/// The size of a render target, such as a window surface, in physical pixels.
pub type TargetSize = euclid::Size2D<u32, Target>;

/// The wgpu device and queue that frit renders with, borrowed from the host.
///
/// Frit never creates a device of its own: a desktop app's comes from its backend (`frit-winit` or
/// `frit-wayland`), and an embedding host (a game engine, for example) passes its own.
#[derive(Clone, Copy)]
pub struct Gpu<'a> {
    /// The device that resources are created on.
    pub device: &'a wgpu::Device,
    /// The queue that uploads data.
    pub queue: &'a wgpu::Queue,
}

impl<'a> Gpu<'a> {
    /// Borrows `device` and `queue`.
    pub fn new(device: &'a wgpu::Device, queue: &'a wgpu::Queue) -> Self {
        Gpu { device, queue }
    }
}

/// Writes elements of type `T` directly into a [`Buffer`] through the queue. Created by [`Buffer::write`].
pub struct BufferWriter<T> {
    view: wgpu::QueueWriteBufferView,
    offset: usize,
    _type: PhantomData<T>,
}

impl<T: Pod> BufferWriter<T> {
    /// Whether the buffer has no room for more elements.
    pub fn is_full(&self) -> bool {
        self.offset >= self.view.len()
    }
    /// Appends one element.
    ///
    /// # Panics
    ///
    /// Panics if the buffer is full.
    pub fn push(&mut self, value: T) {
        let bytes = bytemuck::bytes_of(&value);
        self.view
            .slice(self.offset..(self.offset + bytes.len()))
            .copy_from_slice(bytes);
        self.offset += bytes.len();
    }
}
impl<T: Pod> Extend<T> for BufferWriter<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        for item in iter.into_iter() {
            self.push(item);
        }
    }
}

/// A fixed-capacity GPU vertex buffer holding elements of type `T`.
pub struct Buffer<T> {
    buffer: wgpu::Buffer,
    _type: PhantomData<T>,
}

impl<T: Pod> Buffer<T> {
    /// Creates a buffer with room for `capacity` elements.
    ///
    /// # Panics
    ///
    /// Panics if `capacity` is zero.
    pub fn new(gpu: Gpu, capacity: usize) -> Self {
        assert!(capacity > 0);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (capacity * std::mem::size_of::<T>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Buffer {
            buffer,
            _type: PhantomData,
        }
    }
    /// The underlying wgpu buffer.
    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }
    /// The number of elements the buffer can hold.
    pub fn capacity(&self) -> usize {
        self.buffer.size() as usize / std::mem::size_of::<T>()
    }
    /// Uploads `data` to the start of the buffer. Does nothing if `data` is empty.
    ///
    /// # Panics
    ///
    /// wgpu panics if `data` is larger than the buffer.
    pub fn set_data(&mut self, gpu: Gpu, data: &[T]) {
        if data.is_empty() {
            return;
        }
        gpu.queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(data));
    }
    /// Starts writing the whole buffer element by element, without an intermediate `Vec`.
    pub fn write(&mut self, gpu: Gpu) -> BufferWriter<T> {
        BufferWriter {
            view: gpu
                .queue
                .write_buffer_with(&self.buffer, 0, self.buffer.size().try_into().unwrap())
                .unwrap(),
            offset: 0,
            _type: PhantomData,
        }
    }
}

/// A GPU vertex buffer that grows when it is given more data than it can hold.
pub struct ResizableBuffer<T>(Buffer<T>, usize);

impl<T: Pod> ResizableBuffer<T> {
    const INITIAL_CAPACITY: usize = 64;
    /// Creates an empty buffer with a small initial capacity.
    pub fn new(gpu: Gpu) -> Self {
        ResizableBuffer(Buffer::new(gpu, Self::INITIAL_CAPACITY), 0)
    }
    /// The underlying wgpu buffer.
    pub fn buffer(&self) -> &wgpu::Buffer {
        self.0.buffer()
    }
    /// The number of elements uploaded by the last [`set_data`](Self::set_data).
    pub fn len(&self) -> usize {
        self.1
    }
    /// Whether the last upload was empty.
    pub fn is_empty(&self) -> bool {
        self.1 == 0
    }
    /// Uploads `data`, replacing the buffer with a larger one (rounded up to a power of two) if it doesn't fit.
    pub fn set_data(&mut self, gpu: Gpu, data: &[T]) {
        if data.len() > self.0.capacity() {
            self.0 = Buffer::new(gpu, data.len().next_power_of_two());
        }
        self.0.set_data(gpu, data);
        self.1 = data.len();
    }
}
