//! The `opusenc` backend, the worker pool and the file-safety rules.
//!
//! Everything that shells out lives here. The UI only sees [`EncodeEvent`]s and
//! a [`BatchHandle`] it can cancel.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use flume::Sender;

use crate::models::{ConflictPolicy, EncodeEvent, EncodeSettings, OutputMode};

/// Binary name of the official encoder from `opus-tools`.
pub const PROGRAM: &str = if cfg!(windows) { "opusenc.exe" } else { "opusenc" };
/// Console window suppression for child processes on Windows.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long a worker waits between `try_wait` polls.
const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// Bytes of `stderr` kept for the failure details panel.
const STDERR_TAIL: usize = 1_200;

/// Live `opusenc` processes, keyed by track id, so Cancel can kill them.
type ChildRegistry = Arc<Mutex<HashMap<u64, Arc<Mutex<Child>>>>>;

/// Errors surfaced by the encoder layer.
#[derive(Debug, thiserror::Error)]
pub enum EncoderError {
    #[error("{path} is not a usable opusenc binary: {reason}")]
    Unusable { path: String, reason: String },
    #[error("could not finalize {path}: {source}")]
    Finalize {
        path: String,
        source: std::io::Error,
    },
}

/// The `opusenc` binary from `opus-tools`.
#[derive(Clone, Debug)]
pub struct OpusEncBackend {
    program: PathBuf,
    version: String,
}

impl OpusEncBackend {
    pub fn new(program: PathBuf, version: String) -> Self {
        Self { program, version }
    }

    /// Human readable backend name for the status bar.
    pub fn name(&self) -> &'static str {
        "opusenc"
    }

    /// The command that encodes `source` into `destination`, with the console
    /// hidden on Windows.
    pub fn build(&self, source: &Path, destination: &Path, settings: &EncodeSettings) -> Command {
        let mut command = Command::new(&self.program);
        command.args(build_opus_args(settings, source, destination));
        hide_console(&mut command);
        command
    }

    /// The resolved binary path (or just `opusenc` when found on `PATH`).
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Output of `opusenc --version`, shown in the settings panel.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Resolve the binary: user path, then bundled copy, then `PATH`.
    ///
    /// Each candidate is probed with `--version`, so a broken path does not
    /// silently produce an unusable app.
    pub fn resolve(configured: Option<&Path>) -> Result<Self, EncoderError> {
        let mut failures = Vec::new();

        if let Some(path) = configured.filter(|path| !path.as_os_str().is_empty()) {
            match probe(path) {
                Ok(version) => return Ok(Self::new(path.to_path_buf(), version)),
                Err(error) => failures.push(error.to_string()),
            }
        }

        for candidate in bundled_candidates() {
            match probe(&candidate) {
                Ok(version) => return Ok(Self::new(candidate, version)),
                Err(error) => failures.push(error.to_string()),
            }
        }

        // Bare program name: the OS searches `PATH` when spawning.
        match probe(&PathBuf::from(PROGRAM)) {
            Ok(version) => return Ok(Self::new(PathBuf::from(PROGRAM), version)),
            Err(error) => failures.push(error.to_string()),
        }

        Err(EncoderError::Unusable {
            path: PROGRAM.to_string(),
            reason: if failures.is_empty() {
                "not found on PATH".to_string()
            } else {
                failures.join("; ")
            },
        })
    }
}

/// Where the binary might be shipped, relative to the running executable.
fn bundled_candidates() -> Vec<PathBuf> {
    let Some(exe) = std::env::current_exe().ok() else {
        return Vec::new();
    };
    let Some(dir) = exe.parent() else {
        return Vec::new();
    };
    vec![
        dir.join(PROGRAM),
        dir.join("bin").join(PROGRAM),
        dir.join("vendor").join(PROGRAM),
        dir.join("..").join("vendor").join(PROGRAM),
    ]
}

