//! Letting the shell draw on the GPU (`gpu = true`; experimental).
//!
//! The Touch Bar is a USB display, so a frame always ends up in system memory:
//! we still composite, rotate and send it on the CPU. Only the shell's own
//! drawing moves to the GPU. It hands us dmabufs, which must be linear because
//! pixman reads them through a mapping. Reading waits for the GPU to finish
//! (implicit sync, `DMA_BUF_IOCTL_SYNC`).

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use smithay::backend::allocator::{Format, Fourcc, Modifier};
use smithay::reexports::wayland_server::DisplayHandle;
use smithay::wayland::dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufState};

use crate::rotate::Rect;
use crate::state::State;

const FORMATS: [Fourcc; 4] = [
    Fourcc::Argb8888,
    Fourcc::Xrgb8888,
    Fourcc::Abgr8888,
    Fourcc::Xbgr8888,
];

/// Tells clients which GPU to use and that buffers must be linear. Without
/// this global Mesa falls back to llvmpipe and `wl_shm`.
pub fn advertise(
    dmabuf: &mut DmabufState,
    display: &DisplayHandle,
) -> anyhow::Result<DmabufGlobal> {
    let node = render_node().ok_or_else(|| anyhow::anyhow!("no GPU render node"))?;
    let device = std::fs::metadata(&node)?.rdev();
    let formats = FORMATS.map(|code| Format {
        code,
        modifier: Modifier::Linear,
    });
    let feedback = DmabufFeedbackBuilder::new(device, formats).build()?;
    tracing::info!("the shell may draw on {}", node.display());
    Ok(dmabuf.create_global_with_default_feedback::<State>(display, &feedback))
}

/// The render node to draw on, preferring Intel's: models with a second GPU
/// would otherwise keep it awake, and reading back from its memory is slow.
fn render_node() -> Option<PathBuf> {
    let mut nodes: Vec<(bool, PathBuf)> = std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
        .map(|entry| {
            let driver = std::fs::read_link(entry.path().join("device/driver"));
            let intel = driver.is_ok_and(|d| d.ends_with("i915") || d.ends_with("xe"));
            (!intel, Path::new("/dev/dri").join(entry.file_name()))
        })
        .collect();
    nodes.sort();
    nodes.into_iter().map(|(_, node)| node).next()
}

/// Columns compared as one; a changed pixel resends at most this many.
const TILE: usize = 16;

/// The parts of `damage` where `frame` differs from `shown`, which is brought
/// up to date. Qt damages the whole surface whenever it draws with OpenGL, and
/// sending all of it over USB for every frame would be a waste. `stride` (in
/// pixels) applies to both.
pub fn changed(
    frame: &[u32],
    shown: &mut [u32],
    stride: usize,
    size: (usize, usize),
    damage: &[Rect],
) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for rect in damage.iter().filter_map(|r| r.clamp(size.0, size.1)) {
        let end = rect.x + rect.w;
        // Only tiles of the same damage rectangle are joined.
        let first = out.len();
        for x in (rect.x..end).step_by(TILE) {
            let w = TILE.min(end - x);
            let mut rows: Option<(usize, usize)> = None;
            for y in rect.y..rect.y + rect.h {
                let at = y * stride + x;
                let (new, old) = (&frame[at..at + w], &mut shown[at..at + w]);
                if new != old {
                    old.copy_from_slice(new);
                    rows = Some((rows.map_or(y, |(top, _)| top), y + 1));
                }
            }
            let Some((top, bottom)) = rows else { continue };
            match out[first..].last_mut() {
                Some(last) if last.x + last.w == x => {
                    let y = last.y.min(top);
                    last.h = bottom.max(last.y + last.h) - y;
                    last.y = y;
                    last.w += w;
                }
                _ => out.push(Rect::new(x, top, w, bottom - top)),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (usize, usize) = (100, 10);
    const STRIDE: usize = 104;

    fn diff(frame: &[u32], shown: &mut [u32], damage: Rect) -> Vec<Rect> {
        changed(frame, shown, STRIDE, SIZE, &[damage])
    }

    #[test]
    fn only_changed_tiles_are_damaged_and_only_once() {
        let all = Rect::new(0, 0, SIZE.0, SIZE.1);
        let mut frame = vec![0u32; STRIDE * SIZE.1];
        let mut shown = frame.clone();
        assert_eq!(diff(&frame, &mut shown, all), []);

        frame[2 * STRIDE + 15] = 1;
        frame[5 * STRIDE + 16] = 1;
        frame[9 * STRIDE + 99] = 1;
        assert_eq!(
            diff(&frame, &mut shown, all),
            [Rect::new(0, 2, 32, 4), Rect::new(96, 9, 4, 1)]
        );
        assert_eq!(shown, frame);
        assert_eq!(diff(&frame, &mut shown, all), []);
    }

    #[test]
    fn changes_outside_the_damage_wait_for_theirs() {
        let mut frame = vec![0u32; STRIDE * SIZE.1];
        let mut shown = frame.clone();
        frame[50] = 1;
        assert_eq!(diff(&frame, &mut shown, Rect::new(0, 0, 40, 10)), []);
        assert_eq!(
            diff(&frame, &mut shown, Rect::new(40, 0, 500, 500)),
            [Rect::new(40, 0, 16, 1)]
        );
    }
}
