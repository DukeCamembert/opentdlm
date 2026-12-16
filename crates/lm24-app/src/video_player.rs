//! The video mode of `lm24-app`: the game's `.avi` drawn as a texture, streamed (no cache) and with
//! sound.
//!
//! ```text $env:LM24_VIDEO="intro"      # the introduction: info.avi, then pc_LM_int.AVI (once)
//! $env:LM24_VIDEO="info.avi"   # a name in the Data\avi folder $env:LM24_VIDEO="1.avi"      # a
//! car video (looped) ```
//!
//! The decoding is done by FFmpeg, as an external process (`LM24_FFMPEG`, next to the executable or
//! in `PATH`); raw AVIs need no decoder. Without a decoder the game goes on without video. The
//! clock is that of the app, and the audio is fed slightly ahead of the picture.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::window::{PresentMode, WindowResolution};

use lm24_audio_cpal::CpalOutput;
use lm24_data::video_avi::{
    search_description, extract_audio, search_ffmpeg, VideoFlow, AudioSource,
    FfmpegSources, InfoAvi,
};
use lm24_engine::audio::Output;

/// After how many seconds of the app the capture is requested (if `LM24_SCREENSHOT` is set).
const SECONDS_UNTIL_CAPTURE: f32 = 5.0;

/// The value of `LM24_VIDEO` (`None` = the video mode was not requested).
pub fn request() -> Option<String> {
    match std::env::var("LM24_VIDEO") {
        Ok(v) if !v.trim().is_empty() => Some(v.trim().to_string()),
        _ => None,
    }
}

/// Turns the value of `LM24_VIDEO` into a file path. `intro` = the introduction (`pc_LM_int.AVI`).
pub fn resolve(value: &str) -> PathBuf {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let folder = root.join("Data").join("avi");

    let name = if value.eq_ignore_ascii_case("intro") {
        "pc_LM_int.AVI".to_string()
    } else if value.eq_ignore_ascii_case("info") {
        "info.avi".to_string()
    } else {
        value.to_string()
    };

    let direct = PathBuf::from(&name);
    if direct.is_file() {
        return direct;
    }
    let in_install = folder.join(&name);
    if in_install.is_file() {
        return in_install;
    }
    if direct.extension().is_none() {
        let with_ext = folder.join(format!("{name}.avi"));
        if with_ext.is_file() {
            return with_ext;
        }
    }
    direct
}

/// `true` if this `.avi` belongs to the introduction (plays once, not in a loop).
fn is_intro(path: &std::path::Path) -> bool {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    name == "info.avi" || name == "pc_lm_int.avi"
}

/// What happened in a run of the video mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HowFinished {
    /// The video ended (once, no loop): the game can go on.
    NaturalEnd,
    /// The window was closed (`Esc` or the X): the app stops.
    Closed,
    /// There was no video (no file / no decoder): the game goes on.
    WithoutVideo,
}

/// Enters the video mode. Returns `true` if the app must stop (the window was closed).
pub fn run(value: &str) -> bool {
    let (requests, cycle): (Vec<PathBuf>, bool) = if value.eq_ignore_ascii_case("intro") {
        // The introduction, in this order and only once (as the game does).
        let info = resolve("info.avi");
        let main = resolve("intro");
        (vec![info, main], false)
    } else {
        let path = resolve(value);
        let cycle = !is_intro(&path);
        (vec![path], cycle)
    };

    println!(
        "video: request {value:?} -> {} file(s), {}",
        requests.len(),
        if cycle {
            "LOOPED"
        } else {
            "once (introduction)"
        }
    );

    let with_video = requests.iter().filter(|p| p.is_file()).count();
    if with_video == 0 {
        println!("video: NO VIDEO — none of the requested files exists");
        println!("video: the app goes on without video");
        return false;
    }
    match run_sequence(requests, cycle) {
        HowFinished::Closed => true,
        HowFinished::NaturalEnd => {
            println!("video: introduction/video finished — the app goes on to the game");
            false
        }
        HowFinished::WithoutVideo => false,
    }
}

/// A video ready to play (stream + 1st frame + sound).
struct Prepared {
    flow: VideoFlow,
    info: InfoAvi,
    first: Vec<u8>,
    audio: Option<AudioInScreen>,
}

