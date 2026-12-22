//! The Touch Bar's scanout buffer: a portrait XRGB8888 dumb buffer on the DRM
//! fd from `waystripd`, updated in place and flushed with DIRTYFB, as tiny-dfr did
//! (appletbdrm is a shmem USB display; DIRTYFB sends the damaged region).
//!
//! In fake-device mode (tests) the "card" is a memfd with the same layout.
//!
//! appletbdrm does the whole USB exchange inside the DIRTYFB ioctl: it sends
//! the damaged pixels, then waits for the device's acknowledgement, each with
//! a 1 s timeout. A failure is only written to the kernel log; the ioctl still
//! returns success. So how long a flush took is the only sign we get of a lost
//! update: about a second or longer when the exchange timed out, and too short
//! for an answer when the T2's USB host was busy and refused the request
//! (`Failed to send message (-11)`; 2026-12-21: 15 of 114 flushes during
//! animations, all but one under 0.8 ms, while the others took at least 1.0).
//! `RUST_LOG=waystrip::panel=debug` logs every flush.
//!
//! appletbdrm sends a flush as one USB bulk transfer and never ends one whose
//! length is a multiple of the 512-byte packet size with a zero-length packet.
//! The Touch Bar then waits for the rest of the transfer, the driver's read of
//! its answer times out, the next request is taken as the continuation, and
//! soon the device takes nothing at all (2026-12-17: all 13 such requests
//! lost, none of 955 others). So we never make one: `avoid_full_packets` adds
//! a row to a clip until the request's length is off the packet boundary. The
//! extra pixels are current in the buffer, so sending them is harmless.
//!
//! What a flush sends, `WAYSTRIP_CLIPS` (for diagnosis): `damage` (default)
//! sends the damaged rectangles; `bands` widens each to the panel's full
//! 60 px, like tiny-dfr's per-button updates; `full` always sends the whole
//! panel.

use std::num::NonZeroUsize;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Once, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use drm::buffer::{Buffer, DrmFourcc};
use drm::control::{
    atomic, connector, dumbbuffer::DumbBuffer, framebuffer, property, AtomicCommitFlags, ClipRect,
    Device as ControlDevice, ResourceHandle,
};
use drm::{ClientCapability, Device as DrmDevice};
use nix::sys::mman::{mmap, munmap, MapFlags, ProtFlags};

use crate::rotate::{copy_rotated, Rect};

/// Panel rows of the fake device, in pixels (like the 64-wide dumb buffer).
pub const FAKE_PITCH: usize = 64;
pub const FAKE_SIZE: (usize, usize) = (2008, 60);

/// The kernel refuses more than 256 clips; past a few, one bounding rectangle
/// is as good.
const MAX_CLIPS: usize = 16;

/// appletbdrm's request layout (`struct appletbdrm_fb_request` and friends):
/// a header, then per clip a frame header and its pixels as BGR888, then a
/// footer, padded to 16 bytes; sent over a bulk endpoint with 512-byte packets.
const REQUEST_HEADER: usize = 48;
const FRAME_HEADER: usize = 12;
const BYTES_PER_PIXEL: usize = 3;
const REQUEST_FOOTER: usize = 80;
const REQUEST_ALIGN: usize = 16;
const USB_PACKET: usize = 512;

fn clip_area(c: &ClipRect) -> usize {
    usize::from(c.x2().saturating_sub(c.x1())) * usize::from(c.y2().saturating_sub(c.y1()))
}

/// The length of appletbdrm's USB request for these clips.
fn request_len(clips: &[ClipRect]) -> usize {
    let frames: usize = clips
        .iter()
        .map(|c| FRAME_HEADER + clip_area(c) * BYTES_PER_PIXEL)
        .sum();
    (REQUEST_HEADER + frames + REQUEST_FOOTER).next_multiple_of(REQUEST_ALIGN)
}

/// Grows clips by a row at a time until the request is not a whole number of
/// USB packets (see the module documentation). Returns the rows added.
fn avoid_full_packets(clips: &mut [ClipRect], columns: u16, rows: u16) -> usize {
    let mut added = 0;
    while !clips.is_empty() && request_len(clips).is_multiple_of(USB_PACKET) {
        // Any clip short of the whole panel can grow; one that is the whole
        // panel makes a request of 361584 bytes, which is fine on its own.
        let Some(c) = clips
            .iter_mut()
            .rev()
            .find(|c| (c.x1(), c.y1(), c.x2(), c.y2()) != (0, 0, columns, rows))
        else {
            break;
        };
        *c = if c.y2() < rows {
            ClipRect::new(c.x1(), c.y1(), c.x2(), c.y2() + 1)
        } else if c.y1() > 0 {
            ClipRect::new(c.x1(), c.y1() - 1, c.x2(), c.y2())
        } else if c.x2() < columns {
            ClipRect::new(c.x1(), c.y1(), c.x2() + 1, c.y2())
        } else {
            ClipRect::new(c.x1() - 1, c.y1(), c.x2(), c.y2())
        };
        added += 1;
    }
    added
}

