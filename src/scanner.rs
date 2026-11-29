//! Background recursive `.flac` discovery with `lofty` metadata.
//!
//! The scanner never touches GPUI: it takes plain paths and streams
//! [`EncodeEvent`] batches back through a channel, so the UI thread only ever
//! sees immutable data.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flume::Sender;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use walkdir::WalkDir;

use crate::models::{EncodeEvent, TrackItem};

/// Tracks per channel message. Keeps the UI repaint cost bounded while a
/// 10,000 file library streams in.
const BATCH_SIZE: usize = 64;

/// Metadata pulled from one file.
#[derive(Clone, Debug, Default)]
struct TrackMetadata {
    artist: Option<String>,
    title: Option<String>,
    album: Option<String>,
    duration: Option<Duration>,
    sample_rate: Option<u32>,
    bit_depth: Option<u16>,
}

/// Start a recursive scan on a background thread.
///
/// `known` holds the paths already in the queue so re-adding a folder does not
/// create duplicates. Returns the cancel token for the scan.
pub fn spawn_scan(
    paths: Vec<PathBuf>,
    known: HashSet<PathBuf>,
    events: Sender<EncodeEvent>,
) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    std::thread::Builder::new()
        .name("flac-scanner".to_string())
        .spawn(move || scan(paths, known, worker_cancel, events))
        .ok();
    cancel
}

/// Blocking scan body, split out so it can also be driven from tests.
fn scan(
    paths: Vec<PathBuf>,
    known: HashSet<PathBuf>,
    cancel: Arc<AtomicBool>,
    events: Sender<EncodeEvent>,
) {
    let mut seen = known;
    let mut batch = Vec::with_capacity(BATCH_SIZE);
    let mut added = 0usize;
    let mut duplicates = 0usize;
    let mut id = 0u64;

    let flush = |batch: &mut Vec<TrackItem>, events: &Sender<EncodeEvent>| {
        if !batch.is_empty() {
            let _ = events.send(EncodeEvent::Scanned(std::mem::take(batch)));
        }
    };

    for path in paths {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let root = path.is_dir().then(|| path.clone());

        if !path.exists() {
            let _ = events.send(EncodeEvent::ScanFailed(format!(
                "{} does not exist",
                path.display()
            )));
            continue;
        }

        for candidate in discover(&path) {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if !seen.insert(candidate.clone()) {
                duplicates += 1;
                continue;
            }
            let relative_dir = root
                .as_deref()
                .and_then(|root| candidate.strip_prefix(root).ok())
                .and_then(|relative| relative.parent().map(Path::to_path_buf))
                .unwrap_or_default();

            let mut item = TrackItem::new(id, candidate.clone(), relative_dir);
            id += 1;
            item.input_bytes = fs::metadata(&candidate).map(|m| m.len()).unwrap_or(0);
            apply_metadata(&mut item, read_metadata(&candidate));

            batch.push(item);
            added += 1;
            if batch.len() >= BATCH_SIZE {
                flush(&mut batch, &events);
            }
        }
    }

    flush(&mut batch, &events);
    let _ = events.send(EncodeEvent::ScanFinished { added, duplicates });
}

/// Yield every `.flac` file under `path` (or `path` itself).
fn discover(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return is_flac(path).then(|| path.to_path_buf()).into_iter().collect();
    }
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|entry| is_flac(entry))
        .collect()
}

fn is_flac(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("flac"))
}

fn apply_metadata(item: &mut TrackItem, metadata: TrackMetadata) {
    item.artist = metadata.artist;
    item.title = metadata.title;
    item.album = metadata.album;
    item.duration = metadata.duration;
    item.sample_rate = metadata.sample_rate;
    item.bit_depth = metadata.bit_depth;
}

/// Read tags and stream properties, tolerating files `lofty` cannot parse.
fn read_metadata(path: &Path) -> TrackMetadata {
    let Ok(tagged) = lofty::read_from_path(path) else {
        return TrackMetadata::default();
    };
    let properties = tagged.properties();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());

    TrackMetadata {
        artist: tag
            .and_then(|tag| tag.artist())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        title: tag
            .and_then(|tag| tag.title())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        album: tag
            .and_then(|tag| tag.album())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        duration: Some(properties.duration()),
        sample_rate: properties.sample_rate(),
        bit_depth: properties.bit_depth().map(u16::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flac2opus-scan-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    #[test]
    fn nested_flac_files_are_discovered_and_rooted() {
        let dir = scratch_dir("nested");
        let album = dir.join("Artist").join("Album");
        fs::create_dir_all(&album).expect("create album dir");
        fs::write(album.join("01.flac"), b"not really flac").expect("write fake flac");
        fs::write(album.join("cover.jpg"), b"not audio").expect("write jpg");
        fs::write(dir.join("notes.txt"), b"ignore").expect("write txt");

        let (sender, receiver) = flume::unbounded();
        scan(
            vec![dir.clone()],
            HashSet::new(),
            Arc::new(AtomicBool::new(false)),
            sender,
        );

        let mut items = Vec::new();
        let mut added = 0;
        while let Ok(event) = receiver.try_recv() {
            match event {
                EncodeEvent::Scanned(batch) => items.extend(batch),
                EncodeEvent::ScanFinished { added: count, .. } => added = count,
                _ => {}
            }
        }

        assert_eq!(added, 1);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].relative_dir, PathBuf::from("Artist").join("Album"));
        assert!(items[0].input_bytes > 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn already_known_paths_are_not_added_twice() {
        let dir = scratch_dir("dedupe");
        let file = dir.join("song.flac");
        fs::write(&file, b"x").expect("write file");

        let mut known = HashSet::new();
        known.insert(file.clone());

        let (sender, receiver) = flume::unbounded();
        scan(
            vec![dir.clone(), file],
            known,
            Arc::new(AtomicBool::new(false)),
            sender,
        );

        let mut finished = None;
        while let Ok(event) = receiver.try_recv() {
            if let EncodeEvent::ScanFinished { added, duplicates } = event {
                finished = Some((added, duplicates));
            }
        }
        assert_eq!(finished, Some((0, 2)));

        let _ = fs::remove_dir_all(&dir);
    }
}
