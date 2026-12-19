//! The game's `.avi` videos: the AVI container, the search for the decoder and the streaming
//! decoding (`stdout` of FFmpeg), without a cache.
//!
//! The installation has 63 `.avi` (`Data\avi\`): 57 are `IV50` (Indeo Video 5) and 6
//! (`flag0..5.avi`) are raw BI_RGB. Windows no longer ships an Indeo decoder that can be relied on,
//! so FFmpeg travels with the game; without it the game runs without video. The raw files need no
//! decoder.

use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Name of the decoder executable.
pub const FFMPEG_NAME: &str = "ffmpeg.exe";

/// How many bytes of FFmpeg's `stderr` stay in the error message.
const MAX_STDERR: usize = 800;

/// Size of the audio blocks the FFmpeg path delivers (bytes of `s16le`).
const AUDIO_FFMPEG_BLOCK: usize = 8192;

//
// Errors
//

/// Everything that can go wrong when reading a `.avi`, decoding it or reading its audio. There is
/// never a panic: the caller decides.
#[derive(Debug)]
pub enum VideoError {
    /// Read/write failure (missing file, no permission, …).
    Io {
        /// The path that was being used.
        path: PathBuf,
        /// The system error.
        source: io::Error,
    },
    /// The file does not start with `RIFF….AVI ` (it is not an AVI).
    NotAnAvi {
        /// The first bytes (up to 12), for diagnosis.
        start: Vec<u8>,
    },
    /// The AVI has no readable video stream (`strh`/`strf`).
    WithoutVideoFlow,
    /// The AVI has no audio stream (expected in 61 of the 63).
    WithoutAudioFlow,
    /// The dimensions read are zero (invalid header).
    InvalidDimensions {
        /// Width read.
        width: u32,
        /// Height read.
        height: u32,
    },
    /// Decoding is needed (codec `IV50` or another) and there is no decoder.
    WithoutDecoder {
        /// The places searched, in order.
        searched: Vec<String>,
        /// The codec of the file (so the message says what is missing).
        codec: String,
    },
    /// The FFmpeg process failed in the middle of the stream (with the truncated `stderr`).
    FfmpegFailed {
        /// The exit code (if the process ended).
        code: Option<i32>,
        /// What FFmpeg wrote to `stderr` (truncated).
        stderr: String,
    },
    /// The raw AVI uses a format we cannot convert (e.g. 8 bits with a palette).
    RawFormatNotSupported {
        /// Bits per pixel read from the `strf`.
        bits: u16,
    },
    /// The AVI audio is in a codec only FFmpeg can read, and there is no FFmpeg.
    AudioNotSupported {
        /// The description of the format read from the `WAVEFORMATEX`.
        format: String,
    },
    /// The AVI `PCM` audio has a number of bits we cannot convert.
    AudioPcmNotSupported {
        /// Bits per sample read from the `strf`.
        bits: u16,
    },
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VideoError::Io { path, source } => {
                write!(f, "I/O error in {}: {source}", path.display())
            }
            VideoError::NotAnAvi { start } => write!(
                f,
                "not an AVI (RIFF/AVI): first bytes {:?}",
                String::from_utf8_lossy(start)
            ),
            VideoError::WithoutVideoFlow => {
                write!(f, "the AVI has no readable video stream (strh/strf)")
            }
            VideoError::WithoutAudioFlow => write!(f, "the AVI has no audio stream"),
            VideoError::InvalidDimensions { width, height } => {
                write!(f, "invalid dimensions in the header: {width}x{height}")
            }
            VideoError::WithoutDecoder { searched, codec } => {
                write!(
                    f,
                    "no decoder for codec {codec} (the game runs without video). Searched in this order: {}",
                    searched.join(" | ")
                )
            }
            VideoError::FfmpegFailed { code, stderr } => {
                write!(f, "FFmpeg failed (code {:?}): {stderr}", code)
            }
            VideoError::RawFormatNotSupported { bits } => write!(
                f,
                "raw AVI with {bits} bits per pixel: only 24 and 32 bits can be converted"
            ),
            VideoError::AudioNotSupported { format } => write!(
                f,
                "the audio is {format}: without FFmpeg only PCM can be read (the video goes on without sound)"
            ),
            VideoError::AudioPcmNotSupported { bits } => write!(
                f,
                "PCM audio with {bits} bits per sample: only 8 and 16 bits can be converted"
            ),
        }
    }
}

impl std::error::Error for VideoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            VideoError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

fn error_io(path: &Path, source: io::Error) -> VideoError {
    VideoError::Io {
        path: path.to_path_buf(),
        source,
    }
}

//
// AVI (RIFF): the part of the header that matters
//

fn u16le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn fourcc(b: &[u8], off: usize) -> Option<[u8; 4]> {
    let s = b.get(off..off + 4)?;
    Some([s[0], s[1], s[2], s[3]])
}

/// A readable fourcc (`IV50`, `DIB `, …). Non-printable bytes become `.`.
pub fn fourcc_to_text(f: &[u8; 4]) -> String {
    f.iter()
        .map(|&c| {
            if (0x20..=0x7e).contains(&c) {
                c as char
            } else {
                '.'
            }
        })
        .collect()
}

/// What the header says about the audio (`strh`/`strf` of the `auds` stream).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoAudio {
    /// O `wFormatTag` do `WAVEFORMATEX` (1 = PCM).
    pub format: u16,
    /// Number of channels.
    pub channels: u16,
    /// Samples per second.
    pub rate: u32,
    /// Bits per sample.
    pub bits: u16,
    /// The size of a block (`nBlockAlign`).
    pub block: u16,
    /// The index of the audio stream in the AVI (to find the `##wb` chunks).
    pub index: u32,
}