/// Run `<binary> --version` and return its first line.
fn probe(binary: &Path) -> Result<String, EncoderError> {
    let mut command = Command::new(binary);
    command.arg("--version");
    command.stdin(Stdio::null());
    hide_console(&mut command);
    let output = command.output().map_err(|error| EncoderError::Unusable {
        path: binary.display().to_string(),
        reason: error.to_string(),
    })?;
    if !output.status.success() {
        return Err(EncoderError::Unusable {
            path: binary.display().to_string(),
            reason: format!("--version exited with {}", output.status),
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("opusenc");
    Ok(line.to_string())
}

/// The complete `opusenc` argument vector for one track.
///
/// Bitrate and complexity are always explicit; album art is preserved unless
/// the user turned it off. Resampling is deliberately left to `opusenc`, which
/// handles 44.1 kHz -> 48 kHz on its own.
pub fn build_opus_args(
    settings: &EncodeSettings,
    source: &Path,
    destination: &Path,
) -> Vec<String> {
    let mut args = vec![
        "--bitrate".to_string(),
        settings.bitrate_kbps.to_string(),
        settings.bitrate_mode.flag().to_string(),
        "--comp".to_string(),
        settings.complexity.to_string(),
    ];
    if !settings.keep_album_art {
        args.push("--discard-pictures".to_string());
    }
    args.push(source.as_os_str().to_string_lossy().into_owned());
    args.push(destination.as_os_str().to_string_lossy().into_owned());
    args
}

/// Append `.tmp` to a full file name: `Song.opus` -> `Song.opus.tmp`.
pub fn temp_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| OsString::from("output.opus"));
    name.push(".tmp");
    destination.with_file_name(name)
}

/// Sidecar file that captures `opusenc`'s `stderr` without a pipe.
fn stderr_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| OsString::from("output.opus"));
    name.push(".tmp.err");
    destination.with_file_name(name)
}

/// The destination path for a source, before conflict handling.
pub fn output_destination(
    source: &Path,
    relative_dir: &Path,
    settings: &EncodeSettings,
) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|stem| stem.to_os_string())
        .unwrap_or_else(|| OsString::from("output"));
    let mut file_name = stem;
    file_name.push(".opus");

    match settings.output_mode {
        OutputMode::SameFolder => source
            .parent()
            .map(|parent| parent.join(&file_name))
            .unwrap_or_else(|| PathBuf::from(&file_name)),
        OutputMode::Mirror => {
            let base = settings
                .output_dir
                .clone()
                .or_else(|| source.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            if settings.preserve_structure {
                base.join(relative_dir).join(file_name)
            } else {
                base.join(file_name)
            }
        }
    }
}

/// What the worker should do with one track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanAction {
    Encode,
    Skip,
}

/// The resolved paths for one track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputPlan {
    pub destination: PathBuf,
    pub temp: PathBuf,
    pub action: PlanAction,
}

/// Resolve destination, conflict policy and the temporary file name.
pub fn plan_output(source: &Path, relative_dir: &Path, settings: &EncodeSettings) -> OutputPlan {
    let mut destination = output_destination(source, relative_dir, settings);
    let mut action = PlanAction::Encode;

    if destination == source {
        // Never write over the source: fall back to a sibling `.opus` name.
        destination = source.with_extension("opus");
    }

    if destination.exists() {
        match settings.conflict_policy {
            ConflictPolicy::SkipExisting => action = PlanAction::Skip,
            ConflictPolicy::Overwrite => {}
            ConflictPolicy::Rename => destination = unique_destination(&destination),
        }
    }

    OutputPlan {
        temp: temp_path(&destination),
        destination,
        action,
    }
}

/// `Song.opus` -> `Song (1).opus`, the first free name.
fn unique_destination(destination: &Path) -> PathBuf {
    let parent = destination.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = destination
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_string());
    let extension = destination
        .extension()
        .map(|ext| ext.to_string_lossy().into_owned())
        .unwrap_or_else(|| "opus".to_string());

    for index in 1..10_000 {
        let candidate = parent.join(format!("{stem} ({index}).{extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}-{}.{extension}", std::process::id()))
}

/// One queued track for the worker pool.
#[derive(Clone, Debug)]
pub struct EncodeJob {
    pub id: u64,
    pub source: PathBuf,
    pub relative_dir: PathBuf,
}

/// A running batch, and the hook that stops it.
pub struct BatchHandle {
    cancel: Arc<AtomicBool>,
    children: ChildRegistry,
}

impl BatchHandle {
    /// Stop dispatching, terminate every live `opusenc` and let the workers
    /// clean up their `.tmp` files. Never blocks the caller for long.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(children) = self.children.lock() {
            for slot in children.values() {
                if let Ok(mut child) = slot.lock() {
                    let _ = child.kill();
                }
            }
        }
    }
}

