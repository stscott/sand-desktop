//! Window snapshots via Hyprland's `hyprland_toplevel_export_v1` (captures one window by its
//! Hyprland address, without our own layer on top), downsampled to sand-grid resolution.

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use wayland_client::protocol::wl_shm;
use wayland_client::{Connection, QueueHandle, WEnum};
use wayland_protocols_hyprland::toplevel_export::v1::client::{
    hyprland_toplevel_export_frame_v1::{self as frame, HyprlandToplevelExportFrameV1 as Frame},
    hyprland_toplevel_export_manager_v1::HyprlandToplevelExportManagerV1 as Manager,
};

/// RGB colours at cell resolution, row-major.
#[derive(Clone)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u32>,
}

impl Image {
    /// Nearest-neighbour resample (cached snapshots may predate a resize).
    pub fn resized(&self, w: u32, h: u32) -> Image {
        let mut rgb = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let sx = (x * self.w / w.max(1)).min(self.w - 1);
                let sy = (y * self.h / h.max(1)).min(self.h - 1);
                rgb.push(self.rgb[(sy * self.w + sx) as usize]);
            }
        }
        Image { w, h, rgb }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Purpose {
    /// `ctl dissolve`: dissolve then close the window.
    Dissolve,
    /// Focus-out snapshot for windows closed some other way.
    Cache,
}

pub struct Pending {
    pub addr: u64,
    pub purpose: Purpose,
    /// Target size in cells.
    pub cw: u32,
    pub ch: u32,
    frame: Frame,
    fmt: Option<(wl_shm::Format, u32, u32, u32)>,
    y_invert: bool,
    pool: Option<SlotPool>,
    buffer: Option<Buffer>,
}

pub struct Capturer {
    manager: Option<Manager>,
    next_key: u64,
    pending: std::collections::HashMap<u64, Pending>,
}

/// Something that owns a [`Capturer`] and wants finished captures.
pub trait CaptureHandler: Sized + 'static {
    fn capturer(&mut self) -> &mut Capturer;
    fn shm(&self) -> &smithay_client_toolkit::shm::Shm;
    fn capture_done(&mut self, p: Pending, img: Option<Image>);
}

/// User data of the export manager (it has no events).
pub struct ManagerData;

/// User data of a capture frame: key into `Capturer::pending`.
pub struct FrameKey(u64);

impl Capturer {
    pub fn new(manager: Option<Manager>) -> Self {
        Capturer { manager, next_key: 1, pending: Default::default() }
    }

    pub fn available(&self) -> bool {
        self.manager.is_some()
    }

    /// Start capturing window `addr` into a `cw` x `ch` cell image. False if unsupported.
    pub fn start<D: CaptureHandler>(&mut self, qh: &QueueHandle<D>, addr: u64, cw: u32, ch: u32, purpose: Purpose) -> bool
    where
        FrameKey: Dispatch2<Frame, D>,
        D: wayland_client::Dispatch<Frame, FrameKey>,
    {
        let Some(m) = &self.manager else { return false };
        let key = self.next_key;
        self.next_key += 1;
        // Hyprland identifies windows by the low 32 bits of their address here.
        let frame = m.capture_toplevel(0, addr as u32, qh, FrameKey(key));
        self.pending.insert(
            key,
            Pending { addr, purpose, cw: cw.max(1), ch: ch.max(1), frame, fmt: None, y_invert: false, pool: None, buffer: None },
        );
        true
    }
}

fn downsample(data: &[u8], w: u32, h: u32, stride: u32, y_invert: bool, cw: u32, ch: u32) -> Image {
    let mut rgb = Vec::with_capacity((cw * ch) as usize);
    for cy in 0..ch {
        let y0 = cy * h / ch;
        let y1 = ((cy + 1) * h / ch).max(y0 + 1).min(h);
        for cx in 0..cw {
            let x0 = cx * w / cw;
            let x1 = ((cx + 1) * w / cw).max(x0 + 1).min(w);
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            // Sample at most a 4x4 lattice per cell: plenty for a colour average.
            let sx = ((x1 - x0) / 4).max(1);
            let sy = ((y1 - y0) / 4).max(1);
            let mut y = y0;
            while y < y1 {
                let row = if y_invert { h - 1 - y } else { y };
                let mut x = x0;
                while x < x1 {
                    let o = (row * stride + x * 4) as usize;
                    // ARGB8888 / XRGB8888 little-endian: B G R A.
                    b += data[o] as u32;
                    g += data[o + 1] as u32;
                    r += data[o + 2] as u32;
                    n += 1;
                    x += sx;
                }
                y += sy;
            }
            let n = n.max(1);
            rgb.push(((r / n) << 16) | ((g / n) << 8) | (b / n));
        }
    }
    Image { w: cw, h: ch, rgb }
}

impl<D> Dispatch2<Manager, D> for ManagerData {
    fn event(&self, _: &mut D, _: &Manager, _: <Manager as wayland_client::Proxy>::Event, _: &Connection, _: &QueueHandle<D>) {}
}

impl<D: CaptureHandler> Dispatch2<Frame, D> for FrameKey {
    fn event(&self, state: &mut D, _: &Frame, event: frame::Event, _: &Connection, _: &QueueHandle<D>) {
        let key = self.0;
        match event {
            frame::Event::Buffer { format, width, height, stride } => {
                let Some(p) = state.capturer().pending.get_mut(&key) else { return };
                if let WEnum::Value(f @ (wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888)) = format {
                    if p.fmt.is_none() {
                        p.fmt = Some((f, width, height, stride));
                    }
                }
            }
            frame::Event::Flags { flags } => {
                let Some(p) = state.capturer().pending.get_mut(&key) else { return };
                if let WEnum::Value(f) = flags {
                    p.y_invert = f.contains(frame::Flags::YInvert);
                }
            }
            frame::Event::BufferDone => {
                let Some(fmt) = state.capturer().pending.get(&key).map(|p| p.fmt) else { return };
                let made = fmt.and_then(|(f, w, h, stride)| {
                    let mut pool = SlotPool::new((stride * h) as usize, state.shm()).ok()?;
                    let (buffer, _) = pool.create_buffer(w as i32, h as i32, stride as i32, f).ok()?;
                    Some((pool, buffer))
                });
                match made {
                    Some((pool, buffer)) => {
                        let p = state.capturer().pending.get_mut(&key).unwrap();
                        p.frame.copy(buffer.wl_buffer(), 1);
                        p.pool = Some(pool);
                        p.buffer = Some(buffer);
                    }
                    None => {
                        let p = state.capturer().pending.remove(&key).unwrap();
                        p.frame.destroy();
                        state.capture_done(p, None);
                    }
                }
            }
            frame::Event::Ready { .. } => {
                let Some(mut p) = state.capturer().pending.remove(&key) else { return };
                let img = match (p.pool.as_mut(), p.buffer.as_ref(), p.fmt) {
                    (Some(pool), Some(buf), Some((_, w, h, stride))) => {
                        pool.canvas(buf).map(|data| downsample(data, w, h, stride, p.y_invert, p.cw, p.ch))
                    }
                    _ => None,
                };
                p.frame.destroy();
                state.capture_done(p, img);
            }
            frame::Event::Failed => {
                let Some(p) = state.capturer().pending.remove(&key) else { return };
                p.frame.destroy();
                state.capture_done(p, None);
            }
            _ => {}
        }
    }
}