impl InfoAudio {
    /// `true` if it is PCM (needs no decoder).
    pub fn is_pcm(&self) -> bool {
        self.format == 1
    }

    /// A short description for the reports.
    pub fn description(&self) -> String {
        let name = if self.is_pcm() {
            if self.bits <= 8 {
                "pcm_u8".to_string()
            } else {
                "pcm_s16le".to_string()
            }
        } else {
            format!("wFormatTag={} (non-PCM)", self.format)
        };
        format!(
            "{name} {} Hz, {} channel(s), {} bits",
            self.rate, self.channels, self.bits
        )
    }
}

/// What the header of a `.avi` says.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoAvi {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels (absolute value: in the AVI it may be negative = top-down).
    pub height: u32,
    /// The fourcc of the video codec (`IV50`, `DIB `, …).
    pub codec: [u8; 4],
    /// `biCompression` of the video `strf` (0 = `BI_RGB`, raw).
    pub compression: u32,
    /// Bits per pixel of the video.
    pub bits_per_pixel: u16,
    /// The signed `biHeight` of the video (positive = rows from bottom to top).
    pub height_with_sign: i32,
    /// `dwTotalFrames` of the `avih` (0 if the file does not say).
    pub header_frames: u32,
    /// O `dwMicroSecPerFrame` do `avih`.
    pub micros_per_frame: u32,
    /// The file size in bytes.
    pub size: u64,
    /// The audio of the file (only 2 of the 63 have it).
    pub audio: Option<InfoAudio>,
}

impl InfoAvi {
    /// Reads the header of a `.avi` of the installation (read only).
    pub fn open(path: &Path) -> Result<InfoAvi, VideoError> {
        // Only the first 64 KB are read: the `hdrl` is always at the start.
        let mut f = File::open(path).map_err(|e| error_io(path, e))?;
        let mut header = vec![0u8; 64 * 1024];
        let read = read_until_to_end(&mut f, &mut header).map_err(|e| error_io(path, e))?;
        header.truncate(read);
        let size = f.metadata().map_err(|e| error_io(path, e))?.len();
        let mut info = InfoAvi::from_bytes(&header)?;
        info.size = size;
        Ok(info)
    }

    /// Reads the header from the bytes. `size` becomes that of the given bytes; `open` corrects it
    /// with the file size.
    pub fn from_bytes(data: &[u8]) -> Result<InfoAvi, VideoError> {
        if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"AVI " {
            return Err(VideoError::NotAnAvi {
                start: data.iter().take(12).copied().collect(),
            });
        }
        let end = (u32le(data, 4).unwrap_or(0) as usize + 8).min(data.len());

        let mut cab = Header::default();
        let mut p = 12;
        while p + 8 <= end {
            let Some(id) = fourcc(data, p) else { break };
            let Some(n) = u32le(data, p + 4) else { break };
            let (d0, d1) = (p + 8, p + 8 + n as usize);
            if d1 > end {
                break;
            }
            if &id == b"LIST" && d1 >= d0 + 4 {
                let kind = fourcc(data, d0).unwrap_or(*b"    ");
                if &kind == b"hdrl" {
                    cab.walk_list(data, d0 + 4, d1);
                }
            } else if &id == b"avih" {
                cab.read_avih(&data[d0..d1]);
            }
            p = d1 + (n as usize & 1);
        }

        let Some(flow) = cab.flow else {
            return Err(VideoError::WithoutVideoFlow);
        };
        let width = if cab.width != 0 {
            cab.width
        } else {
            flow.width
        };
        let height = if cab.height != 0 {
            cab.height
        } else {
            flow.height_with_sign.unsigned_abs()
        };
        if width == 0 || height == 0 {
            return Err(VideoError::InvalidDimensions { width, height });
        }
        // The codec: `biCompression` of the `strf` rules (the same id FFmpeg reports); the
        // `fccHandler` of the `strh` is only a fallback.
        let codec = if flow.compression != 0 && flow.fourcc_compression != [0; 4] {
            flow.fourcc_compression
        } else if flow.handler != [0; 4] && flow.handler != *b"    " {
            flow.handler
        } else {
            [0; 4]
        };
        Ok(InfoAvi {
            width,
            height,
            codec,
            compression: flow.compression,
            bits_per_pixel: flow.bits,
            height_with_sign: flow.height_with_sign,
            header_frames: cab.frames,
            micros_per_frame: cab.micros,
            size: data.len() as u64,
            audio: cab.audio,
        })
    }

    /// Frames per second (0 if the header does not say).
    pub fn fps(&self) -> f64 {
        if self.micros_per_frame == 0 {
            0.0
        } else {
            1_000_000.0 / self.micros_per_frame as f64
        }
    }

    /// Duration in seconds, from the two numbers of the `avih` (0 if one is missing).
    pub fn duration(&self) -> f64 {
        self.header_frames as f64 * self.micros_per_frame as f64 / 1_000_000.0
    }

    /// `true` if the video is raw BI_RGB (needs no codec).
    pub fn is_raw(&self) -> bool {
        self.compression == 0 || self.codec == *b"DIB " || self.codec == *b"RGB "
    }

    /// The codec as text: `IV50`, `BI_RGB (raw)`, …
    pub fn codec_text(&self) -> String {
        if self.is_raw() {
            "BI_RGB (raw)".to_string()
        } else {
            fourcc_to_text(&self.codec)
        }
    }

