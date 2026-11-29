//! The GPUI entity that owns the queue, the settings and the batch lifecycle.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flume::{Receiver, Sender};
use gpui_kit::*;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};

use crate::config::{self, AppConfig, ThemePreference};
use crate::encoder::{self, BatchHandle, EncodeJob, OpusEncBackend};
use crate::models::{
    BatchStats, BitrateMode, ConflictPolicy, EncodeEvent, EncodeSettings, OutputMode, TrackItem,
    TrackStatus, logical_cpu_count,
};
use crate::scanner;
use crate::ui::design;

/// The filter pills above the queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusFilter {
    #[default]
    All,
    Queued,
    Done,
    Failed,
}

impl StatusFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Queued, Self::Done, Self::Failed];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Queued => "Queued",
            Self::Done => "Done",
            Self::Failed => "Failed",
        }
    }

    pub fn matches(self, status: TrackStatus) -> bool {
        match self {
            Self::All => true,
            Self::Queued => matches!(status, TrackStatus::Queued | TrackStatus::Encoding),
            Self::Done => matches!(status, TrackStatus::Done | TrackStatus::Skipped),
            Self::Failed => matches!(status, TrackStatus::Failed | TrackStatus::Cancelled),
        }
    }
}

/// Batch lifecycle effects that only the entity can apply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueueEffects {
    /// `(added, duplicates)` once the scan thread reports completion.
    pub scan_finished: Option<(usize, usize)>,
    pub scan_failed: Option<String>,
    pub batch_finished: bool,
}

/// Apply streamed events to the queue data alone.
///
/// This is the part of the event loop that decides what a row shows: metadata
/// arrives with [`EncodeEvent::Scanned`], and every later status change rewrites
/// the same [`TrackItem`] in place, so the row repaints with its new badge, Opus
/// size and saving as soon as the owning entity notifies.
pub fn apply_events(
    tracks: &mut Vec<TrackItem>,
    known: &mut HashSet<PathBuf>,
    next_id: &mut u64,
    events: Vec<EncodeEvent>,
) -> QueueEffects {
    let mut effects = QueueEffects::default();

    for event in events {
        match event {
            EncodeEvent::Scanned(items) => {
                for mut item in items {
                    if !known.insert(item.source.clone()) {
                        continue;
                    }
                    item.id = *next_id;
                    *next_id += 1;
                    tracks.push(item);
                }
            }
            EncodeEvent::ScanFinished { added, duplicates } => {
                effects.scan_finished = Some((added, duplicates));
            }
            EncodeEvent::ScanFailed(error) => effects.scan_failed = Some(error),
            EncodeEvent::TrackStarted { id } => {
                if let Some(track) = track_mut(tracks, id) {
                    track.status = TrackStatus::Encoding;
                    track.error = None;
                }
            }
            EncodeEvent::TrackDone {
                id,
                output_path,
                output_bytes,
            } => {
                if let Some(track) = track_mut(tracks, id) {
                    track.status = TrackStatus::Done;
                    track.output_path = Some(output_path);
                    track.output_bytes = Some(output_bytes);
                    track.error = None;
                }
            }
            EncodeEvent::TrackSkipped { id, output_path } => {
                if let Some(track) = track_mut(tracks, id) {
                    track.status = TrackStatus::Skipped;
                    track.output_path = Some(output_path);
                }
            }
            EncodeEvent::TrackFailed { id, error } => {
                if let Some(track) = track_mut(tracks, id) {
                    track.status = TrackStatus::Failed;
                    track.error = Some(error);
                }
            }
            EncodeEvent::TrackCancelled { id } => {
                if let Some(track) = track_mut(tracks, id) {
                    track.status = TrackStatus::Cancelled;
                }
            }
            EncodeEvent::BatchFinished => effects.batch_finished = true,
        }
    }

    effects
}

fn track_mut(tracks: &mut [TrackItem], id: u64) -> Option<&mut TrackItem> {
    tracks.iter_mut().find(|track| track.id == id)
}

/// Channel messages stay in a bounded queue so a huge scan cannot eat memory.
const EVENT_TICK: Duration = Duration::from_millis(60);
const NOTIFY_TICK: Duration = Duration::from_millis(500);
const MAX_EVENTS_PER_TICK: usize = 4_096;

