//! Plain data types shared by the scanner, the encoder and the UI.
//!
//! Nothing in this module touches the filesystem or a GPUI context, which keeps
//! the encoding pipeline unit-testable without a window.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Upper bound accepted by `opusenc` for `--bitrate`.
pub const MAX_BITRATE_KBPS: u32 = 510;
/// Lower bound accepted by `opusenc` for `--bitrate`.
pub const MIN_BITRATE_KBPS: u32 = 6;

/// Where the encoded file is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    /// Write into the chosen output directory.
    #[default]
    Mirror,
    /// Write next to the source `.flac` file.
    SameFolder,
}

impl OutputMode {
    pub const ALL: [Self; 2] = [Self::Mirror, Self::SameFolder];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mirror => "Output folder",
            Self::SameFolder => "Beside source",
        }
    }
}

/// Bitrate control mode passed to `opusenc`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BitrateMode {
    /// `--vbr`: variable bitrate, the opus-tools default.
    #[default]
    Vbr,
    /// `--cvbr`: constrained variable bitrate.
    Cvbr,
    /// `--hard-cbr`: constant bitrate.
    Cbr,
}

impl BitrateMode {
    pub const ALL: [Self; 3] = [Self::Vbr, Self::Cvbr, Self::Cbr];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vbr => "VBR",
            Self::Cvbr => "CVBR",
            Self::Cbr => "CBR",
        }
    }

    /// The exact flag `opusenc` expects.
    pub fn flag(self) -> &'static str {
        match self {
            Self::Vbr => "--vbr",
            Self::Cvbr => "--cvbr",
            Self::Cbr => "--hard-cbr",
        }
    }
}

/// What to do when the destination `.opus` file already exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// Leave the existing file alone and mark the track `Skipped`.
    #[default]
    SkipExisting,
    /// Replace the existing file.
    Overwrite,
    /// Write `<name> (1).opus`, `<name> (2).opus`, ...
    Rename,
}

impl ConflictPolicy {
    pub const ALL: [Self; 3] = [Self::SkipExisting, Self::Overwrite, Self::Rename];

    pub fn label(self) -> &'static str {
        match self {
            Self::SkipExisting => "Skip",
            Self::Overwrite => "Replace",
            Self::Rename => "Rename",
        }
    }
}

/// Every knob handed to the encoder backend and persisted between launches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EncodeSettings {
    /// Target bitrate in kbps (6..=510).
    pub bitrate_kbps: u32,
    pub bitrate_mode: BitrateMode,
    /// `opusenc --comp`, 0..=10.
    pub complexity: u8,
    /// Keep FLAC pictures (album art); `false` adds `--discard-pictures`.
    pub keep_album_art: bool,
    /// Concurrent `opusenc` processes.
    pub workers: usize,
    pub output_mode: OutputMode,
    /// Destination directory for [`OutputMode::Mirror`].
    pub output_dir: Option<PathBuf>,
    /// Keep the source's relative directory structure inside the output folder.
    pub preserve_structure: bool,
    pub conflict_policy: ConflictPolicy,
}

impl Default for EncodeSettings {
    fn default() -> Self {
        Self {
            bitrate_kbps: 160,
            bitrate_mode: BitrateMode::Vbr,
            complexity: 10,
            keep_album_art: true,
            workers: default_worker_count(),
            output_mode: OutputMode::Mirror,
            output_dir: None,
            preserve_structure: true,
            conflict_policy: ConflictPolicy::SkipExisting,
        }
    }
}

/// The bitrate presets offered in the settings panel.
pub const BITRATE_PRESETS: [u32; 5] = [96, 128, 160, 192, 256];

/// `max(1, available_parallelism - 1)`, clamped to the logical CPU count.
pub fn default_worker_count() -> usize {
    logical_cpu_count().saturating_sub(1).max(1)
}

/// Number of logical CPUs, falling back to 1 when the platform refuses to say.
pub fn logical_cpu_count() -> usize {
    std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1)
}