    /// Bytes of an RGBA8 frame.
    pub fn bytes_per_frame(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

fn read_until_to_end(f: &mut File, destination: &mut [u8]) -> io::Result<usize> {
    let mut total = 0usize;
    while total < destination.len() {
        match f.read(&mut destination[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

#[derive(Default)]
struct Header {
    micros: u32,
    frames: u32,
    width: u32,
    height: u32,
    flow: Option<Flow>,
    audio: Option<InfoAudio>,
    stream_index: u32,
}

#[derive(Default, Clone)]
struct Flow {
    kind: [u8; 4],
    handler: [u8; 4],
    width: u32,
    height_with_sign: i32,
    bits: u16,
    compression: u32,
    fourcc_compression: [u8; 4],
}

impl Header {
    fn read_avih(&mut self, b: &[u8]) {
        self.micros = u32le(b, 0).unwrap_or(self.micros);
        self.frames = u32le(b, 16).unwrap_or(self.frames);
        self.width = u32le(b, 32).unwrap_or(self.width);
        self.height = u32le(b, 36).unwrap_or(self.height);
    }

    fn walk_list(&mut self, data: &[u8], ini: usize, end: usize) {
        let mut p = ini;
        while p + 8 <= end {
            let Some(id) = fourcc(data, p) else { break };
            let Some(n) = u32le(data, p + 4) else { break };
            let (d0, d1) = (p + 8, p + 8 + n as usize);
            if d1 > end {
                break;
            }
            if &id == b"avih" {
                self.read_avih(&data[d0..d1]);
            } else if &id == b"LIST" && d1 >= d0 + 4 {
                let kind = fourcc(data, d0).unwrap_or(*b"    ");
                if &kind == b"strl" {
                    let index = self.stream_index;
                    if let Some((f, a)) = Self::read_strl(&data[d0 + 4..d1], index) {
                        if &f.kind == b"vids" && self.flow.is_none() {
                            self.flow = Some(f);
                        } else if &f.kind == b"auds" && self.audio.is_none() {
                            self.audio = a;
                        }
                    }
                    self.stream_index += 1;
                }
            }
            p = d1 + (n as usize & 1);
        }
    }

    fn read_strl(b: &[u8], index: u32) -> Option<(Flow, Option<InfoAudio>)> {
        let end = b.len();
        let mut f = Flow::default();
        let mut audio: Option<InfoAudio> = None;
        let mut p = 0usize;
        while p + 8 <= end {
            let id = fourcc(b, p)?;
            let n = u32le(b, p + 4)? as usize;
            let (d0, d1) = (p + 8, p + 8 + n);
            if d1 > end {
                break;
            }
            let body = &b[d0..d1];
            match &id {
                b"strh" => {
                    f.kind = fourcc(body, 0)?;
                    f.handler = fourcc(body, 4)?;
                }
                b"strf" => {
                    if &f.kind == b"auds" {
                        audio = Some(InfoAudio {
                            format: u16le(body, 0).unwrap_or(0),
                            channels: u16le(body, 2).unwrap_or(0),
                            rate: u32le(body, 4).unwrap_or(0),
                            block: u16le(body, 12).unwrap_or(0),
                            bits: u16le(body, 14).unwrap_or(0),
                            index,
                        });
                    } else {
                        f.width = u32le(body, 4)
                            .map(|v| (v as i32).unsigned_abs())
                            .unwrap_or(0);
                        f.height_with_sign = u32le(body, 8).map(|v| v as i32).unwrap_or(0);
                        f.bits = u16le(body, 14).unwrap_or(0);
                        f.compression = u32le(body, 16).unwrap_or(0);
                        if f.compression != 0 {
                            f.fourcc_compression = fourcc(body, 16).unwrap_or([0; 4]);
                        }
                    }
                }
                _ => {}
            }
            p = d1 + (n & 1);
        }
        if &f.kind == b"auds" {
            Some((f, audio))
        } else if f.kind == [0; 4] && f.width == 0 {
            None
        } else {
            Some((f, audio))
        }
    }
}

/// The range of the `LIST movi` of an AVI: `(offset of the 1st sub-chunk, end offset)`. Only the
/// chunk headers are read.
pub fn movi_interval(path: &Path) -> Result<(u64, u64), VideoError> {
    let mut f = File::open(path).map_err(|e| error_io(path, e))?;
    let size = f.metadata().map_err(|e| error_io(path, e))?.len();
    let mut cab = [0u8; 12];
    f.read_exact(&mut cab).map_err(|e| error_io(path, e))?;
    if &cab[0..4] != b"RIFF" || &cab[8..12] != b"AVI " {
        return Err(VideoError::NotAnAvi {
            start: cab.to_vec(),
        });
    }
    let mut p = 12u64;
    while p + 12 <= size {
        f.seek(SeekFrom::Start(p))
            .map_err(|e| error_io(path, e))?;
        let mut h = [0u8; 12];
        if f.read_exact(&mut h).is_err() {
            break;
        }
        let n = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64;
        let chunk_end = p + 8 + n;
        if chunk_end > size {
            break;
        }
        if &h[0..4] == b"LIST" && &h[8..12] == b"movi" {
            return Ok((p + 12, chunk_end));
        }
        p = chunk_end + (n & 1);
    }
    Err(VideoError::WithoutVideoFlow)
}

//
// The decoder (FFmpeg)
//

/// The FFmpeg executable to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ffmpeg {
    path: PathBuf,
}

impl Ffmpeg {
    /// The path of the executable.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Accepts an executable or a folder (adds `ffmpeg.exe`). Only returns `Some` if the file
    /// exists.
    pub fn from(path: impl Into<PathBuf>) -> Option<Ffmpeg> {
        let path = path.into();
        let exe = if path.is_dir() {
            path.join(FFMPEG_NAME)
        } else {
            path
        };
        exe.is_file().then_some(Ffmpeg { path: exe })
    }

    /// The first line of `ffmpeg -version` (so the report says what was used).
    pub fn version(&self) -> Result<String, VideoError> {
        let output = ffmpeg_command(&self.path)
            .arg("-hide_banner")
            .arg("-version")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| error_io(&self.path, e))?;
        if !output.status.success() {
            return Err(VideoError::FfmpegFailed {
                code: output.status.code(),
                stderr: truncate(&String::from_utf8_lossy(&output.stderr)),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string())
    }
}

/// The command that starts FFmpeg. On Windows, with `CREATE_NO_WINDOW`: the release game has no
/// console (`no-console`), and without this flag every start of `ffmpeg.exe` (a console program)
/// opened a new command prompt window, which also delayed the video.
fn ffmpeg_command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Where to look for the decoder. It is a structure so the tests can ask for a search with nothing.
#[derive(Debug, Clone, Default)]
pub struct FfmpegSources {
    /// The value of `LM24_FFMPEG` (file or folder).
    pub env: Option<PathBuf>,
    /// The folder of the app executable.
    pub exe_folder: Option<PathBuf>,
    /// The value of `PATH`.
    pub path: Option<OsString>,
}

impl FfmpegSources {
    /// The real sources: the environment and the folder of the current executable.
    pub fn from_system() -> FfmpegSources {
        FfmpegSources {
            env: std::env::var_os("LM24_FFMPEG").map(PathBuf::from),
            exe_folder: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf)),
            path: std::env::var_os("PATH"),
        }
    }
}

/// Looks for the decoder in order: `LM24_FFMPEG` → next to the executable → `PATH`.
pub fn search_ffmpeg_in(sources: &FfmpegSources) -> Option<Ffmpeg> {
    if let Some(p) = &sources.env {
        if let Some(f) = Ffmpeg::from(p.clone()) {
            return Some(f);
        }
    }
    if let Some(dir) = &sources.exe_folder {
        for rel in ["tools/ffmpeg/ffmpeg.exe", "ffmpeg.exe"] {
            if let Some(f) = Ffmpeg::from(dir.join(rel)) {
                return Some(f);
            }
        }
    }
    if let Some(path) = &sources.path {
        for dir in std::env::split_paths(path) {
            if let Some(f) = Ffmpeg::from(dir.join(FFMPEG_NAME)) {
                return Some(f);
            }
        }
    }
    None
}

/// Looks for the decoder in the real sources of the system.
pub fn search_ffmpeg() -> Option<Ffmpeg> {
    search_ffmpeg_in(&FfmpegSources::from_system())
}

/// The list, in order, of the places where the decoder was (or would be) searched.
pub fn search_description(sources: &FfmpegSources) -> Vec<String> {
    let mut out = Vec::new();
    match &sources.env {
        Some(p) => out.push(format!("LM24_FFMPEG={}", p.display())),
        None => out.push("LM24_FFMPEG (not set)".to_string()),
    }
    match &sources.exe_folder {
        Some(d) => {
            out.push(format!("{}\\tools\\ffmpeg\\ffmpeg.exe", d.display()));
            out.push(format!("{}\\ffmpeg.exe", d.display()));
        }
        None => out.push("the folder of the executable (unknown)".to_string()),
    }
    match &sources.path {
        Some(p) => out.push(format!(
            "PATH ({} entries)",
            std::env::split_paths(p).count()
        )),
        None => out.push("PATH (empty)".to_string()),
    }
    out
}

fn truncate(s: &str) -> String {
    let s = s.trim();
    if s.len() <= MAX_STDERR {
        s.to_string()
    } else {
        let mut cut = MAX_STDERR;
        while cut > 0 && !s.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("…{}", &s[s.len() - cut..])
    }
}

//
// The video stream (one frame at a time, without a cache)
//

/// A stream of RGBA8 frames, with one frame in memory. The `BI_RGB` files are read here from the
/// `movi`; the others come from FFmpeg.
#[derive(Debug)]
pub struct VideoFlow {
    info: InfoAvi,
    source: VideoSource,
    /// How many frames came out since the last `restart`.
    counted: u64,
}

#[derive(Debug)]
enum VideoSource {
    Raw(RawReader),
    Ffmpeg(FfmpegReader),
}

impl VideoFlow {
    /// Opens the stream of the `.avi`. `ffmpeg = None` only works for the `BI_RGB` files.
    pub fn open(path: &Path, ffmpeg: Option<&Ffmpeg>) -> Result<VideoFlow, VideoError> {
        let info = InfoAvi::open(path)?;
        let source = if info.is_raw() {
            VideoSource::Raw(RawReader::open(path, &info)?)
        } else {
            let Some(ff) = ffmpeg else {
                return Err(VideoError::WithoutDecoder {
                    searched: search_description(&FfmpegSources::from_system()),
                    codec: info.codec_text(),
                });
            };
            VideoSource::Ffmpeg(FfmpegReader::open(
                ff,
                path,
                info.bytes_per_frame(),
            )?)
        };
        Ok(VideoFlow {
            info,
            source,
            counted: 0,
        })
    }

    /// The file header (dimensions, codec, fps, audio, …).
    pub fn info(&self) -> &InfoAvi {
        &self.info
    }

    /// Width of the frames.
    pub fn width(&self) -> u32 {
        self.info.width
    }

    /// Height of the frames.
    pub fn height(&self) -> u32 {
        self.info.height
    }

    /// How many frames came out since the last [`VideoFlow::restart`].
    pub fn counted(&self) -> u64 {
        self.counted
    }

    /// The next frame in RGBA8, or `None` at the end of the stream. One decoded frame = one
    /// returned frame.
    pub fn next(&mut self) -> Result<Option<Vec<u8>>, VideoError> {
        let q = match &mut self.source {
            VideoSource::Raw(l) => l.next(),
            VideoSource::Ffmpeg(l) => l.next(),
        }?;
        if q.is_some() {
            self.counted += 1;
        }
        Ok(q)
    }

    /// Goes back to the start (the loop of the flags, cars and trophies).
    pub fn restart(&mut self) -> Result<(), VideoError> {
        match &mut self.source {
            VideoSource::Raw(l) => l.restart(),
            VideoSource::Ffmpeg(l) => l.restart(),
        }?;
        self.counted = 0;
        Ok(())
    }
}

/// A chunk of the `movi`: the id, the offset of the body and the size.
#[derive(Debug, Clone, Copy)]
struct ChunkMovi {
    id: [u8; 4],
    start: u64,
    size: u64,
}

/// Walks the chunks of the `movi` by their headers (with `seek`), going down into the `LIST` (`rec
/// ` in the OpenDML AVIs).
#[derive(Debug)]
struct MoviWalker {
    /// Stack of `(position, end)`: the last entry is the space being read.
    stack: Vec<(u64, u64)>,
    initial: (u64, u64),
}

impl MoviWalker {
    fn new(ini: u64, end: u64) -> MoviWalker {
        MoviWalker {
            stack: vec![(ini, end)],
            initial: (ini, end),
        }
    }

    fn restart(&mut self) {
        self.stack.clear();
        self.stack.push(self.initial);
    }

    fn next(&mut self, f: &mut File) -> io::Result<Option<ChunkMovi>> {
        loop {
            let Some(&(p, end)) = self.stack.last() else {
                return Ok(None);
            };
            if p + 8 > end {
                self.stack.pop();
                continue;
            }
            f.seek(SeekFrom::Start(p))?;
            let mut h = [0u8; 8];
            if f.read_exact(&mut h).is_err() {
                self.stack.pop();
                continue;
            }
            let n = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64;
            let start = p + 8;
            let next = start + n + (n & 1);
            if let Some(last) = self.stack.last_mut() {
                *last = (next, end);
            }
            let id = [h[0], h[1], h[2], h[3]];
            if &id == b"LIST" && n >= 4 {
                let mut kind = [0u8; 4];
                f.seek(SeekFrom::Start(start))?;
                if f.read_exact(&mut kind).is_err() {
                    continue;
                }
                if &kind == b"rec " || &kind == b"movi" {
                    self.stack.push((start + 4, start + n));
                }
                continue;
            }
            return Ok(Some(ChunkMovi {
                id,
                start,
                size: n,
            }));
        }
    }
}

/// Reads the video chunks (`00dc`/`00db`) of the `movi`, one frame at a time.
#[derive(Debug)]
struct RawReader {
    archive: File,
    info: InfoAvi,
    walker: MoviWalker,
}

impl RawReader {
    fn open(path: &Path, info: &InfoAvi) -> Result<RawReader, VideoError> {
        if info.bits_per_pixel != 24 && info.bits_per_pixel != 32 {
            return Err(VideoError::RawFormatNotSupported {
                bits: info.bits_per_pixel,
            });
        }
        let (movi_ini, movi_end) = movi_interval(path)?;
        let archive = File::open(path).map_err(|e| error_io(path, e))?;
        Ok(RawReader {
            archive,
            info: info.clone(),
            walker: MoviWalker::new(movi_ini, movi_end),
        })
    }

    fn restart(&mut self) -> Result<(), VideoError> {
        self.walker.restart();
        Ok(())
    }

    fn next(&mut self) -> Result<Option<Vec<u8>>, VideoError> {
        let w = self.info.width as usize;
        let h = self.info.height as usize;
        let bpp = self.info.bits_per_pixel as usize / 8;
        let line = w * bpp;
        let precise = line * h;
        let mut raw = vec![0u8; precise];
        loop {
            let Some(c) = self
                .walker
                .next(&mut self.archive)
                .map_err(|e| error_io(Path::new("<avi>"), e))?
            else {
                return Ok(None);
            };
            let is_video = &c.id[0..2] == b"00" && (&c.id[2..4] == b"dc" || &c.id[2..4] == b"db");
            if !is_video || c.size < precise as u64 {
                // Audio, index, `JUNK` or a short frame: skipped.
                continue;
            }
            self.archive
                .seek(SeekFrom::Start(c.start))
                .map_err(|e| error_io(Path::new("<avi>"), e))?;
            self.archive
                .read_exact(&mut raw)
                .map_err(|e| error_io(Path::new("<avi>"), e))?;
            return Ok(Some(bgr_to_rgba(
                &raw,
                w,
                h,
                bpp,
                self.info.height_with_sign > 0,
            )));
        }
    }
}

/// `BGR[A]` → `RGBA` with the vertical flip of the AVI (`biHeight > 0` = from bottom to top).
fn bgr_to_rgba(raw: &[u8], w: usize, h: usize, bpp: usize, from_low_to_top: bool) -> Vec<u8> {
    let line = w * bpp;
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        let origin = if from_low_to_top {
            (h - 1 - y) * line
        } else {
            y * line
        };
        for x in 0..w {
            let i = origin + x * bpp;
            let o = (y * w + x) * 4;
            rgba[o] = raw[i + 2];
            rgba[o + 1] = raw[i + 1];
            rgba[o + 2] = raw[i];
            rgba[o + 3] = 255;
        }
    }
    rgba
}

/// The `stdout` of FFmpeg as a stream of RGBA8 frames.
#[derive(Debug)]
struct FfmpegReader {
    child: Child,
    output: ChildStdout,
    error: Arc<Mutex<String>>,
    drain: Option<JoinHandle<()>>,
    /// The common arguments (to open again in `restart`).
    path: PathBuf,
    exe: PathBuf,
    /// `width × height × 4`.
    frame_size: usize,
    closed: bool,
}

impl FfmpegReader {
    fn open(
        ffmpeg: &Ffmpeg,
        path: &Path,
        frame_size: usize,
    ) -> Result<FfmpegReader, VideoError> {
        Self::throw(ffmpeg, path, frame_size)
    }

    fn throw(
        ffmpeg: &Ffmpeg,
        path: &Path,
        frame_size: usize,
    ) -> Result<FfmpegReader, VideoError> {
        let mut child = ffmpeg_command(ffmpeg.path())
            .arg("-nostdin")
            .arg("-hide_banner")
            .arg("-v")
            .arg("error")
            .arg("-i")
            .arg(path)
            .arg("-map")
            .arg("0:v:0")
            .arg("-an")
            // Without duplicating or dropping frames: one decoded = one returned.
            .arg("-fps_mode")
            .arg("passthrough")
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| error_io(ffmpeg.path(), e))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| VideoError::FfmpegFailed {
                code: None,
                stderr: "could not read the stdout of FFmpeg".to_string(),
            })?;
        // `stderr` is drained in a thread; otherwise FFmpeg could block writing if the pipe filled
        // up.
        let error = Arc::new(Mutex::new(String::new()));
        let drain = child.stderr.take().map(|mut e| {
            let destination = Arc::clone(&error);
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = e.read_to_string(&mut text);
                if let Ok(mut g) = destination.lock() {
                    g.push_str(&text);
                }
            })
        });
        Ok(FfmpegReader {
            child,
            output,
            error,
            drain,
            path: path.to_path_buf(),
            exe: ffmpeg.path().to_path_buf(),
            frame_size: frame_size.max(1),
            closed: false,
        })
    }

    fn next(&mut self) -> Result<Option<Vec<u8>>, VideoError> {
        let mut buf = vec![0u8; self.frame_size];
        match self.output.read_exact(&mut buf) {
            Ok(()) => Ok(Some(buf)),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                self.close()?;
                Ok(None)
            }
            Err(e) => Err(VideoError::Io {
                path: Path::new("<ffmpeg stdout>").to_path_buf(),
                source: e,
            }),
        }
    }

    fn restart(&mut self) -> Result<(), VideoError> {
        let exe = self.exe.clone();
        let path = self.path.clone();
        let size = self.frame_size;
        self.close_without_error();
        *self = Self::throw(&Ffmpeg { path: exe }, &path, size)?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), VideoError> {
        self.closed = true;
        let status = self.child.wait();
        if let Some(h) = self.drain.take() {
            let _ = h.join();
        }
        let text = self.error.lock().map(|g| g.clone()).unwrap_or_default();
        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(VideoError::FfmpegFailed {
                code: s.code(),
                stderr: truncate(&text),
            }),
            Err(e) => Err(VideoError::Io {
                path: Path::new("<ffmpeg>").to_path_buf(),
                source: e,
            }),
        }
    }

    fn close_without_error(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(h) = self.drain.take() {
            let _ = h.join();
        }
        self.closed = true;
    }
}