pub struct AppState {
    pub tracks: Vec<TrackItem>,
    pub settings: EncodeSettings,
    pub filter: StatusFilter,
    pub search: String,
    pub search_input: Entity<InputState>,
    pub bitrate_input: Entity<InputState>,
    pub complexity_slider: Entity<SliderState>,
    pub settings_open: bool,
    pub theme: ThemePreference,
    pub running: bool,
    pub scanning: bool,
    pub encoder: Option<Arc<OpusEncBackend>>,
    /// Non-blocking banner text when `opusenc` is unavailable.
    pub encoder_issue: Option<String>,
    pub batch: Option<BatchHandle>,
    pub started_at: Option<Instant>,
    pub finished_at: Option<Instant>,
    pub hovered_error: Option<u64>,
    pub pinned_error: Option<u64>,
    pub status_note: Option<String>,
    /// Indices into `tracks` for the current filter and search, refreshed on render.
    pub visible: Vec<usize>,
    known: HashSet<PathBuf>,
    next_id: u64,
    events: Sender<EncodeEvent>,
    receiver: Receiver<EncodeEvent>,
    opusenc_path: Option<PathBuf>,
}

impl AppState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = config::load();
        let settings = config.settings.clone().sanitized();
        let theme = config.theme;

        let applied = design::resolve_mode(theme, window);
        design::apply(applied, window, cx);

        let search_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder("Search title, artist or path…", window, cx);
            state
        });

        let bitrate_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder("160", window, cx);
            state.set_value(settings.bitrate_kbps.to_string(), window, cx);
            state
        });

        let complexity_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(10.0)
                .step(1.0)
                .default_value(f32::from(settings.complexity))
        });

        let (events, receiver) = flume::bounded(16_384);
        let (encoder, encoder_issue) = match OpusEncBackend::resolve(config.opusenc_path.as_deref()) {
            Ok(backend) => (Some(Arc::new(backend)), None),
            Err(error) => (None, Some(error.to_string())),
        };

        let mut state = Self {
            tracks: Vec::new(),
            settings,
            filter: StatusFilter::default(),
            search: String::new(),
            search_input: search_input.clone(),
            bitrate_input: bitrate_input.clone(),
            complexity_slider: complexity_slider.clone(),
            settings_open: config.settings_panel_open,
            theme,
            running: false,
            scanning: false,
            encoder,
            encoder_issue,
            batch: None,
            started_at: None,
            finished_at: None,
            hovered_error: None,
            pinned_error: None,
            status_note: None,
            visible: Vec::new(),
            known: HashSet::new(),
            next_id: 1,
            events,
            receiver,
            opusenc_path: config.opusenc_path.clone(),
        };
        state.recompute_visible();
        state.watch_inputs(cx);
        state.start_event_loop(cx);
        state
    }

    /// Wire the text inputs and the complexity slider back into the state.
    fn watch_inputs(&mut self, cx: &mut Context<Self>) {
        cx.subscribe(&self.search_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search = this.search_input.read(cx).value().to_string();
                this.recompute_visible();
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&self.bitrate_input, |this, _, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let raw = this.bitrate_input.read(cx).value().to_string();
            if let Ok(value) = raw.trim().parse::<u32>() {
                let clamped = value.clamp(
                    crate::models::MIN_BITRATE_KBPS,
                    crate::models::MAX_BITRATE_KBPS,
                );
                if this.settings.bitrate_kbps != clamped {
                    this.settings.bitrate_kbps = clamped;
                    this.persist(cx);
                }
            }
            cx.notify();
        })
        .detach();

        cx.subscribe(&self.complexity_slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                let complexity = value.start().round().clamp(0.0, 10.0) as u8;
                if this.settings.complexity != complexity {
                    this.settings.complexity = complexity;
                    this.persist(cx);
                    cx.notify();
                }
            }
        })
        .detach();
    }

    /// Drain encoder/scanner events in batches so throughput never floods repaints.
    fn start_event_loop(&self, cx: &mut Context<Self>) {
        let receiver = self.receiver.clone();
        cx.spawn(async move |this, cx| {
            let mut last_notify = Instant::now();
            loop {
                cx.background_executor().timer(EVENT_TICK).await;

                let mut batch: Vec<EncodeEvent> = Vec::new();
                while let Ok(event) = receiver.try_recv() {
                    batch.push(event);
                    if batch.len() >= MAX_EVENTS_PER_TICK {
                        break;
                    }
                }

                let dirty = !batch.is_empty();
                let periodic = last_notify.elapsed() >= NOTIFY_TICK;
                if !dirty && !periodic {
                    continue;
                }
                if periodic {
                    last_notify = Instant::now();
                }

                let alive = this
                    .update(cx, |state, cx| {
                        if dirty {
                            state.apply_events(batch);
                        }
                        if dirty || state.running || state.scanning {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    /// Fold one drained batch into the queue, then repaint.
    ///
    /// The queue part is a free function so the `Queued -> Encoding -> Done`
    /// transitions can be tested without a window; only the batch lifecycle
    /// flags are applied to the entity here.
    fn apply_events(&mut self, events: Vec<EncodeEvent>) {
        let effects = apply_events(
            &mut self.tracks,
            &mut self.known,
            &mut self.next_id,
            events,
        );

        if let Some((added, duplicates)) = effects.scan_finished {
            self.scanning = false;
            self.status_note = Some(if duplicates > 0 {
                format!("Added {added} tracks ({duplicates} already queued)")
            } else {
                format!("Added {added} tracks")
            });
        }
        if let Some(error) = effects.scan_failed {
            self.scanning = false;
            self.status_note = Some(format!("Scan failed: {error}"));
        }
        if effects.batch_finished {
            self.running = false;
            self.finished_at = Some(Instant::now());
            self.batch = None;
        }

        self.recompute_visible();
    }

    pub fn track(&self, id: u64) -> Option<&TrackItem> {
        self.tracks.iter().find(|track| track.id == id)
    }

    /// The failed track whose error strip is open, if any.
    pub fn error_track(&self) -> Option<&TrackItem> {
        self.pinned_error
            .or(self.hovered_error)
            .and_then(|id| self.track(id))
            .filter(|track| track.status == TrackStatus::Failed)
    }

    pub fn recompute_visible(&mut self) {
        let needle = self.search.trim().to_lowercase();
        let filter = self.filter;
        self.visible = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| filter.matches(track.status))
            .filter(|(_, track)| {
                if needle.is_empty() {
                    return true;
                }
                track.display_title().to_lowercase().contains(&needle)
                    || track.display_artist().to_lowercase().contains(&needle)
                    || track
                        .source
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
    }

    pub fn stats(&self) -> BatchStats {
        let mut stats = BatchStats {
            total: self.tracks.len(),
            ..BatchStats::default()
        };
        for track in &self.tracks {
            stats.input_bytes += track.input_bytes;
            match track.status {
                TrackStatus::Queued => stats.queued += 1,
                TrackStatus::Encoding => stats.encoding += 1,
                TrackStatus::Done => {
                    stats.done += 1;
                    stats.done_input_bytes += track.input_bytes;
                    stats.output_bytes += track.output_bytes.unwrap_or(0);
                }
                TrackStatus::Skipped => stats.skipped += 1,
                TrackStatus::Failed => stats.failed += 1,
                TrackStatus::Cancelled => stats.cancelled += 1,
            }
        }
        stats
    }

    /// Wall clock of the current (or last) batch.
    pub fn elapsed(&self) -> Duration {
        let Some(started) = self.started_at else {
            return Duration::ZERO;
        };
        self.finished_at
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(started)
    }

    /// Rolling ETA from the average track time so far.
    pub fn eta(&self, stats: &BatchStats) -> Option<Duration> {
        let progressed = stats.progressed();
        let remaining = stats.total.saturating_sub(progressed + stats.cancelled);
        if progressed == 0 || remaining == 0 || !self.running {
            return None;
        }
        let elapsed = self.elapsed().as_secs_f64();
        let per_track = elapsed / progressed as f64;
        Some(Duration::from_secs_f64(per_track * remaining as f64))
    }

    pub fn can_start(&self) -> bool {
        !self.running
            && !self.scanning
            && self.encoder.is_some()
            && self
                .tracks
                .iter()
                .any(|track| track.status == TrackStatus::Queued)
            && self.settings.is_ready()
    }

    /// Queue every path, scanning directories recursively on a worker thread.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|path| path.exists()).collect();
        if paths.is_empty() {
            return;
        }
        if self.scanning {
            self.status_note = Some("A scan is already running…".to_string());
            cx.notify();
            return;
        }
        self.scanning = true;
        self.status_note = Some(format!("Scanning {} path(s)…", paths.len()));
        scanner::spawn_scan(paths, self.known.clone(), self.events.clone());
        cx.notify();
    }

    /// Open the native multi-file picker.
    pub fn pick_files(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let files = rfd::AsyncFileDialog::new()
                .set_title("Add FLAC files")
                .add_filter("FLAC audio", &["flac", "FLAC"])
                .pick_files()
                .await;
            let Some(files) = files else {
                return;
            };
            let paths: Vec<PathBuf> = files.iter().map(|file| file.path().to_path_buf()).collect();
            let _ = this.update(cx, |state, cx| state.add_paths(paths, cx));
        })
        .detach();
    }

    /// Open the native folder picker.
    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let folder = rfd::AsyncFileDialog::new()
                .set_title("Add a folder of FLAC files")
                .pick_folder()
                .await;
            let Some(folder) = folder else {
                return;
            };
            let path = folder.path().to_path_buf();
            let _ = this.update(cx, |state, cx| state.add_paths(vec![path], cx));
        })
        .detach();
    }

    /// Choose the destination folder for [`OutputMode::Mirror`].
    pub fn pick_output_dir(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let folder = rfd::AsyncFileDialog::new()
                .set_title("Choose the Opus output folder")
                .pick_folder()
                .await;
            let Some(folder) = folder else {
                return;
            };
            let path = folder.path().to_path_buf();
            let _ = this.update(cx, |state, cx| {
                state.settings.output_dir = Some(path);
                state.settings.output_mode = OutputMode::Mirror;
                state.persist(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Dispatch the queue into the worker pool.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        let Some(encoder) = self.encoder.clone() else {
            self.encoder_issue = Some(
                "opusenc is unavailable, so encoding is disabled. Install opus-tools to start."
                    .to_string(),
            );
            cx.notify();
            return;
        };
        let settings = self.settings.clone().sanitized();
        if settings.output_mode == OutputMode::Mirror && settings.output_dir.is_none() {
            self.status_note = Some("Choose an output folder, or switch to 'Beside source'.".into());
            cx.notify();
            return;
        }

        let jobs: Vec<EncodeJob> = self
            .tracks
            .iter()
            .filter(|track| track.status == TrackStatus::Queued)
            .map(|track| EncodeJob {
                id: track.id,
                source: track.source.clone(),
                relative_dir: track.relative_dir.clone(),
            })
            .collect();

        if jobs.is_empty() {
            self.status_note = Some("Nothing queued.".into());
            cx.notify();
            return;
        }

        self.settings = settings.clone();
        self.running = true;
        self.started_at = Some(Instant::now());
        self.finished_at = None;
        self.status_note = Some(format!("Encoding {} track(s)…", jobs.len()));
        self.batch = Some(encoder::spawn_batch(
            encoder,
            jobs,
            settings,
            self.events.clone(),
        ));
        cx.notify();
    }

    /// Stop dispatching, kill live `opusenc` processes and mark them cancelled.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(batch) = self.batch.take() {
            batch.cancel();
        }
        self.running = false;
        self.finished_at = Some(Instant::now());
        self.status_note = Some("Cancelling…".to_string());
        cx.notify();
    }

    pub fn clear_completed(&mut self, cx: &mut Context<Self>) {
        self.tracks.retain(|track| {
            let keep = !matches!(track.status, TrackStatus::Done | TrackStatus::Skipped);
            if !keep {
                self.known.remove(&track.source);
            }
            keep
        });
        self.recompute_visible();
        cx.notify();
    }

    pub fn clear_all(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        self.tracks.clear();
        self.known.clear();
        self.pinned_error = None;
        self.hovered_error = None;
        self.status_note = None;
        self.started_at = None;
        self.finished_at = None;
        self.recompute_visible();
        cx.notify();
    }

    pub fn remove_track(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        self.tracks.retain(|track| {
            if track.id == id {
                self.known.remove(&track.source);
                false
            } else {
                true
            }
        });
        if self.pinned_error == Some(id) {
            self.pinned_error = None;
        }
        if self.hovered_error == Some(id) {
            self.hovered_error = None;
        }
        self.recompute_visible();
        cx.notify();
    }

    /// Re-queue every failed track and start again.
    pub fn retry_failed(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        let mut retried = 0usize;
        for track in &mut self.tracks {
            if track.status.is_retryable() {
                track.status = TrackStatus::Queued;
                track.error = None;
                retried += 1;
            }
        }
        self.pinned_error = None;
        self.hovered_error = None;
        if retried > 0 {
            self.status_note = Some(format!("Re-queued {retried} track(s)"));
            self.start(cx);
        }
        self.recompute_visible();
        cx.notify();
    }

    pub fn set_filter(&mut self, filter: StatusFilter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.recompute_visible();
        cx.notify();
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        self.persist(cx);
        cx.notify();
    }

    pub fn toggle_output_mode(&mut self, mode: OutputMode, cx: &mut Context<Self>) {
        self.settings.output_mode = mode;
        self.persist(cx);
        cx.notify();
    }

    pub fn set_bitrate(&mut self, bitrate: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.bitrate_kbps =
            bitrate.clamp(crate::models::MIN_BITRATE_KBPS, crate::models::MAX_BITRATE_KBPS);
        let input = self.bitrate_input.clone();
        let text = self.settings.bitrate_kbps.to_string();
        input.update(cx, |state, cx| state.set_value(text, window, cx));
        self.persist(cx);
        cx.notify();
    }

    pub fn set_bitrate_mode(&mut self, mode: BitrateMode, cx: &mut Context<Self>) {
        self.settings.bitrate_mode = mode;
        self.persist(cx);
        cx.notify();
    }

    pub fn set_conflict_policy(&mut self, policy: ConflictPolicy, cx: &mut Context<Self>) {
        self.settings.conflict_policy = policy;
        self.persist(cx);
        cx.notify();
    }

    pub fn set_workers(&mut self, workers: usize, cx: &mut Context<Self>) {
        self.settings.workers = workers.clamp(1, logical_cpu_count().max(1));
        self.persist(cx);
        cx.notify();
    }

    pub fn set_preserve_structure(&mut self, preserve: bool, cx: &mut Context<Self>) {
        self.settings.preserve_structure = preserve;
        self.persist(cx);
        cx.notify();
    }

    pub fn set_keep_album_art(&mut self, keep: bool, cx: &mut Context<Self>) {
        self.settings.keep_album_art = keep;
        self.persist(cx);
        cx.notify();
    }

    pub fn set_complexity(&mut self, complexity: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.complexity = complexity.min(10);
        let slider = self.complexity_slider.clone();
        let value = f32::from(self.settings.complexity);
        slider.update(cx, |state, cx| {
            state.set_value(value, window, cx);
        });
        self.persist(cx);
        cx.notify();
    }

    pub fn set_theme(
        &mut self,
        theme: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.theme = theme;
        let mode = design::resolve_mode(theme, window);
        design::apply(mode, window, cx);
        self.persist(cx);
        cx.notify();
    }

    /// Re-probe `opusenc` after the user installs it or points at a binary.
    pub fn refresh_encoder(&mut self, cx: &mut Context<Self>) {
        match OpusEncBackend::resolve(self.opusenc_path.as_deref()) {
            Ok(backend) => {
                self.encoder_issue = None;
                self.encoder = Some(Arc::new(backend));
                self.status_note = Some("opusenc is ready.".to_string());
            }
            Err(error) => {
                self.encoder = None;
                self.encoder_issue = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// Persist the settings without blocking the UI thread.
    pub fn persist(&self, cx: &mut Context<Self>) {
        let config = AppConfig {
            settings: self.settings.clone(),
            theme: self.theme,
            settings_panel_open: self.settings_open,
            opusenc_path: self.opusenc_path.clone(),
        };
        cx.background_executor()
            .spawn(async move {
                if let Err(error) = config::save(&config) {
                    eprintln!("settings were not saved: {error:#}");
                }
            })
            .detach();
    }
}

#[cfg(test)]
mod tests {
    // Explicit imports only: `use super::*` would also glob `gpui_kit::*` and
    // pull gpui's own `test` attribute macro into scope, which shadows `#[test]`
    // and recurses while expanding.
    use std::collections::HashSet;
    use std::path::PathBuf;

    use crate::models::{EncodeEvent, TrackItem, TrackStatus};

    use super::apply_events;

    fn queued_track() -> TrackItem {
        let mut item = TrackItem::new(
            0,
            PathBuf::from("/music/Artist/Album/01 - Song.flac"),
            PathBuf::from("Artist").join("Album"),
        );
        item.title = Some("Song".to_string());
        item.artist = Some("Artist".to_string());
        item.input_bytes = 10 * 1024 * 1024;
        item
    }

    #[test]
    fn scanned_metadata_streams_into_rows_with_stable_ids() {
        let mut tracks = Vec::new();
        let mut known = HashSet::new();
        let mut next_id = 1;

        let effects = apply_events(
            &mut tracks,
            &mut known,
            &mut next_id,
            vec![EncodeEvent::Scanned(vec![queued_track()])],
        );

        assert_eq!(effects.scan_finished, None);
        assert_eq!(effects.scan_failed, None);
        assert!(!effects.batch_finished);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, 1);
        assert_eq!(tracks[0].status, TrackStatus::Queued);
        assert_eq!(tracks[0].display_title(), "Song");
        assert_eq!(tracks[0].display_artist(), "Artist");
        assert_eq!(next_id, 2);

        // Re-scanning the same folder must not duplicate the row.
        apply_events(
            &mut tracks,
            &mut known,
            &mut next_id,
            vec![EncodeEvent::Scanned(vec![queued_track()])],
        );
        assert_eq!(tracks.len(), 1);
    }

    #[test]
    fn status_events_rewrite_the_matching_row() {
        let mut tracks = Vec::new();
        let mut known = HashSet::new();
        let mut next_id = 1;
        apply_events(
            &mut tracks,
            &mut known,
            &mut next_id,
            vec![EncodeEvent::Scanned(vec![queued_track()])],
        );

        apply_events(
            &mut tracks,
            &mut known,
            &mut next_id,
            vec![EncodeEvent::TrackStarted { id: 1 }],
        );
        assert_eq!(tracks[0].status, TrackStatus::Encoding);

        apply_events(
            &mut tracks,
            &mut known,
            &mut next_id,
            vec![EncodeEvent::TrackDone {
                id: 1,
                output_path: PathBuf::from("/out/01 - Song.opus"),
                output_bytes: 1024 * 1024,
            }],
        );
        assert_eq!(tracks[0].status, TrackStatus::Done);
        assert_eq!(tracks[0].output_bytes, Some(1024 * 1024));
        assert_eq!(tracks[0].savings_label().as_deref(), Some("-90.0%"));
        assert_eq!(tracks[0].output_label(), "1.00 MB  -90.0%");

        let effects = apply_events(
            &mut tracks,
            &mut known,
            &mut next_id,
            vec![
                EncodeEvent::TrackStarted { id: 1 },
                EncodeEvent::TrackFailed {
                    id: 1,
                    error: "opusenc: invalid input".to_string(),
                },
                EncodeEvent::BatchFinished,
            ],
        );
        assert_eq!(tracks[0].status, TrackStatus::Failed);
        assert_eq!(
            tracks[0].error.as_deref(),
            Some("opusenc: invalid input")
        );
        assert!(effects.batch_finished);
    }

    #[test]
    fn scan_completion_is_reported_only_once() {
        let mut tracks = Vec::new();
        let mut known = HashSet::new();
        let mut next_id = 1;
        let effects = apply_events(
            &mut tracks,
            &mut known,
            &mut next_id,
            vec![EncodeEvent::ScanFinished {
                added: 3,
                duplicates: 1,
            }],
        );
        assert_eq!(effects.scan_finished, Some((3, 1)));
        assert_eq!(effects.scan_failed, None);
        assert!(!effects.batch_finished);
    }
}
