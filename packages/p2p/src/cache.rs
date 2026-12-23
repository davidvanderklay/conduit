//! Keeps a video that is larger than the cache on disk only around the viewer.

use anyhow::Result;
use librqbit::ManagedTorrent;
use std::{
    collections::BTreeSet,
    fs::File,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// Space is freed in whole blocks. NTFS has the largest ones of our filesystems.
const BLOCK: u64 = 64 * 1024;

/// The pieces with data on disk, finished or not.
#[derive(Clone, Default)]
pub(crate) struct Pieces(Arc<Mutex<BTreeSet<u32>>>);

impl Pieces {
    /// Must be called before writing to the piece.
    pub fn add(&self, piece: u32) {
        self.0.lock().unwrap().insert(piece);
    }
    pub fn len(&self) -> u64 {
        self.0.lock().unwrap().len() as u64
    }
}

/// Where the video is within its torrent.
pub(crate) struct Layout {
    pub offset: u64,
    pub size: u64,
    pub piece_length: u64,
}

impl Layout {
    pub fn piece_at(&self, position: u64) -> u32 {
        ((self.offset + position.min(self.size - 1)) / self.piece_length) as u32
    }

    /// The blocks of the video that held only this piece.
    fn freed_by(&self, piece: u32, on_disk: &BTreeSet<u32>) -> Range<u64> {
        let start = (u64::from(piece) * self.piece_length).saturating_sub(self.offset);
        let end = ((u64::from(piece) + 1) * self.piece_length - self.offset).min(self.size);
        let in_use = |block: u64| {
            let pieces = self.piece_at(block * BLOCK)..=self.piece_at(block * BLOCK + BLOCK - 1);
            on_disk.range(pieces).next().is_some()
        };
        let mut blocks = start / BLOCK..end.div_ceil(BLOCK);
        while !blocks.is_empty() && in_use(blocks.start) {
            blocks.start += 1;
        }
        while !blocks.is_empty() && in_use(blocks.end - 1) {
            blocks.end -= 1;
        }
        blocks.start * BLOCK..blocks.end * BLOCK
    }
}

pub(crate) struct Cache {
    pub video: PathBuf,
    pub layout: Layout,
    pub pieces: Pieces,
}

impl Cache {
    /// How far ahead of each reader to download. A quarter of the cache is left
    /// for the start and end of the video and for what was just watched.
    pub fn lookahead(capacity: u64, readers: usize) -> u64 {
        capacity / 4 * 3 / readers as u64
    }

    /// Deletes the pieces farthest from the viewer until the cache fits again.
    /// The start and end stay, because players read their index there.
    pub fn trim(&self, torrent: &ManagedTorrent, position: u64, capacity: u64) -> Result<()> {
        let layout = &self.layout;
        let mut excess = (self.pieces.len() * layout.piece_length)
            .saturating_sub(capacity / 16 * 15)
            .div_ceil(layout.piece_length);
        if excess == 0 {
            return Ok(());
        }
        let kept = capacity / 32;
        let middle = layout.piece_at(kept) + 1..layout.piece_at(layout.size.saturating_sub(kept));
        let viewer = layout.piece_at(position);
        let mut candidates: Vec<_> = self
            .pieces
            .0
            .lock()
            .unwrap()
            .iter()
            .copied()
            .filter(|piece| middle.contains(piece))
            .collect();
        candidates.sort_unstable_by_key(|piece| std::cmp::Reverse(piece.abs_diff(viewer)));
        let video = File::options().write(true).open(&self.video)?;
        for piece in candidates {
            if excess == 0 {
                break;
            }
            let deleted = torrent.forget_piece(piece, || {
                let mut on_disk = self.pieces.0.lock().unwrap();
                on_disk.remove(&piece);
                Ok(free(&video, layout.freed_by(piece, &on_disk))?)
            })?;
            excess -= u64::from(deleted);
        }
        Ok(())
    }
}

/// Whether the filesystem can free part of a file.
pub(crate) fn can_free(directory: &Path) -> bool {
    let probe = || {
        let mut file = tempfile::tempfile_in(directory)?;
        file.write_all(&[1; 2 * BLOCK as usize])?;
        free(&file, 0..BLOCK)
    };
    probe().is_ok()
}

fn free(file: &File, range: Range<u64>) -> std::io::Result<()> {
    if range.is_empty() {
        return Ok(());
    }
    free_range(file, range.start as i64, range.end as i64)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn free_range(file: &File, start: i64, end: i64) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let mode = libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE;
    // SAFETY: the descriptor is open for the whole call.
    match unsafe { libc::fallocate64(file.as_raw_fd(), mode, start, end - start) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

#[cfg(target_vendor = "apple")]
fn free_range(file: &File, start: i64, end: i64) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let hole = libc::fpunchhole_t {
        fp_flags: 0,
        reserved: 0,
        fp_offset: start,
        fp_length: end - start,
    };
    // SAFETY: the descriptor is open and `hole` outlives the call.
    match unsafe { libc::fcntl(file.as_raw_fd(), libc::F_PUNCHHOLE, &hole) } {
        -1 => Err(std::io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(windows)]
fn free_range(file: &File, start: i64, end: i64) -> std::io::Result<()> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr};
    use windows_sys::Win32::System::{
        Ioctl::{FILE_ZERO_DATA_INFORMATION, FSCTL_SET_SPARSE, FSCTL_SET_ZERO_DATA},
        IO::DeviceIoControl,
    };
    let control = |code: u32, input: *const c_void, size: usize| {
        let mut returned = 0;
        // SAFETY: the handle is open and `input` points to `size` readable bytes.
        let done = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                code,
                input,
                size as u32,
                ptr::null_mut(),
                0,
                &mut returned,
                ptr::null_mut(),
            )
        };
        match done {
            0 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        }
    };
    let zeroes = FILE_ZERO_DATA_INFORMATION {
        FileOffset: start,
        BeyondFinalZero: end,
    };
    // Zeroing frees space only in a sparse file.
    control(FSCTL_SET_SPARSE, ptr::null(), 0)?;
    control(
        FSCTL_SET_ZERO_DATA,
        ptr::from_ref(&zeroes).cast(),
        size_of_val(&zeroes),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frees_only_blocks_that_no_other_piece_uses() {
        // Pieces of 100 KiB, starting 10 KiB before the video.
        let layout = Layout {
            offset: 10 * 1024,
            size: 1024 * 1024,
            piece_length: 100 * 1024,
        };
        let freed = |piece, on_disk: &[u32]| {
            let range = layout.freed_by(piece, &on_disk.iter().copied().collect());
            range.start / BLOCK..range.end / BLOCK
        };
        // Piece 1 covers 90..190 KiB, in the blocks 64..128 and 128..192.
        assert_eq!(freed(1, &[]), 1..3);
        assert_eq!(freed(1, &[0]), 2..3);
        assert_eq!(freed(1, &[2]), 1..2);
        assert!(freed(1, &[0, 2]).is_empty());
        assert_eq!(freed(0, &[]), 0..2);
        assert_eq!(freed(10, &[]), 15..16);
    }

    #[test]
    fn freeing_keeps_the_rest_of_the_file() {
        let directory = tempfile::tempdir().unwrap();
        assert!(can_free(directory.path()));
        let path = directory.path().join("video");
        std::fs::write(&path, vec![7; 4 * BLOCK as usize]).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.sync_all().unwrap();
        free(&file, BLOCK..3 * BLOCK).unwrap();
        file.sync_all().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(file.metadata().unwrap().blocks() * 512, 2 * BLOCK);
        }
        let block = |value| vec![value; BLOCK as usize];
        let expected = [block(7), block(0), block(0), block(7)].concat();
        assert!(std::fs::read(&path).unwrap() == expected);
    }
}