impl Drop for FfmpegReader {
    fn drop(&mut self) {
        if !self.closed {
            self.close_without_error();
        }
    }
}

//
// The audio (streaming)
//

/// The audio of the AVI, also one block at a time. `open` returns `Ok(None)` when the file has no
/// audio (61 of the 63).
pub enum AudioSource {
    /// `pcm_s16le` / `pcm_u8` read from the `movi` (without a decoder).
    Pcm(PcmReader),
    /// Any other codec, decoded by FFmpeg to `s16le`.
    Ffmpeg(FfmpegReaderAudio),
}

impl AudioSource {
    /// Opens the audio of the `.avi` (`None` = there is no audio stream).
    pub fn open(
        path: &Path,
        info: &InfoAvi,
        ffmpeg: Option<&Ffmpeg>,
    ) -> Result<Option<AudioSource>, VideoError> {
        let Some(a) = &info.audio else {
            return Ok(None);
        };
        if a.is_pcm() {
            if a.bits != 8 && a.bits != 16 {
                return Err(VideoError::AudioPcmNotSupported { bits: a.bits });
            }
            Ok(Some(AudioSource::Pcm(PcmReader::open(path, a)?)))
        } else {
            let Some(ff) = ffmpeg else {
                return Err(VideoError::AudioNotSupported {
                    format: a.description(),
                });
            };
            Ok(Some(AudioSource::Ffmpeg(FfmpegReaderAudio::open(
                ff, path, a,
            )?)))
        }
    }