/// A flush blocked this long in the kernel hit at least one USB timeout.
pub const SLOW_FLUSH: Duration = Duration::from_millis(900);
/// A flush this short was refused (see the top of this file). Judging a good
/// one so only costs a repaint.
const FAST_FLUSH: Duration = Duration::from_micros(850);
/// The watchdog thread reports a flush blocked for this long, which the
/// driver's own timeouts should have prevented.
const STUCK_FLUSH: Duration = Duration::from_secs(3);

/// What a flush sends; see the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipShape {
    Damage,
    Bands,
    Full,
}

impl ClipShape {
    const ENV: &str = "WAYSTRIP_CLIPS";

    fn from_env() -> ClipShape {
        match std::env::var(Self::ENV).as_deref() {
            Err(_) | Ok("" | "damage") => ClipShape::Damage,
            Ok("bands") => ClipShape::Bands,
            Ok("full") => ClipShape::Full,
            Ok(other) => {
                tracing::warn!(
                    "{}={other:?} is not damage, bands or full; using damage",
                    Self::ENV
                );
                ClipShape::Damage
            }
        }
    }
}

/// Turns damage clips (portrait, on a `columns`x`rows` panel) into the clips
/// to send, and says how many were merged into one bounding clip (0: none).
fn shape_clips(
    mut clips: Vec<ClipRect>,
    shape: ClipShape,
    columns: u16,
    rows: u16,
) -> (Vec<ClipRect>, usize) {
    if clips.is_empty() {
        return (clips, 0);
    }
    match shape {
        ClipShape::Damage => {}
        ClipShape::Full => return (vec![ClipRect::new(0, 0, columns, rows)], 0),
        ClipShape::Bands => {
            clips.sort_by_key(|c| c.y1());
            let mut bands: Vec<ClipRect> = Vec::with_capacity(clips.len());
            for c in clips {
                match bands.last_mut() {
                    Some(last) if c.y1() <= last.y2() => {
                        *last = ClipRect::new(0, last.y1(), columns, last.y2().max(c.y2()));
                    }
                    _ => bands.push(ClipRect::new(0, c.y1(), columns, c.y2())),
                }
            }
            clips = bands;
        }
    }
    if clips.len() <= MAX_CLIPS {
        return (clips, 0);
    }
    let bound = |pick: fn(ClipRect) -> u16| clips.iter().copied().map(pick);
    let merged = ClipRect::new(
        bound(ClipRect::x1).min().unwrap_or(0),
        bound(ClipRect::y1).min().unwrap_or(0),
        bound(ClipRect::x2).max().unwrap_or(0),
        bound(ClipRect::y2).max().unwrap_or(0),
    );
    (vec![merged], clips.len())
}

/// What one flush sent and how long the kernel took.
#[derive(Debug, Clone, Copy)]
pub struct Flush {
    pub elapsed: Duration,
    /// Clip rectangles sent (1 after merging).
    pub clips: usize,
    /// Damage rectangles merged into one bounding clip, or 0.
    pub merged: usize,
    /// Panel pixels covered by the clips.
    pub pixels: usize,
}

impl Flush {
    /// Too fast for the device to have answered: it never got the update.
    pub fn refused(&self) -> bool {
        self.elapsed < FAST_FLUSH
    }
}

/// When the DIRTYFB in flight started, in ms since `epoch()` plus one; 0 if
/// none is in flight. Written by the event loop, read by the watchdog.
static FLUSH_STARTED: AtomicU64 = AtomicU64::new(0);

