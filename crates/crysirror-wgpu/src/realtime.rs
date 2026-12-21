// SPDX-License-Identifier: MPL-2.0
//! Bounded native presentation readback, separate from explicit screenshot fences.
use crate::{Assets, Gpu, RenderTarget, Renderer, SceneState};
use anyhow::{Context, Result, ensure};
use std::{
    sync::{Arc, atomic::{AtomicU8, Ordering}},
    time::Duration,
};

const MAX_DIMENSION: u32 = 8192;
const MAX_SLOTS: usize = 3;
// Allow one maximum-size surface even when its rows need padding. Larger frames
// use fewer slots; at stable dimensions each slot retains just one buffer.
const MAX_STAGING_BYTES: u64 = crysirror_image::MAX_SURFACE_BYTES as u64
    + MAX_DIMENSION as u64 * (wgpu::COPY_BYTES_PER_ROW_ALIGNMENT - 1) as u64;
const MAP_PENDING: u8 = 0;
const MAP_READY: u8 = 1;
const MAP_FAILED: u8 = 2;

/// Packed, owned RGBA8 sRGB pixels, with the canvas and raster sizes at submission.
pub struct ReadbackFrame {
    pub logical: [u32; 2],
    pub raster: [u32; 2],
    pub pixels: Vec<u8>,
}

struct Layout {
    extent: wgpu::Extent3d,
    packed_row: usize,
    packed_size: usize,
    stride: u32,
    buffer_size: u64,
}

impl Layout {
    fn new([width, height]: [u32; 2], limits: &wgpu::Limits) -> Result<Self> {
        let limit = limits.max_texture_dimension_2d.min(MAX_DIMENSION);
        ensure!(width != 0 && height != 0 && width <= limit && height <= limit,
            "realtime readback dimensions {width}x{height} must be 1..={limit}");
        let packed_size = crysirror_image::rgba_len(width, height)?;
        let row = width * 4;
        let stride = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer_size = u64::from(stride) * u64::from(height);
        ensure!(buffer_size <= limits.max_buffer_size.min(MAX_STAGING_BYTES),
            "realtime readback staging size {buffer_size} bytes exceeds device or pool limit");
        Ok(Self {
            extent: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            packed_row: row as usize,
            packed_size,
            stride,
            buffer_size,
        })
    }

    fn slots(&self) -> usize {
        (MAX_STAGING_BYTES / self.buffer_size).min(MAX_SLOTS as u64) as usize
    }

    fn pack(&self, data: &[u8], bgra: bool) -> Result<Vec<u8>> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(self.packed_size).context("allocate packed realtime frame")?;
        for row in data.chunks_exact(self.stride as usize) {
            pixels.extend_from_slice(&row[..self.packed_row]);
        }
        if bgra {
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
        }
        Ok(pixels)
    }
}

struct OutputTexture {
    gpu: Arc<Gpu>,
    raster: [u32; 2],
    layout: Layout,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

struct Slot {
    buffer: wgpu::Buffer,
    status: Arc<AtomicU8>,
    logical: [u32; 2],
    publish: bool,
}

/// Owns one raster target and up to three staging buffers. A resize defers
/// admission until the old frames have drained, bounding both generations.
/// Callers own the packed frames returned from `poll` and their retention.
#[derive(Default)]
pub struct RealtimeReadback {
    target: Option<OutputTexture>,
    slots: [Option<Slot>; MAX_SLOTS],
    head: usize,
    queued: usize,
    last_submission: Option<wgpu::SubmissionIndex>,
}

impl RealtimeReadback {
    pub fn has_pending(&self) -> bool {
        self.queued != 0
    }

    /// Reserve capacity before extracting/preparing a scene. Dropping an unused
    /// reservation leaves it available for the next frame.
    pub fn try_reserve(&mut self, renderer: &Renderer, raster: [u32; 2]) -> Result<Option<FrameReservation<'_>>> {
        let reuse = self.target.as_ref().is_some_and(|target| {
            target.raster == raster && target.texture.format() == renderer.format
                && Arc::ptr_eq(&target.gpu, &renderer.gpu)
        });
        if !reuse {
            if self.has_pending() {
                return Ok(None);
            }
            ensure!(matches!(renderer.format, wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb),
                "realtime readback requires RGBA8 or BGRA8 sRGB");
            let layout = Layout::new(raster, &renderer.gpu.device.limits())?;
            // Old backing has no pending use. Release it before allocating the
            // new texture and slots rather than budgeting for another generation.
            *self = Self::default();
            let texture = renderer.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("realtime output"),
                size: layout.extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: renderer.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            self.target = Some(OutputTexture { gpu: renderer.gpu.clone(), raster, layout, texture, view });
        }
        let target = self.target.as_ref().unwrap();
        let capacity = target.layout.slots();
        if self.queued == capacity {
            return Ok(None);
        }
        let index = (self.head + self.queued) % capacity;
        let slot = self.slots[index].get_or_insert_with(|| Slot {
            buffer: target.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("realtime readback staging"),
                size: target.layout.buffer_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            status: Arc::new(AtomicU8::new(MAP_PENDING)),
            logical: [0, 0],
            publish: false,
        });
        Ok(Some(FrameReservation { copy: FrameCopy {
            target,
            slot,
            queued: &mut self.queued,
            last_submission: &mut self.last_submission,
        } }))
    }