    /// Samples per second.
    pub fn rate(&self) -> u32 {
        match self {
            AudioSource::Pcm(l) => l.audio.rate,
            AudioSource::Ffmpeg(l) => l.audio.rate,
        }
    }

    /// Channels.
    pub fn channels(&self) -> u16 {
        match self {
            AudioSource::Pcm(l) => l.audio.channels,
            AudioSource::Ffmpeg(l) => l.audio.channels,
        }
    }

    /// The description of what was opened (`pcm_u8 22050 Hz mono`, …).
    pub fn description(&self) -> String {
        match self {
            AudioSource::Pcm(l) => format!("{} (PCM read from the AVI)", l.audio.description()),
            AudioSource::Ffmpeg(l) => {
                format!("{} (decoded by FFmpeg)", l.audio.description())
            }
        }
    }

    /// The next block of interleaved `i16` samples, or `None` at the end of the audio.
    pub fn next(&mut self) -> Result<Option<Vec<i16>>, VideoError> {
        match self {
            AudioSource::Pcm(l) => l.next(),
            AudioSource::Ffmpeg(l) => l.next(),
        }
    }

    /// Goes back to the start (for looping video).
    pub fn restart(&mut self) -> Result<(), VideoError> {
        match self {
            AudioSource::Pcm(l) => l.restart(),
            AudioSource::Ffmpeg(l) => l.restart(),
        }
    }
}