/// Opens an `.avi` to play: stream, 1st frame and sound. `None` = it failed (already logged).
fn prepare(
    path: &std::path::Path,
    ffmpeg: Option<&lm24_data::video_avi::Ffmpeg>,
) -> Option<Prepared> {
    if !path.is_file() {
        println!(
            "video: NO VIDEO — the file does not exist ({})",
            path.display()
        );
        return None;
    }
    let mut flow = match VideoFlow::open(path, ffmpeg) {
        Ok(f) => f,
        Err(e) => {
            println!("video: NO VIDEO: {e}");
            return None;
        }
    };
    let info = flow.info().clone();
    println!(
        "video: {} ({}x{}, codec {}, {} frames in the header, {:.3} fps, {:.1} s) — streamed, no cache",
        path.display(),
        info.width,
        info.height,
        info.codec_text(),
        info.header_frames,
        info.fps(),
        info.duration()
    );
    // The audio extracted to a `.wav`, to listen to it outside the game.
    if let Ok(destination) = std::env::var("LM24_VIDEO_AUDIO_WAV") {
        let destination = wav_name_per_video(&PathBuf::from(destination.trim()), path);
        match extract_audio(path, &destination) {
            Ok(r) => println!(
                "video: audio -> {} ({} samples/channel, {} Hz, {} channels, {})",
                destination.display(),
                r.samples_per_channel,
                r.rate,
                r.channels,
                r.origin
            ),
            Err(e) => println!("video: no .wav — {e}"),
        }
    }
    let audio = open_audio(path, &info, ffmpeg);
    let first = match flow.next() {
        Ok(Some(q)) => q,
        Ok(None) => {
            println!(
                "video: the file gave no frame ({})",
                path.display()
            );
            return None;
        }
        Err(e) => {
            println!("video: NO VIDEO: {e}");
            return None;
        }
    };
    Some(Prepared {
        flow,
        info,
        first,
        audio,
    })
}

/// Plays the list of videos inside a single app (one window), because `bevy_winit` does not allow a
/// second event loop.
fn run_sequence(requests: Vec<PathBuf>, cycle: bool) -> HowFinished {
    let fonts = FfmpegSources::from_system();
    let ffmpeg = search_ffmpeg();
    match &ffmpeg {
        Some(ff) => println!("video: decoder {}", ff.path().display()),
        None => println!(
            "video: no FFmpeg decoder (searched: {})",
            search_description(&fonts).join(" | ")
        ),
    }

    let mut row: VecDeque<PathBuf> = requests.into_iter().collect();
    let mut first = None;
    while let Some(path) = row.pop_front() {
        if let Some(p) = prepare(&path, ffmpeg.as_ref()) {
            first = Some((path, p));
            break;
        }
    }
    let Some((path, p)) = first else {
        println!("video: no playable video — the app goes on to the game");
        return HowFinished::WithoutVideo;
    };

    let fps = if p.info.fps() > 0.0 {
        p.info.fps()
    } else {
        30.0
    };
    // The window shows the video at an integer scale (max. 1280×960).
    let scale = ((1280 / p.info.width.max(1)).min(960 / p.info.height.max(1))).max(1);
    let (window_width, window_height) = (p.info.width * scale, p.info.height * scale);
    println!(
        "video: window {window_width}x{window_height} (scale {scale}x), Esc key exits{}",
        if cycle { " (looped)" } else { "" }
    );

    // How it ended (`App::run` consumes the app and the world cannot be read afterwards).
    let closed = Arc::new(AtomicBool::new(false));
    let natural = Arc::new(AtomicBool::new(false));

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("Open TDLM (video {})", path.display()),
            resolution: WindowResolution::new(window_width, window_height),
            present_mode: PresentMode::AutoNoVsync,
            ..default()
        }),
        ..default()
    }))
    .insert_resource(InitialFrame {
        rgba: p.first,
        width: p.info.width,
        height: p.info.height,
        scale,
    })
    .insert_resource(Player {
        flow: p.flow,
        row,
        image: Handle::default(),
        interval: 1.0 / fps as f32,
        accumulated: 0.0,
        shown: 0,
        cycles: 0,
        cycle,
        report_interval: 5.0,
        since_report: 0.0,
        fps: fps as f32,
        window: Vec2::new(window_width as f32, window_height as f32),
    })
    .insert_resource(Outcome {
        closed: closed.clone(),
        natural: natural.clone(),
    })
    .add_systems(Startup, start)
    .add_systems(
        Update,
        (advance_video, exit_with_esc, capture_if_requested, diagnostics),
    );
    if let Some(a) = p.audio {
        app.insert_resource(a);
    }
    app.run();

    if closed.load(Ordering::Relaxed) || !natural.load(Ordering::Relaxed) {
        HowFinished::Closed
    } else {
        HowFinished::NaturalEnd
    }
}

