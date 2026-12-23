use crate::cache::Pieces;
use anyhow::{ensure, Result};
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{FileInfos, ManagedTorrentShared, TorrentMetadata};
use std::io::IoSlice;
use std::path::{Component, Path};

/// Stores one file of a torrent. The other files of a pack are never opened,
/// because iOS allows an app only 256 open files.
#[derive(Clone)]
pub(crate) struct SelectedFileStorage {
    pub selected: usize,
    pub pieces: Pieces,
}

impl StorageFactory for SelectedFileStorage {
    type Storage = SelectedFile;
    fn create(
        &self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<Self::Storage> {
        ensure!(
            metadata.lengths().total_pieces() <= 262144,
            "too many torrent pieces"
        );
        let mut paths = std::collections::HashSet::new();
        for file in &metadata.file_infos {
            ensure!(!file.attrs.symlink, "torrent symlinks are unsupported");
            ensure!(
                file.attrs.padding || paths.insert(file.relative_filename.clone()),
                "duplicate torrent path"
            );
            ensure!(safe_path(&file.relative_filename), "unsafe torrent path");
        }
        Ok(SelectedFile {
            files: Box::new(FilesystemStorageFactory::default().create(shared, metadata)?),
            selected: self.selected,
            pieces: self.pieces.clone(),
            offsets: metadata
                .file_infos
                .iter()
                .map(|file| file.offset_in_torrent)
                .collect(),
            piece_length: metadata.lengths().default_piece_length().into(),
        })
    }
    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

pub(crate) struct SelectedFile {
    files: Box<dyn TorrentStorage>,
    selected: usize,
    pieces: Pieces,
    offsets: Vec<u64>,
    piece_length: u64,
}

impl SelectedFile {
    /// librqbit never writes across pieces.
    fn before_write(&self, file: usize, offset: u64) {
        let piece = (self.offsets[file] + offset) / self.piece_length;
        self.pieces.add(piece as u32);
    }
}

impl TorrentStorage for SelectedFile {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        let mut file_infos = metadata.file_infos.clone();
        skip_unneeded(&mut file_infos, self.selected);
        let needed = TorrentMetadata {
            info: metadata.info.clone(),
            torrent_bytes: metadata.torrent_bytes.clone(),
            info_bytes: metadata.info_bytes.clone(),
            file_infos,
        };
        self.files.init(shared, &needed)
    }
    fn pread_exact(&self, file: usize, offset: u64, buffer: &mut [u8]) -> Result<()> {
        self.files.pread_exact(file, offset, buffer)
    }
    fn pwrite_all(&self, file: usize, offset: u64, buffer: &[u8]) -> Result<()> {
        self.before_write(file, offset);
        self.files.pwrite_all(file, offset, buffer)
    }
    fn pwrite_all_vectored(
        &self,
        file: usize,
        offset: u64,
        buffers: [IoSlice<'_>; 2],
    ) -> Result<usize> {
        self.before_write(file, offset);
        self.files.pwrite_all_vectored(file, offset, buffers)
    }
    fn remove_file(&self, file: usize, path: &Path) -> Result<()> {
        self.files.remove_file(file, path)
    }
    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        self.files.remove_directory_if_empty(path)
    }
    fn ensure_file_length(&self, file: usize, length: u64) -> Result<()> {
        self.files.ensure_file_length(file, length)
    }
    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Self {
            files: self.files.take()?,
            selected: self.selected,
            pieces: self.pieces.clone(),
            offsets: self.offsets.clone(),
            piece_length: self.piece_length,
        }))
    }
}

/// The filesystem storage does not open padding files, so mark every file that
/// shares no piece with the selected one as padding.
fn skip_unneeded(files: &mut FileInfos, selected: usize) {
    let Some(needed) = files.get(selected).map(|file| file.piece_range.clone()) else {
        return;
    };
    for file in files {
        let shares_piece =
            file.piece_range.start < needed.end && needed.start < file.piece_range.end;
        file.attrs.padding |= !shares_piece;
    }
}

/// Space the selected file can take: its own bytes, the pieces it shares with
/// its neighbors, and room for filesystem overhead.
pub(crate) fn required_space(size: u64, piece_length: u64) -> u64 {
    size.saturating_add(2 * piece_length)
        .saturating_add(16 * 1024 * 1024)
}

fn safe_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.as_os_str().len() <= 1024
        && path.components().count() <= 16
        && path.components().all(|p| matches!(p, Component::Normal(_)))
        && !path.to_string_lossy().contains('\\')
}

#[cfg(test)]
mod tests {
    use super::*;
    use librqbit::file_info::FileInfo;

    #[test]
    fn opens_only_files_that_share_a_piece_with_the_selected_one() {
        let file = |piece_range| FileInfo {
            relative_filename: "file".into(),
            offset_in_torrent: 0,
            piece_range,
            attrs: Default::default(),
            len: 1,
        };
        let mut files = vec![file(0..4), file(3..6), file(5..9), file(9..12)];
        skip_unneeded(&mut files, 2);
        let skipped: Vec<_> = files.iter().map(|file| file.attrs.padding).collect();
        assert_eq!(skipped, [true, false, false, true]);
    }
    #[test]
    fn required_space_does_not_overflow() {
        assert_eq!(required_space(1, 1024), 1 + 2048 + 16 * 1024 * 1024);
        assert_eq!(required_space(u64::MAX, 1024), u64::MAX);
    }
    #[test]
    fn rejects_paths_that_escape_private_storage() {
        for path in [
            "../movie.mkv",
            "/movie.mkv",
            "a/../../movie.mkv",
            "a\\..\\movie.mkv",
            "",
        ] {
            assert!(!safe_path(Path::new(path)), "{path}");
        }
        assert!(safe_path(Path::new("series/episode.mkv")));
    }
}