/// Reads the audio chunks (`##wb`) of the `movi` and converts them to `i16`.
#[derive(Debug)]
pub struct PcmReader {
    archive: File,
    audio: InfoAudio,
    walker: MoviWalker,
}

impl PcmReader {
    fn open(path: &Path, audio: &InfoAudio) -> Result<PcmReader, VideoError> {
        let (movi_ini, movi_end) = movi_interval(path)?;
        let archive = File::open(path).map_err(|e| error_io(path, e))?;
        Ok(PcmReader {
            archive,
            audio: audio.clone(),
            walker: MoviWalker::new(movi_ini, movi_end),
        })
    }

    fn restart(&mut self) -> Result<(), VideoError> {
        self.walker.restart();
        Ok(())
    }

    fn next(&mut self) -> Result<Option<Vec<i16>>, VideoError> {
        loop {
            let Some(c) = self
                .walker
                .next(&mut self.archive)
                .map_err(|e| error_io(Path::new("<avi>"), e))?
            else {
                return Ok(None);
            };
            // `01wb` = stream 1, "waveform bytes". Any `##wb` is accepted.
            if &c.id[2..4] != b"wb" || c.size == 0 {
                continue;
            }
            let mut raw = vec![0u8; c.size as usize];
            self.archive
                .seek(SeekFrom::Start(c.start))
                .map_err(|e| error_io(Path::new("<avi>"), e))?;
            if self.archive.read_exact(&mut raw).is_err() {
                return Ok(None);
            }
            return Ok(Some(pcm_to_i16(&raw, self.audio.bits)));
        }
    }
}