/// Adds `-<name of the video>` before the extension (the introduction has 2 videos).
fn wav_name_per_video(destination: &std::path::Path, video: &std::path::Path) -> PathBuf {
    let stem = video
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    match (
        destination.file_stem().and_then(|s| s.to_str()),
        destination.extension().and_then(|s| s.to_str()),
    ) {
        (Some(base), Some(ext)) => destination.with_file_name(format!("{base}-{stem}.{ext}")),
        (Some(base), None) => destination.with_file_name(format!("{base}-{stem}")),
        _ => destination.to_path_buf(),
    }
}

/// Opens the audio of the `.avi` and the output of the card. Any failure returns `None` (the video
/// goes on) with a log line.
fn open_audio(
    path: &std::path::Path,
    info: &InfoAvi,
    ffmpeg: Option<&lm24_data::video_avi::Ffmpeg>,
) -> Option<AudioInScreen> {
    let font = match AudioSource::open(path, info, ffmpeg) {
        Ok(Some(f)) => f,
        Ok(None) => {
            println!("video: no sound — this .avi has no audio stream (the video goes on)");
            return None;
        }
        Err(e) => {
            println!("video: NO SOUND — {e} (the video goes on)");
            return None;
        }
    };
    let (rate, channels) = (font.rate(), font.channels());
    if rate == 0 || channels == 0 {
        println!("video: NO SOUND — the audio header does not give the rate/channels (the video goes on)");
        return None;
    }
    // The format of the card (not of the file) + resampling: asking the card for 22050 Hz fails on
    // some devices.
    let output = match CpalOutput::open() {
        Ok(s) => s,
        Err(e) => {
            println!("video: NO SOUND — could not open the card: {e} (the video goes on)");
            return None;
        }
    };
    let f = output.format();
    let resample = f.rate != rate || f.channels != channels;
    println!(
        "video: sound {} -> card '{}' at {} Hz, {} channels{}",
        font.description(),
        output.name(),
        f.rate,
        f.channels,
        if resample { " (resampled)" } else { "" }
    );
    Some(AudioInScreen {
        font,
        output,
        resampler: Resampler::new(rate, channels, f.rate, f.channels),
        sent_samples: 0,
        blocks: 0,
        end: false,
        resample,
        failed: false,
    })
}

/// The 1st frame, waiting to enter `Assets<Image>` (which only exists inside the app).
#[derive(Resource)]
struct InitialFrame {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    scale: u32,
}

/// Where the video mode says how it ended.
#[derive(Resource)]
struct Outcome {
    closed: Arc<AtomicBool>,
    natural: Arc<AtomicBool>,
}

/// What the video mode takes into the Bevy loop.
#[derive(Resource)]
struct Player {
    /// The stream of frames (FFmpeg or the raw `movi`), one frame at a time.
    flow: VideoFlow,
    /// The videos still to be played (the introduction has 2: `info` and `pc_LM_int`).
    row: VecDeque<PathBuf>,
    /// The texture on screen (the current frame).
    image: Handle<Image>,
    /// Seconds between frames (1/fps).
    interval: f32,
    /// Time since the last frame shown.
    accumulated: f32,
    /// How many frames were shown (for the log).
    shown: u64,
    /// How many times the video went back to the start (loop).
    cycles: u32,
    /// Whether the video repeats at the end (`false` = introduction).
    cycle: bool,
    /// Seconds between reports on `stdout`.
    report_interval: f32,
    /// Time since the last report.
    since_report: f32,
    /// The fps of the header (to turn frames into seconds).
    fps: f32,
    /// The window size (filled by the `Sprite`, also when the video changes).
    window: Vec2,
}