impl EncodeSettings {
    /// Clamp every input into the range the backend accepts.
    pub fn sanitized(mut self) -> Self {
        self.bitrate_kbps = self
            .bitrate_kbps
            .clamp(MIN_BITRATE_KBPS, MAX_BITRATE_KBPS);
        self.complexity = self.complexity.min(10);
        self.workers = self.workers.clamp(1, logical_cpu_count().max(1));
        self
    }

    /// `true` when the settings describe a runnable batch.
    pub fn is_ready(&self) -> bool {
        self.output_mode != OutputMode::Mirror || self.output_dir.is_some()
    }

    /// Opus target for this configuration, e.g. `160 kbps VBR`.
    pub fn summary(&self) -> String {
        format!("{} kbps {}", self.bitrate_kbps, self.bitrate_mode.label())
    }
}

/// Lifecycle of a single track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrackStatus {
    #[default]
    Queued,
    Encoding,
    Done,
    Skipped,
    Cancelled,
    Failed,
}

impl TrackStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Encoding => "Encoding",
            Self::Done => "Done",
            Self::Skipped => "Skipped",
            Self::Cancelled => "Cancelled",
            Self::Failed => "Failed",
        }
    }

    /// The status can be re-queued by the user.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Failed | Self::Cancelled)
    }
}

/// One row of the queue.
#[derive(Clone, Debug)]
pub struct TrackItem {
    pub id: u64,
    pub source: PathBuf,
    /// Directories between the added root folder and the file, empty for a
    /// file added on its own. Used to mirror the library structure.
    pub relative_dir: PathBuf,
    pub artist: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub duration: Option<Duration>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u16>,
    pub input_bytes: u64,
    pub status: TrackStatus,
    pub output_path: Option<PathBuf>,
    pub output_bytes: Option<u64>,
    /// Captured `stderr` from `opusenc` for failed tracks.
    pub error: Option<String>,
}

impl TrackItem {
    /// A queued item with no metadata yet.
    pub fn new(id: u64, source: PathBuf, relative_dir: PathBuf) -> Self {
        Self {
            id,
            source,
            relative_dir,
            artist: None,
            title: None,
            album: None,
            duration: None,
            sample_rate: None,
            bit_depth: None,
            input_bytes: 0,
            status: TrackStatus::Queued,
            output_path: None,
            output_bytes: None,
            error: None,
        }
    }

    /// File stem, used whenever metadata is missing.
    pub fn file_stem(&self) -> String {
        self.source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.source.display().to_string())
    }

    pub fn display_title(&self) -> String {
        self.title
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.file_stem())
    }

    pub fn display_artist(&self) -> String {
        self.artist
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| "Unknown Artist".to_string())
    }

    /// `44.1 kHz / 16-bit`, with the parts we know.
    pub fn format_label(&self) -> String {
        let rate = self.sample_rate.map(|hz| {
            let khz = hz as f64 / 1000.0;
            if khz.fract().abs() < f64::EPSILON {
                format!("{khz:.0} kHz")
            } else {
                format!("{khz:.1} kHz")
            }
        });
        let depth = self.bit_depth.map(|bits| format!("{bits}-bit"));
        match (rate, depth) {
            (Some(rate), Some(depth)) => format!("{rate} / {depth}"),
            (Some(rate), None) => rate,
            (None, Some(depth)) => depth,
            (None, None) => "—".to_string(),
        }
    }

    /// Compression ratio against the source, e.g. `-88.4%`.
    pub fn savings_label(&self) -> Option<String> {
        let output = self.output_bytes?;
        if self.input_bytes == 0 {
            return None;
        }
        let saved = 1.0 - (output as f64 / self.input_bytes as f64);
        Some(format!("{:.1}%", -saved * 100.0))
    }

    /// Size column text: converted size plus the saving.
    pub fn output_label(&self) -> String {
        match (self.output_bytes, self.savings_label()) {
            (Some(bytes), Some(savings)) => format!("{}  {savings}", format_bytes(bytes)),
            (Some(bytes), None) => format_bytes(bytes),
            _ => "—".to_string(),
        }
    }
}

