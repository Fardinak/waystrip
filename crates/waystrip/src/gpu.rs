//! Letting the shell draw on the GPU (`gpu = true`; experimental).
//!
//! The Touch Bar is a USB display, so a frame always ends up in system memory:
//! we still rotate and send it on the CPU. Only the shell's own
//! drawing moves to the GPU. It hands us dmabufs, which must be linear because
//! pixman reads them through a mapping. Reading waits for the GPU to finish
//! (implicit sync, `DMA_BUF_IOCTL_SYNC`).

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::Context;
use smithay::backend::allocator::dmabuf::{
    Dmabuf, DmabufMapping, DmabufMappingMode, DmabufSyncFlags, WeakDmabuf,
};
use smithay::backend::allocator::{Buffer, Format, Fourcc, Modifier};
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

const NODE_ENV: &str = "WAYSTRIP_RENDER_NODE";

/// Tells clients which GPU to use and that buffers must be linear. Without
/// this global Mesa falls back to llvmpipe and `wl_shm`.
pub fn advertise(
    dmabuf: &mut DmabufState,
    display: &DisplayHandle,
) -> anyhow::Result<DmabufGlobal> {
    let node = render_node().ok_or_else(|| anyhow::anyhow!("no GPU render node"))?;
    let device = std::fs::metadata(&node)
        .with_context(|| node.display().to_string())?
        .rdev();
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
/// `WAYSTRIP_RENDER_NODE` overrides it.
fn render_node() -> Option<PathBuf> {
    if let Some(node) = std::env::var_os(NODE_ENV) {
        return Some(node.into());
    }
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

/// Mappings of the shell's buffers, kept while they exist: it cycles through a
/// few, and mapping one anew for each frame costs as much as reading it.
#[derive(Default)]
pub struct Mappings(Vec<(WeakDmabuf, DmabufMapping)>);

impl Mappings {
    /// Calls `read` with the pixels of `buffer` and its stride in pixels, once
    /// the GPU is done with it. `None` if it isn't a plain linear XRGB or ARGB
    /// buffer of `size`; the alpha is left in.
    pub fn read<T>(
        &mut self,
        buffer: &Dmabuf,
        size: (usize, usize),
        read: impl FnOnce(&[u32], usize) -> T,
    ) -> Option<T> {
        let format = buffer.format();
        let stride = buffer.strides().next()? as usize;
        if !matches!(format.code, Fourcc::Argb8888 | Fourcc::Xrgb8888)
            || format.modifier != Modifier::Linear
            || buffer.num_planes() != 1
            || buffer.y_inverted()
            || (buffer.width() as usize, buffer.height() as usize) != size
            || !stride.is_multiple_of(4)
        {
            return None;
        }
        self.0.retain(|(known, _)| !known.is_gone());
        let known = |(known, _): &(WeakDmabuf, _)| known.upgrade().as_ref() == Some(buffer);
        let index = match self.0.iter().position(known) {
            Some(index) => index,
            None => {
                let mapping = buffer.map_plane(0, DmabufMappingMode::READ).ok()?;
                self.0.push((buffer.weak(), mapping));
                self.0.len() - 1
            }
        };
        let mapping = &self.0[index].1;
        let len = stride / 4 * size.1;
        if mapping.length() < len * 4 || !(mapping.ptr() as usize).is_multiple_of(align_of::<u32>())
        {
            return None;
        }
        let flags = DmabufSyncFlags::READ;
        buffer.sync_plane(0, DmabufSyncFlags::START | flags).ok()?;
        // SAFETY: the mapping is that long and aligned, and lives in `self`.
        // The shell doesn't draw to a buffer before we release it.
        let pixels = unsafe { std::slice::from_raw_parts(mapping.ptr() as *const u32, len) };
        let result = read(pixels, stride / 4);
        let _ = buffer.sync_plane(0, DmabufSyncFlags::END | flags);
        Some(result)
    }
}

/// Columns compared as one; a changed pixel resends at most this many.
const TILE: usize = 16;
/// The part of a pixel that shows.
const RGB: u32 = 0xff_ffff;

/// The parts of `damage` where `frame` differs from `shown`, which is brought
/// up to date, without the alpha. Qt damages the whole surface whenever it draws with OpenGL, and
/// sending all of it over USB for every frame would be a waste. `stride` (in
/// pixels) is `frame`'s; `shown` has none to spare.
pub fn changed(
    frame: &[u32],
    stride: usize,
    shown: &mut [u32],
    size: (usize, usize),
    damage: &[Rect],
) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    let mut tiles: Vec<Option<(usize, usize)>> = Vec::new();
    for rect in damage.iter().filter_map(|r| r.clamp(size.0, size.1)) {
        let end = rect.x + rect.w;
        // The first and last changed row of each tile.
        tiles.clear();
        tiles.resize(rect.w.div_ceil(TILE), None);
        for y in rect.y..rect.y + rect.h {
            let new = &frame[y * stride..][rect.x..end];
            let old = &mut shown[y * size.0..][rect.x..end];
            let (new, new_rest) = new.as_chunks::<TILE>();
            let (old, old_rest) = old.as_chunks_mut::<TILE>();
            let mut mark = |i: usize| {
                let tile: &mut Option<(usize, usize)> = &mut tiles[i];
                *tile = Some((tile.map_or(y, |(top, _)| top), y + 1));
            };
            for (i, (new, old)) in new.iter().zip(old).enumerate() {
                // Without a branch for each pixel, this is a few SIMD instructions.
                let differ = new.iter().zip(&*old).fold(0, |d, (n, o)| d | (n ^ o));
                if differ & RGB != 0 {
                    *old = new.map(|p| p & RGB);
                    mark(i);
                }
            }
            if new_rest
                .iter()
                .zip(&*old_rest)
                .any(|(n, o)| (n ^ o) & RGB != 0)
            {
                for (new, old) in new_rest.iter().zip(old_rest) {
                    *old = new & RGB;
                }
                mark(new.len());
            }
        }
        // Only tiles of the same damage rectangle are joined.
        let first = out.len();
        for (i, tile) in tiles.iter().enumerate() {
            let Some((top, bottom)) = *tile else { continue };
            let x = rect.x + i * TILE;
            let w = TILE.min(end - x);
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
        changed(frame, STRIDE, shown, SIZE, &[damage])
    }

    #[test]
    fn only_changed_tiles_are_damaged_and_only_once() {
        let all = Rect::new(0, 0, SIZE.0, SIZE.1);
        let mut frame = vec![0u32; STRIDE * SIZE.1];
        let mut shown = vec![0u32; SIZE.0 * SIZE.1];
        assert_eq!(diff(&frame, &mut shown, all), []);

        frame[2 * STRIDE + 15] = 1;
        frame[5 * STRIDE + 16] = 1;
        frame[9 * STRIDE + 99] = 1;
        assert_eq!(
            diff(&frame, &mut shown, all),
            [Rect::new(0, 2, 32, 4), Rect::new(96, 9, 4, 1)]
        );
        for (new, old) in frame.chunks(STRIDE).zip(shown.chunks(SIZE.0)) {
            assert_eq!(&new[..SIZE.0], old);
        }
        // Only alpha.
        frame[3] |= 0xff00_0000;
        assert_eq!(diff(&frame, &mut shown, all), []);
    }

    #[test]
    fn changes_outside_the_damage_wait_for_theirs() {
        let mut frame = vec![0u32; STRIDE * SIZE.1];
        let mut shown = vec![0u32; SIZE.0 * SIZE.1];
        frame[50] = 1;
        assert_eq!(diff(&frame, &mut shown, Rect::new(0, 0, 40, 10)), []);
        assert_eq!(
            diff(&frame, &mut shown, Rect::new(40, 0, 500, 500)),
            [Rect::new(40, 0, 16, 1)]
        );
    }
}