/// Spawn the worker pool. Returns immediately; progress arrives as events.
pub fn spawn_batch(
    encoder: Arc<OpusEncBackend>,
    jobs: Vec<EncodeJob>,
    settings: EncodeSettings,
    events: Sender<EncodeEvent>,
) -> BatchHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let children: ChildRegistry = Arc::new(Mutex::new(HashMap::new()));
    let queue = Arc::new(Mutex::new(jobs.into_iter().collect::<VecDeque<_>>()));
    let settings = Arc::new(settings.sanitized());
    let workers = settings.workers.clamp(1, crate::models::logical_cpu_count().max(1));
    // Each worker decrements this on exit; the last one closes the batch, so the
    // UI never waits for a completion that will not arrive.
    let pending = Arc::new(AtomicUsize::new(workers));

    for index in 0..workers {
        let queue = queue.clone();
        let cancel = cancel.clone();
        let children = children.clone();
        let settings = settings.clone();
        let encoder = encoder.clone();
        let worker_events = events.clone();
        let finished_events = events.clone();
        let pending = pending.clone();
        let _ = thread::Builder::new()
            .name(format!("opusenc-worker-{index}"))
            .spawn(move || {
                worker_loop(encoder, queue, settings, cancel, children, worker_events);
                if pending.fetch_sub(1, Ordering::SeqCst) == 1 {
                    let _ = finished_events.send(EncodeEvent::BatchFinished);
                }
            });
    }

    BatchHandle { cancel, children }
}

fn worker_loop(
    encoder: Arc<OpusEncBackend>,
    queue: Arc<Mutex<VecDeque<EncodeJob>>>,
    settings: Arc<EncodeSettings>,
    cancel: Arc<AtomicBool>,
    children: Arc<Mutex<HashMap<u64, Arc<Mutex<Child>>>>>,
    events: Sender<EncodeEvent>,
) {
    loop {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let job = match queue.lock() {
            Ok(mut queue) => queue.pop_front(),
            Err(_) => return,
        };
        let Some(job) = job else {
            return;
        };
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        encode_one(
            &encoder, &job, &settings, &cancel, &children, &events,
        );
    }
}

fn encode_one(
    encoder: &OpusEncBackend,
    job: &EncodeJob,
    settings: &EncodeSettings,
    cancel: &Arc<AtomicBool>,
    children: &ChildRegistry,
    events: &Sender<EncodeEvent>,
) {
    let plan = plan_output(&job.source, &job.relative_dir, settings);

    if plan.action == PlanAction::Skip {
        let _ = events.send(EncodeEvent::TrackSkipped {
            id: job.id,
            output_path: plan.destination,
        });
        return;
    }

    if let Some(parent) = plan.destination.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        let _ = events.send(EncodeEvent::TrackFailed {
            id: job.id,
            error: format!("could not create {}: {error}", parent.display()),
        });
        return;
    }

    let log_path = stderr_path(&plan.destination);
    let log = match File::create(&log_path) {
        Ok(file) => file,
        Err(error) => {
            let _ = events.send(EncodeEvent::TrackFailed {
                id: job.id,
                error: format!("could not create {}: {error}", log_path.display()),
            });
            return;
        }
    };

    let mut command = encoder.build(&job.source, &plan.temp, settings);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log));

    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = fs::remove_file(&log_path);
            let _ = events.send(EncodeEvent::TrackFailed {
                id: job.id,
                error: format!("could not start opusenc: {error}"),
            });
            return;
        }
    };

    let _ = events.send(EncodeEvent::TrackStarted { id: job.id });

    let slot = Arc::new(Mutex::new(child));
    if let Ok(mut registry) = children.lock() {
        registry.insert(job.id, slot.clone());
    }

    let exit = wait_for_exit(&slot, cancel);
    if let Ok(mut registry) = children.lock() {
        registry.remove(&job.id);
    }

    let stderr = read_tail(&log_path);
    let _ = fs::remove_file(&log_path);

    let interrupted = cancel.load(Ordering::SeqCst);

    match exit {
        Some(status) if status.success() && !interrupted => {
            if let Err(error) = finalize(&plan, settings.conflict_policy) {
                let _ = fs::remove_file(&plan.temp);
                let _ = events.send(EncodeEvent::TrackFailed {
                    id: job.id,
                    error: error.to_string(),
                });
                return;
            }
            let bytes = fs::metadata(&plan.destination).map(|meta| meta.len()).unwrap_or(0);
            let _ = events.send(EncodeEvent::TrackDone {
                id: job.id,
                output_path: plan.destination,
                output_bytes: bytes,
            });
        }
        Some(status) => {
            let _ = fs::remove_file(&plan.temp);
            if interrupted {
                let _ = events.send(EncodeEvent::TrackCancelled { id: job.id });
            } else {
                let _ = events.send(EncodeEvent::TrackFailed {
                    id: job.id,
                    error: if stderr.is_empty() {
                        format!("opusenc exited with {status}")
                    } else {
                        stderr
                    },
                });
            }
        }
        None => {
            let _ = fs::remove_file(&plan.temp);
            let _ = events.send(EncodeEvent::TrackFailed {
                id: job.id,
                error: if stderr.is_empty() {
                    "opusenc produced no exit status".to_string()
                } else {
                    stderr
                },
            });
        }
    }
}