/// Messages streamed from the background threads to the UI task.
#[derive(Clone, Debug)]
pub enum EncodeEvent {
    /// A batch of discovered tracks, sent while the scan is still running.
    Scanned(Vec<TrackItem>),
    ScanFinished {
        added: usize,
        duplicates: usize,
    },
    ScanFailed(String),
    TrackStarted {
        id: u64,
    },
    TrackDone {
        id: u64,
        output_path: PathBuf,
        output_bytes: u64,
    },
    TrackSkipped {
        id: u64,
        output_path: PathBuf,
    },
    TrackFailed {
        id: u64,
        error: String,
    },
    TrackCancelled {
        id: u64,
    },
    BatchFinished,
}

/// Aggregated numbers for the status bar, recomputed from the queue on render.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatchStats {
    pub total: usize,
    pub queued: usize,
    pub encoding: usize,
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled: usize,
    /// Size of every track in the queue.
    pub input_bytes: u64,
    /// Size of the tracks that finished, i.e. the only ones whose encoded size
    /// is meaningful for the savings figure.
    pub done_input_bytes: u64,
    pub output_bytes: u64,
}

impl BatchStats {
    /// Finished tracks that count towards the progress bar
    /// (completed + skipped + failed, as specified).
    pub fn progressed(&self) -> usize {
        self.done + self.skipped + self.failed
    }

    pub fn progress_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.progressed() as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }

    /// `89.4` for the already converted tracks that shrank by 89.4%.
    ///
    /// Only completed tracks count: comparing them against the whole queue's
    /// input would report a nonsensical near-100% saving mid-batch, and 100%
    /// when nothing has been converted yet.
    pub fn saved_percent(&self) -> f32 {
        if self.done == 0 || self.done_input_bytes == 0 {
            0.0
        } else {
            let saved = 1.0 - (self.output_bytes as f64 / self.done_input_bytes as f64);
            (saved * 100.0) as f32
        }
    }
}

/// `4.82 GB` style formatting with binary units.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// `1:04:22` / `4:07` style clock.
pub fn format_duration(duration: Duration) -> String {
    let total = duration.as_secs();
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_use_binary_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(5_174_908_416), "4.82 GB");
    }

    #[test]
    fn settings_are_clamped_into_the_opusenc_range() {
        let settings = EncodeSettings {
            bitrate_kbps: 9_000,
            complexity: 99,
            workers: 0,
            ..EncodeSettings::default()
        }
        .sanitized();
        assert_eq!(settings.bitrate_kbps, MAX_BITRATE_KBPS);
        assert_eq!(settings.complexity, 10);
        assert_eq!(settings.workers, 1);
    }

    #[test]
    fn progress_ignores_cancelled_tracks() {
        let stats = BatchStats {
            total: 10,
            done: 4,
            skipped: 1,
            failed: 2,
            cancelled: 3,
            ..BatchStats::default()
        };
        assert_eq!(stats.progressed(), 7);
        assert!((stats.progress_fraction() - 0.7).abs() < f32::EPSILON);
    }

    #[test]
    fn savings_only_compare_converted_tracks() {
        let nothing_done = BatchStats {
            total: 4,
            queued: 4,
            input_bytes: 400 * 1024 * 1024,
            ..BatchStats::default()
        };
        assert_eq!(nothing_done.progressed(), 0);
        assert_eq!(nothing_done.saved_percent(), 0.0);

        let half_done = BatchStats {
            total: 2,
            done: 1,
            queued: 1,
            input_bytes: 1_000,
            done_input_bytes: 100,
            output_bytes: 10,
            ..BatchStats::default()
        };
        assert!((half_done.saved_percent() - 90.0).abs() < 0.01);
    }

    #[test]
    fn savings_are_negative_percentages() {
        let mut item = TrackItem::new(1, PathBuf::from("a.flac"), PathBuf::new());
        item.input_bytes = 100 * 1024 * 1024;
        item.output_bytes = Some(12 * 1024 * 1024);
        assert_eq!(item.savings_label().as_deref(), Some("-88.0%"));
    }
}