fn epoch_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Starts (once) a thread that logs a flush stuck in the kernel. The event
/// loop can't: it is the thread that is stuck.
fn start_watchdog() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        epoch_ms();
        let spawned = std::thread::Builder::new()
            .name("flush-watchdog".into())
            .spawn(|| {
                let mut reported = (0, 0);
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let started = FLUSH_STARTED.load(Ordering::Relaxed);
                    if started == 0 {
                        continue;
                    }
                    let blocked = Duration::from_millis(epoch_ms().saturating_sub(started));
                    let report_every = STUCK_FLUSH.max(Duration::from_secs(10));
                    let due = match reported {
                        (flush, _) if flush != started => blocked >= STUCK_FLUSH,
                        (_, at) => {
                            blocked.saturating_sub(Duration::from_millis(at)) >= report_every
                        }
                    };
                    if due {
                        tracing::warn!(
                            "panel flush blocked in the kernel for {} s; touch and the shell are \
                             frozen until it returns (see `journalctl -k | grep appletbdrm`)",
                            blocked.as_secs()
                        );
                        reported = (started, blocked.as_millis() as u64);
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!("no flush watchdog: {error}");
        }
    });
}

struct Card(OwnedFd);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
impl DrmDevice for Card {}
impl ControlDevice for Card {}

enum Kind {
    Drm {
        card: Card,
        fb: framebuffer::Handle,
        db: Option<DumbBuffer>,
    },
    Fake(#[allow(dead_code)] OwnedFd),
}

pub struct Panel {
    kind: Kind,
    map: NonNull<u32>,
    map_len: usize,
    /// Row length of the portrait buffer, in pixels.
    pitch: usize,
    /// Landscape size, as clients see it.
    pub size: (usize, usize),
    shape: ClipShape,
}

impl Drop for Panel {
    fn drop(&mut self) {
        // SAFETY: map/map_len come from our own successful mmap.
        let _ = unsafe { munmap(self.map.cast(), self.map_len) };
        if let Kind::Drm { card, fb, db } = &mut self.kind {
            // Fails after a revoke, which is fine: the kernel cleans up on close.
            let _ = card.destroy_framebuffer(*fb);
            if let Some(db) = db.take() {
                let _ = card.destroy_dumb_buffer(db);
            }
        }
    }
}

fn find_prop<T: ResourceHandle>(card: &Card, handle: T, name: &str) -> Result<property::Handle> {
    let props = card.get_properties(handle)?;
    for &id in props.as_props_and_values().0 {
        if card.get_property(id)?.name().to_str()? == name {
            return Ok(id);
        }
    }
    Err(anyhow!("property {name} not found"))
}

fn map(fd: BorrowedFd, len: usize, offset: i64) -> Result<NonNull<u32>> {
    let len = NonZeroUsize::new(len).context("empty buffer")?;
    // SAFETY: a fresh shared mapping of a buffer object we keep alive.
    let ptr = unsafe {
        mmap(
            None,
            len,
            ProtFlags::PROT_READ | ProtFlags::PROT_WRITE,
            MapFlags::MAP_SHARED,
            fd,
            offset,
        )?
    };
    Ok(ptr.cast())
}

impl Panel {
    pub fn open_drm(fd: OwnedFd) -> Result<Panel> {
        let card = Card(fd);
        card.set_client_capability(ClientCapability::UniversalPlanes, true)?;
        card.set_client_capability(ClientCapability::Atomic, true)?;
        let resources = card.resource_handles()?;
        let connector = resources
            .connectors()
            .iter()
            .filter_map(|&handle| card.get_connector(handle, true).ok())
            .find(|info| info.state() == connector::State::Connected)
            .context("no connected connector")?;
        let mode = *connector.modes().first().context("no modes")?;
        let (width, height) = mode.size();
        if height <= width {
            bail!("mode {width}x{height} is not a portrait Touch Bar");
        }
        let crtc = *resources.crtcs().first().context("no CRTC")?;
        let plane = *card.plane_handles()?.first().context("no plane")?;
        let db = card.create_dumb_buffer(
            ((width as u32).next_multiple_of(64), height as u32),
            DrmFourcc::Xrgb8888,
            32,
        )?;
        let fb = card.add_framebuffer(&db, 24, 32)?;
        let pitch = db.pitch() as usize;
        let offset = drm_ffi::mode::dumbbuffer::map(card.as_fd(), db.handle().into(), 0, 0)?.offset;
        let map_len = pitch * height as usize;
        let mut panel = Panel {
            map: map(card.as_fd(), map_len, offset as i64)?,
            map_len,
            pitch: pitch / 4,
            size: (height as usize, width as usize),
            shape: ClipShape::from_env(),
            kind: Kind::Drm {
                card,
                fb,
                db: Some(db),
            },
        };
        panel.pixels().fill(0);
        let Kind::Drm { card, .. } = &panel.kind else {
            unreachable!()
        };

        let mut request = atomic::AtomicModeReq::new();
        let conn = connector.handle();
        request.add_property(
            conn,
            find_prop(card, conn, "CRTC_ID")?,
            property::Value::CRTC(Some(crtc)),
        );
        let blob = card.create_property_blob(&mode)?;
        request.add_property(crtc, find_prop(card, crtc, "MODE_ID")?, blob);
        request.add_property(
            crtc,
            find_prop(card, crtc, "ACTIVE")?,
            property::Value::Boolean(true),
        );
        let plane_props = [
            ("FB_ID", property::Value::Framebuffer(Some(fb))),
            ("CRTC_ID", property::Value::CRTC(Some(crtc))),
            ("SRC_X", property::Value::UnsignedRange(0)),
            ("SRC_Y", property::Value::UnsignedRange(0)),
            (
                "SRC_W",
                property::Value::UnsignedRange((width as u64) << 16),
            ),
            (
                "SRC_H",
                property::Value::UnsignedRange((height as u64) << 16),
            ),
            ("CRTC_X", property::Value::SignedRange(0)),
            ("CRTC_Y", property::Value::SignedRange(0)),
            ("CRTC_W", property::Value::UnsignedRange(width as u64)),
            ("CRTC_H", property::Value::UnsignedRange(height as u64)),
        ];
        for (name, value) in plane_props {
            request.add_property(plane, find_prop(card, plane, name)?, value);
        }
        card.atomic_commit(AtomicCommitFlags::ALLOW_MODESET, request)?;
        tracing::info!(
            "display: {width}x{height} panel, pitch {pitch}, {:?} clips",
            panel.shape
        );
        start_watchdog();
        Ok(panel)
    }