/// `pcm_u8` (0..255, unsigned) → `i16`; `pcm_s16le` → the `i16` itself.
fn pcm_to_i16(raw: &[u8], bits: u16) -> Vec<i16> {
    match bits {
        8 => raw.iter().map(|&b| ((b as i16) - 128) << 8).collect(),
        _ => raw
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]))
            .collect(),
    }
}

/// The audio of a non-PCM codec, delivered by FFmpeg in `s16le`.
pub struct FfmpegReaderAudio {
    child: Child,
    output: ChildStdout,
    error: Arc<Mutex<String>>,
    drain: Option<JoinHandle<()>>,
    audio: InfoAudio,
    exe: PathBuf,
    path: PathBuf,
    closed: bool,
    end: bool,
}

impl FfmpegReaderAudio {
    fn open(
        ffmpeg: &Ffmpeg,
        path: &Path,
        audio: &InfoAudio,
    ) -> Result<FfmpegReaderAudio, VideoError> {
        Self::throw(ffmpeg, path, audio)
    }

    fn throw(
        ffmpeg: &Ffmpeg,
        path: &Path,
        audio: &InfoAudio,
    ) -> Result<FfmpegReaderAudio, VideoError> {
        let mut cmd = ffmpeg_command(ffmpeg.path());
        cmd.arg("-nostdin")
            .arg("-hide_banner")
            .arg("-v")
            .arg("error")
            .arg("-i")
            .arg(path)
            .arg("-map")
            .arg("0:a:0")
            .arg("-vn")
            .arg("-f")
            .arg("s16le");
        if audio.channels > 0 {
            cmd.arg("-ac").arg(audio.channels.to_string());
        }
        if audio.rate > 0 {
            cmd.arg("-ar").arg(audio.rate.to_string());
        }
        let mut child = cmd
            .arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| error_io(ffmpeg.path(), e))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| VideoError::FfmpegFailed {
                code: None,
                stderr: "could not read the stdout of FFmpeg (audio)".to_string(),
            })?;
        let error = Arc::new(Mutex::new(String::new()));
        let drain = child.stderr.take().map(|mut e| {
            let destination = Arc::clone(&error);
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = e.read_to_string(&mut text);
                if let Ok(mut g) = destination.lock() {
                    g.push_str(&text);
                }
            })
        });
        Ok(FfmpegReaderAudio {
            child,
            output,
            error,
            drain,
            audio: audio.clone(),
            exe: ffmpeg.path().to_path_buf(),
            path: path.to_path_buf(),
            closed: false,
            end: false,
        })
    }

    fn next(&mut self) -> Result<Option<Vec<i16>>, VideoError> {
        if self.end {
            return Ok(None);
        }
        let mut buf = vec![0u8; AUDIO_FFMPEG_BLOCK];
        let mut read = 0usize;
        while read < buf.len() {
            match self.output.read(&mut buf[read..]) {
                Ok(0) => break,
                Ok(n) => read += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    return Err(VideoError::Io {
                        path: Path::new("<ffmpeg stdout>").to_path_buf(),
                        source: e,
                    })
                }
            }
        }
        if read == 0 {
            self.end = true;
            self.close()?;
            return Ok(None);
        }
        buf.truncate(read);
        Ok(Some(pcm_to_i16(&buf, 16)))
    }

    fn restart(&mut self) -> Result<(), VideoError> {
        self.close_without_error();
        *self = Self::throw(
            &Ffmpeg {
                path: self.exe.clone(),
            },
            &self.path.clone(),
            &self.audio.clone(),
        )?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), VideoError> {
        self.closed = true;
        let status = self.child.wait();
        if let Some(h) = self.drain.take() {
            let _ = h.join();
        }
        let text = self.error.lock().map(|g| g.clone()).unwrap_or_default();
        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(VideoError::FfmpegFailed {
                code: s.code(),
                stderr: truncate(&text),
            }),
            Err(e) => Err(VideoError::Io {
                path: Path::new("<ffmpeg>").to_path_buf(),
                source: e,
            }),
        }
    }

    fn close_without_error(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(h) = self.drain.take() {
            let _ = h.join();
        }
        self.closed = true;
    }
}