    /// Return at most one completed result, in submission order. An incomplete
    /// head slot stays queued even when a later map has finished.
    pub fn poll(&mut self, renderer: &Renderer) -> Result<Option<ReadbackFrame>> {
        if !self.has_pending() {
            return Ok(None);
        }
        let target = self.target.as_ref().unwrap();
        ensure!(Arc::ptr_eq(&renderer.gpu, &target.gpu), "polling realtime readback with a different GPU");
        target.gpu.device.poll(wgpu::PollType::Poll).context("poll realtime GPU readback")?;
        while self.queued != 0 {
            let slot = self.slots[self.head].as_ref().unwrap();
            let status = slot.status.load(Ordering::Acquire);
            if status == MAP_PENDING {
                return Ok(None);
            }
            ensure!(status == MAP_READY, "GPU could not map realtime readback for {:?}", target.raster);
            let frame = if slot.publish {
                let pixels = slot.buffer.slice(..).get_mapped_range()
                    .context("access mapped realtime GPU readback")
                    .and_then(|data| target.layout.pack(&data,
                        target.texture.format() == wgpu::TextureFormat::Bgra8UnormSrgb));
                pixels.map(|pixels| Some(ReadbackFrame { logical: slot.logical, raster: target.raster, pixels }))
            } else {
                Ok(None)
            };
            slot.buffer.unmap();
            self.head = (self.head + 1) % target.layout.slots();
            self.queued -= 1;
            if self.queued == 0 {
                self.last_submission = None;
            }
            if let Some(frame) = frame? {
                return Ok(Some(frame));
            }
        }
        Ok(None)
    }

    /// Discard unpublished frames and fence the last readback on teardown only.
    /// Native wgpu buffer drop cancels any maps left pending on a failed fence.
    pub fn quiesce(&mut self, renderer: &Renderer) -> Result<()> {
        let mut retired = std::mem::take(self);
        let Some(target) = &retired.target else { return Ok(()) };
        let own_gpu = Arc::ptr_eq(&renderer.gpu, &target.gpu);
        if let Some(submission) = retired.last_submission.take() {
            target.gpu.device.poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(20)),
            }).context("fence realtime GPU readback during shutdown")?;
            for offset in 0..retired.queued {
                let index = (retired.head + offset) % target.layout.slots();
                let slot = retired.slots[index].as_ref().unwrap();
                ensure!(slot.status.load(Ordering::Acquire) == MAP_READY,
                    "GPU could not complete realtime readback for {:?} during shutdown", target.raster);
            }
        }
        ensure!(own_gpu, "quiescing realtime readback with a different GPU");
        Ok(())
    }
}

pub struct FrameReservation<'a> {
    copy: FrameCopy<'a>,
}

impl FrameReservation<'_> {
    /// Render one ordinary frame; TAA history follows the renderer's normal
    /// per-frame progression, with no still-capture warm-up.
    pub fn render(mut self, renderer: &mut Renderer, scene: &SceneState, assets: &mut Assets,
        logical: [u32; 2], background: [u8; 4]) -> Result<()> {
        let target = self.copy.target;
        ensure!(Arc::ptr_eq(&renderer.gpu, &target.gpu) && renderer.format == target.texture.format(),
            "rendering realtime readback with a different GPU or format");
        self.copy.slot.logical = logical;
        self.copy.slot.publish = false;
        let result = renderer.render_inner(scene, assets, RenderTarget { view: &target.view, size: target.raster },
            logical, background, Some(&mut self.copy));
        // A post-submit renderer error still leaves a map to retire, but it
        // cannot publish an unsuccessful render.
        self.copy.slot.publish = result.is_ok();
        result
    }
}

pub(super) struct FrameCopy<'a> {
    target: &'a OutputTexture,
    slot: &'a mut Slot,
    queued: &'a mut usize,
    last_submission: &'a mut Option<wgpu::SubmissionIndex>,
}

impl FrameCopy<'_> {
    pub(super) fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        let layout = &self.target.layout;
        encoder.copy_texture_to_buffer(
            self.target.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.slot.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(layout.stride),
                    rows_per_image: Some(layout.extent.height),
                },
            },
            layout.extent,
        );
    }

    pub(super) fn submitted(&mut self, submission: wgpu::SubmissionIndex) {
        *self.last_submission = Some(submission);
        *self.queued += 1;
        let status = self.slot.status.clone();
        status.store(MAP_PENDING, Ordering::Relaxed);
        self.slot.buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            status.store(if result.is_ok() { MAP_READY } else { MAP_FAILED }, Ordering::Release);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_checks_dimensions_packed_and_aligned_budgets() {
        let limits = wgpu::Limits::default();
        assert!(Layout::new([0, 1], &limits).is_err());
        assert!(Layout::new([MAX_DIMENSION + 1, 1], &limits).is_err());
        assert!(Layout::new([4097, 8192], &limits).is_err());
        let narrow_buffer = wgpu::Limits { max_buffer_size: 4, ..limits.clone() };
        assert!(Layout::new([1, 1], &narrow_buffer).is_err());
        assert_eq!(Layout::new([1920, 1080], &limits).unwrap().slots(), MAX_SLOTS);
        assert_eq!(Layout::new([4096, 4096], &limits).unwrap().slots(), 2);
        assert_eq!(Layout::new([4095, 8192], &limits).unwrap().slots(), 1);
    }

    #[test]
    fn packs_rows_without_padding_and_preserves_alpha_in_both_formats() {
        let layout = Layout::new([2, 2], &wgpu::Limits::default()).unwrap();
        let mut data = vec![0xff; layout.buffer_size as usize];
        let second = layout.stride as usize;
        data[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        data[second..second + 8].copy_from_slice(&[9, 10, 11, 12, 13, 14, 15, 16]);
        assert_eq!(layout.pack(&data, false).unwrap(), (1..=16).collect::<Vec<u8>>());
        assert_eq!(layout.pack(&data, true).unwrap(), [3, 2, 1, 4, 7, 6, 5, 8, 11, 10, 9, 12, 15, 14, 13, 16]);
    }
}