    pub fn open_fake(fd: OwnedFd) -> Result<Panel> {
        let (width, height) = FAKE_SIZE;
        let len = FAKE_PITCH * 4 * width;
        let actual = nix::sys::stat::fstat(fd.as_raw_fd())?.st_size as usize;
        if actual < len {
            bail!("fake display fd holds {actual} bytes, need {len}");
        }
        let map = map(fd.as_fd(), len, 0)?;
        Ok(Panel {
            kind: Kind::Fake(fd),
            map,
            map_len: len,
            pitch: FAKE_PITCH,
            size: (width, height),
            shape: ClipShape::from_env(),
        })
    }

    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the mapping is ours, writable and map_len bytes long.
        unsafe { std::slice::from_raw_parts_mut(self.map.as_ptr(), self.map_len / 4) }
    }

    /// Copies the damaged parts of a landscape frame and flushes them. An
    /// error means the device is unusable (often: revoked) and must be
    /// dropped. Returns what was flushed, if anything was.
    pub fn present(
        &mut self,
        frame: &[u32],
        stride: usize,
        damage: &[Rect],
    ) -> Result<Option<Flush>> {
        let (width, height) = self.size;
        let pitch = self.pitch;
        let mut clips = Vec::with_capacity(damage.len());
        for rect in damage.iter().filter_map(|r| r.clamp(width, height)) {
            copy_rotated(frame, stride, height, rect, self.pixels(), pitch);
            let r = rect.rotated(height);
            clips.push(ClipRect::new(
                r.x as u16,
                r.y as u16,
                (r.x + r.w) as u16,
                (r.y + r.h) as u16,
            ));
        }
        let (mut clips, merged) = shape_clips(clips, self.shape, height as u16, width as u16);
        let padded = avoid_full_packets(&mut clips, height as u16, width as u16);
        let Kind::Drm { card, fb, .. } = &self.kind else {
            return Ok(None);
        };
        if clips.is_empty() {
            return Ok(None);
        }
        let pixels = clips.iter().map(clip_area).sum();
        let start = Instant::now();
        FLUSH_STARTED.store(epoch_ms(), Ordering::Relaxed);
        let result = card.dirty_framebuffer(*fb, &clips);
        FLUSH_STARTED.store(0, Ordering::Relaxed);
        let flush = Flush {
            elapsed: start.elapsed(),
            clips: clips.len(),
            merged,
            pixels,
        };
        if tracing::enabled!(tracing::Level::DEBUG) {
            let rects: Vec<String> = clips
                .iter()
                .map(|c| {
                    format!(
                        "{},{}+{}x{}",
                        c.x1(),
                        c.y1(),
                        c.x2() - c.x1(),
                        c.y2() - c.y1()
                    )
                })
                .collect();
            tracing::debug!(
                "flush: {:.1} ms, {} clip(s) [{}]{}, {} px, {} B request{}, {}",
                flush.elapsed.as_secs_f64() * 1e3,
                flush.clips,
                rects.join(" "),
                if merged > 0 {
                    format!(" merged from {merged}")
                } else {
                    String::new()
                },
                pixels,
                request_len(&clips),
                if padded > 0 {
                    format!(" ({padded} row(s) added off a USB packet boundary)")
                } else {
                    String::new()
                },
                match &result {
                    Ok(()) => "ok".to_string(),
                    Err(error) => format!("error: {error}"),
                }
            );
        }
        result?;
        Ok(Some(flush))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(c: &ClipRect) -> (u16, u16, u16, u16) {
        (c.x1(), c.y1(), c.x2(), c.y2())
    }

    #[test]
    fn damage_clips_pass_through_until_too_many() {
        let few = vec![
            ClipRect::new(10, 100, 30, 120),
            ClipRect::new(5, 500, 9, 510),
        ];
        let (out, merged) = shape_clips(few, ClipShape::Damage, 60, 2008);
        assert_eq!(merged, 0);
        assert_eq!(
            out.iter().map(rect).collect::<Vec<_>>(),
            [(10, 100, 30, 120), (5, 500, 9, 510)]
        );

        let many = (0..20)
            .map(|i| ClipRect::new(i, i * 10, i + 1, i * 10 + 5))
            .collect();
        let (out, merged) = shape_clips(many, ClipShape::Damage, 60, 2008);
        assert_eq!(merged, 20);
        assert_eq!(out.iter().map(rect).collect::<Vec<_>>(), [(0, 0, 20, 195)]);
    }

    #[test]
    fn flushes_too_fast_for_an_answer_were_refused() {
        let flush = |micros| Flush {
            elapsed: Duration::from_micros(micros),
            clips: 1,
            merged: 0,
            pixels: 5408,
        };
        // As measured on a MacBook Pro (see the top of this file).
        assert!(flush(100).refused() && flush(700).refused());
        assert!(!flush(1000).refused() && !flush(1_000_000).refused());
    }

    #[test]
    fn bands_span_the_panel_and_join_where_they_touch() {
        let clips = vec![
            ClipRect::new(20, 300, 40, 320),
            ClipRect::new(10, 100, 30, 120),
            ClipRect::new(0, 115, 5, 130),
        ];
        let (out, merged) = shape_clips(clips, ClipShape::Bands, 60, 2008);
        assert_eq!(merged, 0);
        assert_eq!(
            out.iter().map(rect).collect::<Vec<_>>(),
            [(0, 100, 60, 130), (0, 300, 60, 320)]
        );
    }

    #[test]
    fn request_len_matches_the_driver() {
        // From the 2026-12-17 log: lost, 33280 = 65 * 512.
        let lost = [
            ClipRect::new(0, 1559, 60, 1719),
            ClipRect::new(0, 1959, 60, 1983),
        ];
        assert_eq!(request_len(&lost), 33280);
        assert_eq!(request_len(&[ClipRect::new(0, 0, 60, 2008)]), 361584);
    }

    #[test]
    fn requests_never_end_on_a_packet_boundary() {
        let mut lost = [
            ClipRect::new(0, 1559, 60, 1719),
            ClipRect::new(0, 1959, 60, 1983),
        ];
        assert_eq!(avoid_full_packets(&mut lost, 60, 2008), 1);
        assert_eq!(rect(&lost[1]), (0, 1959, 60, 1984));
        assert_ne!(request_len(&lost) % USB_PACKET, 0);

        // Every single clip of every size, and clips at the panel's edges.
        for w in 1..=60u16 {
            for h in 1..=400u16 {
                for y in [0, 2008 - h] {
                    let mut clips = [ClipRect::new(0, y, w, y + h)];
                    avoid_full_packets(&mut clips, 60, 2008);
                    assert_ne!(request_len(&clips) % USB_PACKET, 0, "{w}x{h} at {y}");
                    let c = clips[0];
                    assert!(c.x2() <= 60 && c.y2() <= 2008);
                }
            }
        }
        let mut whole = [ClipRect::new(0, 0, 60, 2008)];
        assert_eq!(avoid_full_packets(&mut whole, 60, 2008), 0);
    }

    #[test]
    fn full_sends_the_panel_and_nothing_stays_nothing() {
        let (out, _) = shape_clips(vec![ClipRect::new(1, 2, 3, 4)], ClipShape::Full, 60, 2008);
        assert_eq!(out.iter().map(rect).collect::<Vec<_>>(), [(0, 0, 60, 2008)]);
        assert!(shape_clips(Vec::new(), ClipShape::Full, 60, 2008)
            .0
            .is_empty());
    }
}