impl Drop for FfmpegReaderAudio {
    fn drop(&mut self) {
        if !self.closed {
            self.close_without_error();
        }
    }
}

/// The result of `extract_audio`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSummary {
    /// Samples per channel written.
    pub samples_per_channel: u64,
    /// Samples per second.
    pub rate: u32,
    /// Channels.
    pub channels: u16,
    /// Where it came from (PCM of the AVI or FFmpeg).
    pub origin: String,
}

/// Extracts all the audio of a `.avi` to a `.wav` (16-bit PCM).
pub fn extract_audio(path: &Path, destination: &Path) -> Result<AudioSummary, VideoError> {
    let info = InfoAvi::open(path)?;
    if info.audio.is_none() {
        return Err(VideoError::WithoutAudioFlow);
    }
    let ffmpeg = search_ffmpeg();
    let mut source = AudioSource::open(path, &info, ffmpeg.as_ref())?
        .ok_or(VideoError::WithoutAudioFlow)?;
    let rate = source.rate();
    let channels = source.channels();
    let origin = source.description();

    let mut f = File::create(destination).map_err(|e| error_io(destination, e))?;
    f.write_all(&[0u8; 44]).map_err(|e| error_io(destination, e))?;
    let mut samples: u64 = 0;
    while let Some(block) = source.next()? {
        let mut bytes = Vec::with_capacity(block.len() * 2);
        for s in &block {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        f.write_all(&bytes).map_err(|e| error_io(destination, e))?;
        samples += block.len() as u64;
    }
    f.seek(SeekFrom::Start(0))
        .map_err(|e| error_io(destination, e))?;
    let header = wav_header(rate, channels, samples as u32 * 2);
    f.write_all(&header).map_err(|e| error_io(destination, e))?;
    f.flush().map_err(|e| error_io(destination, e))?;

    let by_channel = if channels == 0 {
        0
    } else {
        samples / channels as u64
    };
    Ok(AudioSummary {
        samples_per_channel: by_channel,
        rate,
        channels,
        origin,
    })
}

fn wav_header(rate: u32, channels: u16, data_bytes: u32) -> [u8; 44] {
    let channels = channels.max(1) as u32;
    let block = channels * 2;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&(channels as u16).to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * block).to_le_bytes());
    h[32..34].copy_from_slice(&(block as u16).to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

//
// PNG (without dependencies), for the example
//

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for block in data.chunks(5552) {
        for &x in block {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn chunk_png(output: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    output.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let mut with_kind = Vec::with_capacity(4 + body.len());
    with_kind.extend_from_slice(kind);
    with_kind.extend_from_slice(body);
    output.extend_from_slice(&with_kind);
    output.extend_from_slice(&crc32(&with_kind).to_be_bytes());
}

/// Writes an uncompressed RGBA8 PNG (stored deflate blocks), by hand because `lm24-data` has no
/// dependencies.
pub fn write_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), VideoError> {
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(VideoError::InvalidDimensions { width, height });
    }
    let mut raw = Vec::with_capacity(height as usize * (1 + width as usize * 4));
    for y in 0..height as usize {
        raw.push(0);
        let i = y * width as usize * 4;
        raw.extend_from_slice(&rgba[i..i + width as usize * 4]);
    }

    let mut zlib = Vec::with_capacity(raw.len() + raw.len() / 65535 * 5 + 16);
    zlib.extend_from_slice(&[0x78, 0x01]);
    if raw.is_empty() {
        zlib.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
    } else {
        let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
        for (i, block) in blocks.iter().enumerate() {
            zlib.push(if i + 1 == blocks.len() { 1 } else { 0 });
            let n = block.len() as u16;
            zlib.extend_from_slice(&n.to_le_bytes());
            zlib.extend_from_slice(&(!n).to_le_bytes());
            zlib.extend_from_slice(block);
        }
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut output = Vec::new();
    output.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk_png(&mut output, b"IHDR", &ihdr);
    chunk_png(&mut output, b"IDAT", &zlib);
    chunk_png(&mut output, b"IEND", &[]);
    fs::write(path, output).map_err(|e| error_io(path, e))
}