/// Poll the child until it exits, killing it when the batch is cancelled.
fn wait_for_exit(
    slot: &Arc<Mutex<Child>>,
    cancel: &Arc<AtomicBool>,
) -> Option<std::process::ExitStatus> {
    let mut killed = false;
    loop {
        if !killed && cancel.load(Ordering::SeqCst) {
            killed = true;
            if let Ok(mut child) = slot.lock() {
                let _ = child.kill();
            }
        }
        {
            let mut child = slot.lock().ok()?;
            match child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => {}
                Err(_) => return None,
            }
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Move the finished `.opus.tmp` into place, only after a successful run.
fn finalize(plan: &OutputPlan, policy: ConflictPolicy) -> Result<(), EncoderError> {
    if plan.destination.exists() {
        // `fs::rename` refuses to replace an existing file on Windows.
        match policy {
            ConflictPolicy::Overwrite | ConflictPolicy::SkipExisting => {
                fs::remove_file(&plan.destination).map_err(|source| EncoderError::Finalize {
                    path: plan.destination.display().to_string(),
                    source,
                })?;
            }
            ConflictPolicy::Rename => {}
        }
    }
    fs::rename(&plan.temp, &plan.destination).map_err(|source| EncoderError::Finalize {
        path: plan.destination.display().to_string(),
        source,
    })
}

fn read_tail(path: &Path) -> String {
    let mut text = String::new();
    if let Ok(mut file) = File::open(path)
        && file.read_to_string(&mut text).is_err()
    {
        return String::new();
    }
    let trimmed = text.trim();
    if trimmed.len() <= STDERR_TAIL {
        return trimmed.to_string();
    }
    let start = trimmed.len() - STDERR_TAIL;
    let boundary = trimmed
        .char_indices()
        .map(|(index, _)| index)
        .find(|index| *index >= start)
        .unwrap_or(start);
    format!("…{}", &trimmed[boundary..])
}

/// Hide the console window a child process would otherwise flash on Windows.
fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BitrateMode, ConflictPolicy};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flac2opus-enc-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    fn args_strings(settings: &EncodeSettings) -> Vec<String> {
        build_opus_args(
            settings,
            Path::new("/music/Artist/Album/01 - Song.flac"),
            Path::new("/out/01 - Song.opus.tmp"),
        )
    }

    #[test]
    fn vbr_is_the_default_and_arguments_are_explicit() {
        let args = args_strings(&EncodeSettings::default());
        assert_eq!(args[0], "--bitrate");
        assert_eq!(args[1], "160");
        assert_eq!(args[2], "--vbr");
        assert_eq!(args[3], "--comp");
        assert_eq!(args[4], "10");
        assert!(!args.iter().any(|arg| arg == "--discard-pictures"));
        assert!(args.contains(&"/music/Artist/Album/01 - Song.flac".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("/out/01 - Song.opus.tmp"));
    }

    #[test]
    fn bitrate_modes_map_to_their_opusenc_flags() {
        let cases = [
            (BitrateMode::Vbr, "--vbr"),
            (BitrateMode::Cvbr, "--cvbr"),
            (BitrateMode::Cbr, "--hard-cbr"),
        ];
        for (mode, flag) in cases {
            let settings = EncodeSettings {
                bitrate_mode: mode,
                ..EncodeSettings::default()
            };
            let args = args_strings(&settings);
            assert!(args.contains(&flag.to_string()), "{mode:?} -> {flag}");
        }
    }

    #[test]
    fn custom_bitrate_and_complexity_are_forwarded() {
        let settings = EncodeSettings {
            bitrate_kbps: 96,
            complexity: 4,
            ..EncodeSettings::default()
        };
        let args = args_strings(&settings);
        assert_eq!(args[1], "96");
        assert_eq!(args[4], "4");
    }

    #[test]
    fn album_art_toggle_adds_discard_pictures() {
        let settings = EncodeSettings {
            keep_album_art: false,
            ..EncodeSettings::default()
        };
        let args = args_strings(&settings);
        assert!(args.contains(&"--discard-pictures".to_string()));

        let kept = args_strings(&EncodeSettings::default());
        assert!(!kept.contains(&"--discard-pictures".to_string()));
    }

    #[test]
    fn mirrored_outputs_keep_the_relative_structure() {
        let output = scratch("mirror");
        let settings = EncodeSettings {
            output_dir: Some(output.clone()),
            ..EncodeSettings::default()
        };
        let relative = Path::new("Artist").join("Album");
        let destination = output_destination(
            Path::new("/music/Artist/Album/01 Song.flac"),
            &relative,
            &settings,
        );
        assert_eq!(destination, output.join("Artist").join("Album").join("01 Song.opus"));
        let _ = fs::remove_dir_all(&output);
    }

    #[test]
    fn flattening_drops_the_structure_and_same_folder_sits_beside_the_source() {
        let output = scratch("flatten");
        let flat = EncodeSettings {
            output_dir: Some(output.clone()),
            preserve_structure: false,
            ..EncodeSettings::default()
        };
        let destination = output_destination(
            Path::new("/music/Artist/Album/01 Song.flac"),
            Path::new("Artist").join("Album").as_path(),
            &flat,
        );
        assert_eq!(destination, output.join("01 Song.opus"));

        let beside = EncodeSettings {
            output_mode: OutputMode::SameFolder,
            ..EncodeSettings::default()
        };
        let destination = output_destination(
            Path::new("/music/Artist/Album/01 Song.flac"),
            Path::new("Artist").join("Album").as_path(),
            &beside,
        );
        assert_eq!(
            destination,
            Path::new("/music/Artist/Album/01 Song.opus")
        );
        let _ = fs::remove_dir_all(&output);
    }

    #[test]
    fn temporary_files_append_tmp_to_the_full_name() {
        assert_eq!(
            temp_path(Path::new("/out/Song.opus")),
            PathBuf::from("/out/Song.opus.tmp")
        );
        assert_eq!(
            stderr_path(Path::new("/out/Song.opus")),
            PathBuf::from("/out/Song.opus.tmp.err")
        );
    }

    #[test]
    fn skip_existing_reports_a_skip_without_touching_the_file() {
        let output = scratch("skip");
        let existing = output.join("Song.opus");
        fs::write(&existing, b"already here").expect("write existing");

        let settings = EncodeSettings {
            output_dir: Some(output.clone()),
            conflict_policy: ConflictPolicy::SkipExisting,
            ..EncodeSettings::default()
        };
        let plan = plan_output(Path::new("/music/Song.flac"), Path::new(""), &settings);
        assert_eq!(plan.action, PlanAction::Skip);
        assert_eq!(plan.destination, existing);
        assert_eq!(plan.temp, output.join("Song.opus.tmp"));

        let _ = fs::remove_dir_all(&output);
    }

    #[test]
    fn rename_policy_picks_the_next_free_name() {
        let output = scratch("rename");
        fs::write(output.join("Song.opus"), b"one").expect("write one");
        fs::write(output.join("Song (1).opus"), b"two").expect("write two");

        let settings = EncodeSettings {
            output_dir: Some(output.clone()),
            conflict_policy: ConflictPolicy::Rename,
            ..EncodeSettings::default()
        };
        let plan = plan_output(Path::new("/music/Song.flac"), Path::new(""), &settings);
        assert_eq!(plan.destination, output.join("Song (2).opus"));
        assert_eq!(plan.action, PlanAction::Encode);

        let _ = fs::remove_dir_all(&output);
    }

    #[test]
    fn overwrite_policy_keeps_the_existing_name() {
        let output = scratch("overwrite");
        fs::write(output.join("Song.opus"), b"old").expect("write old");
        let settings = EncodeSettings {
            output_dir: Some(output.clone()),
            conflict_policy: ConflictPolicy::Overwrite,
            ..EncodeSettings::default()
        };
        let plan = plan_output(Path::new("/music/Song.flac"), Path::new(""), &settings);
        assert_eq!(plan.action, PlanAction::Encode);
        assert_eq!(plan.destination, output.join("Song.opus"));

        // The finalized file replaces the old one only through a rename of the
        // temporary file, so a crash mid-encode cannot corrupt the existing one.
        fs::write(&plan.temp, b"new").expect("write temp");
        finalize(&plan, ConflictPolicy::Overwrite).expect("finalize");
        assert_eq!(fs::read(&plan.destination).expect("read"), b"new");
        assert!(!plan.temp.exists());

        let _ = fs::remove_dir_all(&output);
    }

    #[test]
    fn a_missing_binary_reports_an_actionable_error() {
        let error = OpusEncBackend::resolve(Some(Path::new("/definitely/not/opusenc")));
        assert!(error.is_err());
        let message = error.err().map(|error| error.to_string()).unwrap_or_default();
        assert!(message.contains("opusenc"));
    }
}