fn start(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    initial: Res<InitialFrame>,
    mut player: ResMut<Player>,
) {
    let image = Image::new(
        Extent3d {
            width: initial.width,
            height: initial.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        initial.rgba.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    player.image = images.add(image);
    commands.spawn(Camera2d);
    commands.spawn(Sprite {
        image: player.image.clone(),
        custom_size: Some(Vec2::new(
            (initial.width * initial.scale) as f32,
            (initial.height * initial.scale) as f32,
        )),
        ..default()
    });
}

/// Copies the next frame to the texture when it is time.
fn advance_video(
    mut commands: Commands,
    time: Res<Time>,
    mut player: ResMut<Player>,
    mut audio: Option<ResMut<AudioInScreen>>,
    outcome: Res<Outcome>,
    mut images: ResMut<Assets<Image>>,
    mut sprites: Query<&mut Sprite>,
) {
    player.accumulated += time.delta_secs();
    player.since_report += time.delta_secs();
    // The sound is fed in every frame of the app (not only when the video changes).
    feed_audio(
        audio.as_deref_mut(),
        player.shown as f64 / player.fps.max(1.0) as f64,
    );
    if player.accumulated < player.interval {
        return;
    }
    // The accumulator is reduced, not reset: resetting would delay the video by rounding each
    // frame.
    player.accumulated = player.accumulated.min(player.interval * 4.0);
    while player.accumulated >= player.interval {
        player.accumulated -= player.interval;
        match player.flow.next() {
            Ok(Some(rgba)) => {
                if let Some(mut image) = images.get_mut(&player.image) {
                    if let Some(data) = image.data.as_mut() {
                        if data.len() == rgba.len() {
                            data.copy_from_slice(&rgba);
                            player.shown += 1;
                        }
                    }
                }
            }
            Ok(None) => {
                if player.cycle {
                    if let Err(e) = player.flow.restart() {
                        println!("video: the video did not restart: {e} — exiting");
                        outcome.natural.store(true, Ordering::Relaxed);
                        commands.write_message(AppExit::Success);
                        return;
                    }
                    player.cycles += 1;
                    if let Some(a) = audio.as_deref_mut() {
                        if let Err(e) = a.font.restart() {
                            println!(
                                "video: the audio did not restart: {e} (the video goes on without sound)"
                            );
                            a.failed = true;
                        }
                    }
                    println!(
                        "video: loop {} ({} frames shown so far)",
                        player.cycles, player.shown
                    );
                    break;
                } else if swap_video(&mut commands, &mut player, &mut images, &mut sprites) {
                    // The next video of the sequence is already playing.
                    break;
                } else {
                    println!(
                        "video: end — {} frames shown ({:.2} s at {:.3} fps) — the app goes on to the game",
                        player.shown,
                        player.shown as f32 * player.interval,
                        player.fps
                    );
                    outcome.natural.store(true, Ordering::Relaxed);
                    commands.write_message(AppExit::Success);
                    return;
                }
            }
            Err(e) => {
                println!("video: the stream failed: {e} — exiting");
                outcome.natural.store(true, Ordering::Relaxed);
                commands.write_message(AppExit::Success);
                return;
            }
        }
    }

    if player.since_report >= player.report_interval {
        player.since_report = 0.0;
        let sound = match audio.as_deref() {
            Some(a) => {
                let e = a.output.statistics();
                format!(
                    "sound {} Hz/{} channels{}, {} samples delivered, {} blocks, end {}, dropped {}, failures {}",
                    a.output.format().rate,
                    a.output.format().channels,
                    if a.resample { " (resampled)" } else { "" },
                    a.sent_samples,
                    a.blocks,
                    a.end,
                    e.discarded,
                    e.gaps
                )
            }
            None => "no sound".to_string(),
        };
        println!(
            "video: {} frames shown (stream at {}), {sound}",
            player.shown,
            player.flow.counted()
        );
    }
}

/// Changes to the next video of the sequence without closing the window.
fn swap_video(
    commands: &mut Commands,
    player: &mut Player,
    images: &mut Assets<Image>,
    sprites: &mut Query<&mut Sprite>,
) -> bool {
    let ffmpeg = search_ffmpeg();
    while let Some(next) = player.row.pop_front() {
        let Some(p) = prepare(&next, ffmpeg.as_ref()) else {
            continue;
        };
        println!("video: next -> {}", next.display());
        let fps = if p.info.fps() > 0.0 {
            p.info.fps()
        } else {
            30.0
        };
        let image = Image::new(
            Extent3d {
                width: p.info.width,
                height: p.info.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            p.first,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        player.flow = p.flow;
        player.image = images.add(image);
        player.fps = fps as f32;
        player.interval = 1.0 / fps as f32;
        player.accumulated = 0.0;
        player.shown = 0;
        player.since_report = 0.0;
        if let Ok(mut sprite) = sprites.single_mut() {
            sprite.image = player.image.clone();
            sprite.custom_size = Some(player.window);
        }
        // The sound of the previous video stops (the resource is replaced/removed at the end of the
        // frame).
        commands.remove_resource::<AudioInScreen>();
        if let Some(a) = p.audio {
            commands.insert_resource(a);
        }
        return true;
    }
    false
}

/// `Esc` exits (the app stops, it does not go on to the game).
fn exit_with_esc(
    keys: Res<ButtonInput<KeyCode>>,
    mut output: MessageWriter<AppExit>,
    outcome: Res<Outcome>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        println!("video: Esc — exiting");
        outcome.closed.store(true, Ordering::Relaxed);
        output.write(AppExit::Success);
    }
}

/// With `LM24_SCREENSHOT=<file>` set, saves a capture
/// 5 s after the start.
fn capture_if_requested(
    mut commands: Commands,
    time: Res<Time>,
    mut requested: Local<bool>,
    player: Res<Player>,
) {
    let Ok(destination) = std::env::var("LM24_SCREENSHOT") else {
        return;
    };
    if *requested || time.elapsed_secs() < SECONDS_UNTIL_CAPTURE {
        return;
    }
    *requested = true;
    let destination = PathBuf::from(destination);
    println!(
        "capture: {} (frame {} of the stream, {:.1} s of the app)",
        destination.display(),
        player.flow.counted(),
        time.elapsed_secs()
    );
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(destination.clone()));
    info!("capture requested to {}", destination.display());
}

/// A report (once, at [`SECONDS_UNTIL_CAPTURE`] + 1 s) with the numbers that show that the frame is
/// on screen.
fn diagnostics(
    mut done: Local<bool>,
    time: Res<Time>,
    player: Res<Player>,
    audio: Option<Res<AudioInScreen>>,
    images: Res<Assets<Image>>,
    sprites: Query<&Sprite>,
    cameras: Query<(), With<Camera2d>>,
) {
    if *done || time.elapsed_secs() < SECONDS_UNTIL_CAPTURE + 1.0 {
        return;
    }
    *done = true;
    let bytes = images
        .get(&player.image)
        .and_then(|i| i.data.as_ref().map(|d| d.len()));
    let with_our: usize = sprites
        .iter()
        .filter(|s| s.image.id() == player.image.id())
        .count();
    let sound = match audio.as_deref() {
        Some(a) => {
            let e = a.output.statistics();
            format!(
                "sound: {} Hz/{} channels{}, {} samples, latency {:.3} s, dropped {}, failures {}",
                a.output.format().rate,
                a.output.format().channels,
                if a.resample { " (resampled)" } else { "" },
                a.sent_samples,
                a.output.latency_in_seconds(),
                e.discarded,
                e.gaps
            )
        }
        None => "sound: none".to_string(),
    };
    println!(
        "video: diagnosis — sprites {} ({} with our texture), cameras {}, texture {:?} B, frames shown {}, {sound}",
        sprites.iter().count(),
        with_our,
        cameras.iter().count(),
        bytes,
        player.shown
    );
}

// The audio: reading, simple resampling and delivery to the card.

/// The audio that is playing: the source (PCM of the AVI or FFmpeg) and the output of the card.
#[derive(Resource)]
struct AudioInScreen {
    font: AudioSource,
    output: CpalOutput,
    resampler: Resampler,
    /// Samples delivered to the card (all channels together).
    sent_samples: u64,
    /// How many blocks were read from the source.
    blocks: u64,
    /// The audio ended (a looped video sets it back to `false` in `restart`).
    end: bool,
    /// Whether it is being resampled (the card did not accept the rate of the file).
    resample: bool,
    /// The audio broke (it is not tried again); the video goes on.
    failed: bool,
}

/// How much sound is kept ahead of the frame on screen.
const LEAD_SECONDS: f64 = 0.2;

/// Delivers sound to the card until it is [`LEAD_SECONDS`] ahead of the video.
fn feed_audio(audio: Option<&mut AudioInScreen>, video_seconds: f64) {
    let Some(a) = audio else { return };
    if a.end || a.failed {
        return;
    }
    let format = a.output.format();
    let by_second = (format.rate as f64 * format.channels as f64).max(1.0);
    let sent = a.sent_samples as f64 / by_second;
    let target = video_seconds + LEAD_SECONDS;
    // The limit is what was delivered (`sent`), not what already left the speaker.
    if sent >= target {
        return;
    }
    let n = (((target - sent) * by_second).round() as usize).min((by_second * 0.3) as usize);
    if n == 0 {
        return;
    }
    let samples = a.produce(n);
    if samples.is_empty() {
        return;
    }
    a.output.write(&samples);
    a.sent_samples += samples.len() as u64;
}

impl AudioInScreen {
    /// Produces `n` samples in the card's format, reading what is needed from the source.
    fn produce(&mut self, n: usize) -> Vec<i16> {
        let mut output = Vec::with_capacity(n);
        while output.len() < n {
            if let Some(block) = self.resampler.produce(&mut self.font, n - output.len()) {
                output.extend_from_slice(&block);
                self.blocks += 1;
            } else {
                self.end = true;
                break;
            }
        }
        output
    }
}

/// Simple resampling (linear interpolation) and channel adaptation, only when the card does not
/// accept the file's format.
struct Resampler {
    rate_of: u32,
    channels_of: u16,
    rate_to: u32,
    channels_to: u16,
    /// Input samples already read and not consumed yet (interleaved).
    input: VecDeque<i16>,
    /// Position (in input frames, fractional) of the next output sample.
    pos: f64,
    /// The source ended.
    finished: bool,
}

impl Resampler {
    fn new(rate_of: u32, channels_of: u16, rate_to: u32, channels_to: u16) -> Resampler {
        Resampler {
            rate_of: rate_of.max(1),
            channels_of: channels_of.max(1),
            rate_to: rate_to.max(1),
            channels_to: channels_to.max(1),
            input: VecDeque::new(),
            pos: 0.0,
            finished: false,
        }
    }

    /// How many input frames are needed to give `n` output samples.
    fn precise_frames(&self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        let this_step = self.rate_of as f64 / self.rate_to as f64;
        (self.pos + this_step * (n as f64 - 1.0)).ceil() as usize + 2
    }

    fn available_frames(&self) -> usize {
        self.input.len() / self.channels_of as usize
    }

    /// An input sample (frame `f`, channel `c`) or `None` if it does not exist.
    fn sample(&self, f: usize, c: usize) -> Option<f64> {
        let i = f * self.channels_of as usize + c.min(self.channels_of as usize - 1);
        self.input.get(i).map(|v| *v as f64)
    }

    /// Produces up to `n` output samples; `None` when the source ended and nothing is left.
    fn produce(&mut self, font: &mut AudioSource, n: usize) -> Option<Vec<i16>> {
        // Reads from the source until there is enough input.
        while self.available_frames() < self.precise_frames(n) && !self.finished {
            match font.next() {
                Ok(Some(block)) => self.input.extend(block),
                Ok(None) => self.finished = true,
                Err(_) => self.finished = true,
            }
        }
        if self.input.is_empty() {
            return None;
        }
        let this_step = self.rate_of as f64 / self.rate_to as f64;
        let mut output = Vec::with_capacity(n * self.channels_to as usize);
        for _ in 0..n {
            let f = self.pos.floor() as usize;
            let fraction = self.pos - f as f64;
            for c in 0..self.channels_to as usize {
                let value = if self.channels_of == self.channels_to {
                    let a = self.sample(f, c);
                    let b = self.sample(f + 1, c);
                    interpolate(a, b, fraction)
                } else if self.channels_of == 1 {
                    // mono → N: repeat
                    let a = self.sample(f, 0);
                    let b = self.sample(f + 1, 0);
                    interpolate(a, b, fraction)
                } else if self.channels_to == 1 {
                    // N → mono: average of the input channels
                    let a = self.frame_mean(f);
                    let b = self.frame_mean(f + 1);
                    interpolate(a, b, fraction)
                } else {
                    let a = self.sample(f, c);
                    let b = self.sample(f + 1, c);
                    interpolate(a, b, fraction)
                };
                output.push(value.unwrap_or(0.0).round().clamp(-32768.0, 32767.0) as i16);
            }
            self.pos += this_step;
            // Consumes the frames already left behind.
            let consume = self.pos.floor() as usize;
            if consume > 0 {
                let samples = consume * self.channels_of as usize;
                let take = samples.min(self.input.len());
                self.input.drain(..take);
                self.pos -= (take / self.channels_of as usize) as f64;
            }
        }
        Some(output)
    }

    fn frame_mean(&self, f: usize) -> Option<f64> {
        let mut sum = 0.0;
        for c in 0..self.channels_of as usize {
            sum += self.sample(f, c)?;
        }
        Some(sum / self.channels_of as f64)
    }
}

fn interpolate(a: Option<f64>, b: Option<f64>, fraction: f64) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a + (b - a) * fraction),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

// A video playing inside another `App` (the game's introduction).

/// A video playing inside the game's `App`: the same logic as the stand-alone mode, but the caller
/// draws the frame.
pub(crate) struct VideoInTravel {
    flow: VideoFlow,
    audio: Option<AudioInScreen>,
    interval: f32,
    accumulated: f32,
    fps: f32,
    shown: u64,
    /// The size of the frames (RGBA, `width × height × 4`).
    pub width: u32,
    pub height: u32,
}

impl VideoInTravel {
    /// Opens the `.avi` (stream, 1st frame and sound). `None` = it failed (already logged).
    pub(crate) fn open(path: &std::path::Path) -> Option<(Self, Vec<u8>)> {
        let ffmpeg = search_ffmpeg();
        let p = prepare(path, ffmpeg.as_ref())?;
        let fps = if p.info.fps() > 0.0 {
            p.info.fps() as f32
        } else {
            30.0
        };
        let v = VideoInTravel {
            flow: p.flow,
            audio: p.audio,
            interval: 1.0 / fps,
            accumulated: 0.0,
            fps,
            shown: 1,
            width: p.info.width,
            height: p.info.height,
        };
        Some((v, p.first))
    }

    /// Advances `dt` seconds: feeds the sound and returns the new frame if it is time (`Ok(None)` =
    /// the same one).
    pub(crate) fn advance(&mut self, dt: f32) -> Result<Option<Vec<u8>>, ()> {
        self.accumulated += dt;
        feed_audio(
            self.audio.as_mut(),
            self.shown as f64 / self.fps.max(1.0) as f64,
        );
        // The accumulator is reduced (not reset), for the same reason as in `advance_video`.
        self.accumulated = self.accumulated.min(self.interval * 4.0);
        let mut new = None;
        while self.accumulated >= self.interval {
            self.accumulated -= self.interval;
            match self.flow.next() {
                Ok(Some(rgba)) => {
                    self.shown += 1;
                    new = Some(rgba);
                }
                Ok(None) => {
                    println!(
                        "video: end — {} frames shown ({:.2} s at {:.3} fps)",
                        self.shown,
                        self.shown as f32 * self.interval,
                        self.fps
                    );
                    return Err(());
                }
                Err(e) => {
                    println!("video: the stream failed: {e}");
                    return Err(());
                }
            }
        }
        Ok(new)
    }
}
