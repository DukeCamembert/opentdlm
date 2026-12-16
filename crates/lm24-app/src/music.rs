//! The race music (the CD TRACK and CD MODE of the pause menu): the player and the connection to
//! the app. The rules are those of the original, in `lm24_engine::cd_music`; here it is only
//! played.
//!
//! - The audio CD (like the original): the Windows MCI device `cdaudio`, with the same requests as
//!   `sound.dll` and the volume through `auxSetVolume`.
//! - A folder of sound files (improvement).
//! - The media app open in Windows (improvement, [`crate::app_music`]).

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use bevy::prelude::Resource;
use lm24_engine::audio::{Format, Output};
use lm24_engine::frontend::MusicOrigin;
use lm24_engine::cd_music::{self as cd, StripEnd, CdReader, CdMode, CrtRand, Stretch};

/// The music state that lasts the session (globals of `lemans.exe`), such as the mode
/// `DAT_004b0768`.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default)]
pub struct MusicState {
    pub mode: CdMode,
    pub strip_4b0700: u32,
    pub total_4b076c: u32,
    /// The title of the song, with the *Media App* source (improvement): it takes the place of the
    /// number in CD TRACK.
    pub title: Option<String>,
}

impl MusicState {
    /// The text of the CD TRACK item (`"%s %d"` with the label in the language).
    pub fn strip_text(&self, language: u8) -> String {
        let label = crate::translations::translate_from_race(cd::STRIP_EN_LABEL, language);
        match &self.title {
            Some(t) => format!("{label}{t}"),
            None => cd::strip_text(&label, self.strip_4b0700),
        }
    }

    /// The text of the CD MODE item (`"%s"`, the name of the mode in the language).
    pub fn mode_text(&self, language: u8) -> String {
        crate::translations::translate_from_race(self.mode.text_en(), language)
    }
}

/// What the pause menu asks of the music (the routines of the audio page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicRequest {
    /// `DoUserPauseMenu` when opening (`0x472105..0x472110`): reads again the total and the track
    /// playing. With *Pause Music* the music also pauses.
    OpenPause,
    /// Back to the race (*Pause Music* improvement): the music goes on from where it was.
    ClosePause,
    /// The arrows of CD TRACK (`0x472be0` ←, `0x472c50` →).
    Strip { go_up: bool },
    /// The arrows of CD MODE (`0x4729e0` ←, `0x472ae0` →).
    Mode { go_up: bool },
    /// The MUSIC VOLUME bar (0..100; `0x4728f0`/`0x472960`).
    Volume(u32),
}

/// A music player (the Windows CD, the folder or the media app).
pub trait Reader: Send + Sync {
    /// The numbers of the audio tracks (what `cd_NumTracks` counts).
    fn strips(&self) -> Vec<u32>;
    /// Plays the stretch (the `MCI_PLAY` of `cd_Play`). `false` if the player refused.
    fn play(&mut self, t: Stretch) -> bool;
    /// The number of the track where the player is (the `MCI_STATUS_CURRENT_TRACK` of
    /// `cd_CurrTrack`).
    fn playing_strip(&self) -> u32;
    /// `true` once when the stretch ended by itself (the `MM_MCINOTIFY` with success).
    fn finished(&mut self) -> bool;
    /// O `cd_SetVolume(v)`.
    fn volume(&mut self, v: f32);
    /// Feeds sound to the output (only the folder needs it).
    fn pump(&mut self) {}
    /// Pauses the sound (*Pause Music* improvement), remembering where it was.
    fn pause(&mut self) {}
    /// Goes on from where [`Reader::pause`] stopped.
    fn continue_(&mut self) {}
    /// The start of the race, for a player without numbered tracks (the media app).
    fn start(&mut self) {}
    /// CD TRACK on a player without numbered tracks: the next or the previous one. `false` = it has
    /// tracks, and the original's rules apply.
    fn skip(&mut self, _go_up: bool) -> bool {
        false
    }
    /// The chosen CD MODE, for a player that applies it itself.
    fn change_mode(&mut self, _mode: CdMode) {}
    /// The CD MODE the player is in, if the player decides it.
    fn mode(&self) -> Option<CdMode> {
        None
    }
    /// The title of the song, if the player knows it.
    fn title(&self) -> Option<String> {
        None
    }
    /// For the log.
    fn name(&self) -> String;
}

/// The music of this race: the CD state of `sound.dll` and the player (`None` = no CD open).
#[derive(Resource)]
pub struct RaceMusic {
    pub cd: CdReader,
    reader: Option<Box<dyn Reader>>,
    /// The *Pause Music* improvement (screen 2): the pause menu pauses the music.
    pub music_pause: bool,
    /// The music is paused by the pause menu.
    in_pause: bool,
}

impl RaceMusic {
    /// `DLLOpen` (`0x10002750`): `cd_init` only with the sound open (`DAT_1001f024`), `srand(time)`
    /// and the first track.
    pub fn open(
        origin: MusicOrigin,
        cd_reader: Option<&str>,
        device: Option<&str>,
        volume: f32,
        sound_on: bool,
    ) -> Self {
        let reader: Option<Box<dyn Reader>> = if !sound_on {
            None
        } else {
            match origin {
                MusicOrigin::AudioCd => open_cd(cd_reader),
                MusicOrigin::Folder => {
                    let folder = lm24_core::game_dir::music_dir();
                    folder.map(|p| Box::new(FolderReader::open(&p, device)) as Box<dyn Reader>)
                }
                MusicOrigin::MultimediaApp => crate::app_music::open(),
            }
        };
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as u32);
        let m = Self::with_reader(reader, volume, seed);
        println!(
            "music: {:?} — {} | {} tracks | playing {}",
            origin,
            m.reader.as_ref().map_or("no player".to_string(), |l| l.name()),
            m.cd.total(),
            m.cd.last
        );
        m
    }

    /// `DLLOpen` with a given player (the tests).
    pub fn with_reader(reader: Option<Box<dyn Reader>>, volume: f32, seed: u32) -> Self {
        let strips = reader.as_ref().map_or_else(Vec::new, |l| l.strips());
        let mut m = RaceMusic {
            cd: CdReader::new(strips),
            reader,
            music_pause: false,
            in_pause: false,
        };
        let mut rand = CrtRand::seeded(seed);
        if let Some(f) = cd::initial_strip(m.cd.total(), &mut rand) {
            m.play(f);
        }
        if let Some(l) = m.reader.as_mut() {
            l.start();
            l.volume(volume);
        }
        m
    }

    /// O `cd_Play(i)`.
    fn play(&mut self, i: u32) {
        if let Some(t) = self.cd.play(i) {
            if let Some(l) = self.reader.as_mut() {
                if !l.play(t) {
                    println!("music: the player refused track {i} ({t:?})");
                } else if self.in_pause {
                    // CD TRACK in the pause: the new track waits for the return to the race.
                    l.pause();
                }
            }
        }
    }

    /// A request of the pause menu.
    pub fn request(&mut self, p: MusicRequest, state: &mut MusicState) {
        match p {
            MusicRequest::OpenPause => {
                state.total_4b076c = self.cd.total();
                state.strip_4b0700 = match self.reader.as_ref() {
                    Some(l) if self.cd.total() > 0 => self.cd.current_strip(l.playing_strip()),
                    _ => 0,
                };
                if let Some(m) = self.reader.as_ref().and_then(|l| l.mode()) {
                    state.mode = m;
                }
                if self.music_pause && !self.in_pause {
                    if let Some(l) = self.reader.as_mut() {
                        l.pause();
                        self.in_pause = true;
                    }
                }
            }
            MusicRequest::ClosePause => {
                if self.in_pause {
                    if let Some(l) = self.reader.as_mut() {
                        l.continue_();
                    }
                    self.in_pause = false;
                }
            }
            MusicRequest::Strip { go_up } => {
                if self.reader.as_mut().is_some_and(|l| l.skip(go_up)) {
                    return;
                }
                let f = if go_up {
                    cd::right_strip(state.strip_4b0700, state.total_4b076c)
                } else {
                    cd::left_strip(state.strip_4b0700)
                };
                state.strip_4b0700 = f;
                self.play(f);
            }
            MusicRequest::Mode { go_up } => {
                state.mode = if go_up {
                    state.mode.right()
                } else {
                    state.mode.left()
                };
                if let Some(l) = self.reader.as_mut() {
                    l.change_mode(state.mode);
                }
            }
            MusicRequest::Volume(v) => {
                if let Some(l) = self.reader.as_mut() {
                    l.volume(cd::pause_volume(v));
                }
            }
        }
    }

    /// One update: feeds sound to the output and handles the end of the track. `in_race` is
    /// `DAT_006c9fd0 == 3`; outside it the notice is lost.
    pub fn run_step(
        &mut self,
        state: &mut MusicState,
        in_race: bool,
        rand_module: &mut dyn FnMut(u32) -> u32,
    ) {
        let Some(l) = self.reader.as_mut() else {
            state.title = None;
            return;
        };
        l.pump();
        let title = l.title();
        if state.title != title {
            state.title = title;
        }
        if !l.finished() || !in_race {
            return;
        }
        let total = state.total_4b076c;
        match cd::strip_end(state.mode, &mut state.strip_4b0700, total, rand_module) {
            StripEnd::Restart => {
                if let Some(t) = self.cd.restart() {
                    if let Some(l) = self.reader.as_mut() {
                        l.play(t);
                    }
                }
            }
            StripEnd::Play(f) => self.play(f),
        }
    }
}

// =============================================================================================
// O CD do Windows (MCI)
// =============================================================================================

#[cfg(windows)]
fn open_cd(preferred: Option<&str>) -> Option<Box<dyn Reader>> {
    MciReader::open(preferred).map(|l| Box::new(l) as Box<dyn Reader>)
}

#[cfg(not(windows))]
fn open_cd(_preferred: Option<&str>) -> Option<Box<dyn Reader>> {
    None
}

/// The drives `A:`..`Z:` with at least one audio track (the *CD Drive* line of screen 2,
/// improvement).
#[cfg(windows)]
pub fn readers_with_audio_strips() -> Vec<String> {
    const PROBE: &str = "lm24probe";
    ('A'..='Z')
        .map(|l| format!("{l}:"))
        .filter(|d| {
            if mci(&format!("open {d} type cdaudio alias {PROBE} shareable wait")).is_err() {
                return false;
            }
            let n: u32 = mci(&format!("status {PROBE} number of tracks wait"))
                .ok()
                .and_then(|r| r.parse().ok())
                .unwrap_or(0);
            let has = (1..=n).any(|i| audio_strip(PROBE, i));
            let _ = mci(&format!("close {PROBE} wait"));
            has
        })
        .collect()
}

#[cfg(not(windows))]
pub fn readers_with_audio_strips() -> Vec<String> {
    Vec::new()
}

/// A text request to the MCI; `Ok` has the answer.
#[cfg(windows)]
fn mci(controller: &str) -> Result<String, u32> {
    use windows_sys::Win32::Media::Multimedia::mciSendStringW;
    let w: Vec<u16> = controller.encode_utf16().chain(Some(0)).collect();
    let mut response = [0u16; 128];
    // SAFETY: the command ends in 0 and the buffer has the given size.
    let r = unsafe {
        mciSendStringW(
            w.as_ptr(),
            response.as_mut_ptr(),
            response.len() as u32,
            std::ptr::null_mut(),
        )
    };
    if r != 0 {
        return Err(r);
    }
    let end = response.iter().position(|&c| c == 0).unwrap_or(response.len());
    Ok(String::from_utf16_lossy(&response[..end]).trim().to_string())
}

/// An `MCI_STATUS` by number (`mciSendCommand`), for the answers that the text request gives in the
/// Windows language.
#[cfg(windows)]
fn mci_state(alias: &str, item: u32, strip: u32) -> Option<usize> {
    use windows_sys::Win32::Media::Multimedia::{
        mciGetDeviceIDW, mciSendCommandW, MCI_STATUS, MCI_STATUS_ITEM, MCI_STATUS_PARMS,
        MCI_TRACK, MCI_WAIT,
    };
    let w: Vec<u16> = alias.encode_utf16().chain(Some(0)).collect();
    let mut p = MCI_STATUS_PARMS {
        dwCallback: 0,
        dwReturn: 0,
        dwItem: item,
        dwTrack: strip,
    };
    let flags = (MCI_STATUS_ITEM | MCI_WAIT | if strip > 0 { MCI_TRACK } else { 0 }) as usize;
    // SAFETY: the name ends in 0; the structure lives during the call (`MCI_WAIT`).
    let r = unsafe {
        let id = mciGetDeviceIDW(w.as_ptr());
        if id == 0 {
            return None;
        }
        mciSendCommandW(id, MCI_STATUS, flags, &mut p as *mut _ as usize)
    };
    (r == 0).then_some(p.dwReturn)
}

/// Is track `i` audio (`MCI_CDA_STATUS_TYPE_TRACK` = `MCI_CDA_TRACK_AUDIO`)?
#[cfg(windows)]
fn audio_strip(alias: &str, i: u32) -> bool {
    use windows_sys::Win32::Media::Multimedia::{MCI_CDA_STATUS_TYPE_TRACK, MCI_CDA_TRACK_AUDIO};
    mci_state(alias, MCI_CDA_STATUS_TYPE_TRACK as u32, i) == Some(MCI_CDA_TRACK_AUDIO as usize)
}

/// The Windows CD, with the requests of `sound.dll`.
#[cfg(windows)]
pub struct MciReader {
    strips: Vec<u32>,
    /// `DAT_1001f0f4`: the last auxiliary device with the technology `AUXCAPS_CDAUDIO` (0 if none).
    aux: u32,
    playing: bool,
    /// The end of the last stretch (the `to` of `play`), to go on after the pause.
    until: Option<u32>,
}

#[cfg(windows)]
const ALIAS: &str = "lm24cd";

/// The first candidate whose drive opens (`Some`) with at least one audio track.
pub fn choose_reader<T>(
    candidate: impl IntoIterator<Item = T>,
    mut strips_of: impl FnMut(&T) -> Option<usize>,
) -> Option<T> {
    candidate
        .into_iter()
        .find(|c| strips_of(c).is_some_and(|n| n > 0))
}

#[cfg(windows)]
impl MciReader {
    /// Improvement (the original only opens the default `cdaudio`, the first Windows drive): uses
    /// the chosen drive, or the first one with an audio CD.
    pub fn open(preferred: Option<&str>) -> Option<Self> {
        let candidate = preferred
            .map(|d| format!("{d} type cdaudio"))
            .into_iter()
            .chain(std::iter::once("cdaudio".to_string()))
            .chain(('A'..='Z').map(|l| format!("{l}: type cdaudio")));
        let mut first_open = false;
        let chosen = choose_reader(candidate, |c| {
            let l = Self::open_in(c)?;
            first_open = true;
            Some(l.strips.len())
        });
        match chosen {
            Some(c) => {
                let l = Self::open_in(&c)?;
                println!("music: CD drive '{c}' with {} audio tracks", l.strips.len());
                Some(l)
            }
            None if first_open => {
                println!("music: no CD drive has audio tracks");
                Self::open_in("cdaudio")
            }
            None => None,
        }
    }

    /// `cd_init`: `MCI_OPEN` `cdaudio` shared, `MCI_SET` the time in TMSF, and the auxiliary
    /// devices.
    fn open_in(element: &str) -> Option<Self> {
        use windows_sys::Win32::Media::Audio::{
            auxGetDevCapsW, auxGetNumDevs, AUXCAPSW, AUXCAPS_CDAUDIO,
        };
        if let Err(e) = mci(&format!("open {element} alias {ALIAS} shareable wait")) {
            if element == "cdaudio" {
                println!("music: the CD drive did not open (MCI {e})");
            }
            return None;
        }
        if let Err(e) = mci(&format!("set {ALIAS} time format tmsf wait")) {
            println!("music: the CD drive did not accept the TMSF time (MCI {e})");
            let _ = mci(&format!("close {ALIAS} wait"));
            return None;
        }
        let mut aux = 0;
        // SAFETY: the structure has the size passed.
        unsafe {
            for i in 0..auxGetNumDevs() {
                let mut caps = AUXCAPSW::default();
                if auxGetDevCapsW(i as usize, &mut caps, std::mem::size_of::<AUXCAPSW>() as u32)
                    == 0
                    && u32::from(caps.wTechnology) == AUXCAPS_CDAUDIO
                {
                    aux = i;
                }
            }
        }
        let n: u32 = mci(&format!("status {ALIAS} number of tracks wait"))
            .ok()
            .and_then(|r| r.parse().ok())
            .unwrap_or(0);
        let strips = (1..=n)
            .filter(|&i| audio_strip(ALIAS, i))
            .collect();
        Some(MciReader {
            strips,
            aux,
            playing: false,
            until: None,
        })
    }
}

#[cfg(windows)]
impl Reader for MciReader {
    fn strips(&self) -> Vec<u32> {
        self.strips.clone()
    }
    fn play(&mut self, t: Stretch) -> bool {
        let controller = match t.until {
            Some(a) => format!("play {ALIAS} from {} to {a}", t.from),
            None => format!("play {ALIAS} from {}", t.from),
        };
        let ok = mci(&controller).is_ok();
        self.playing = ok;
        self.until = t.until;
        ok
    }
    fn pause(&mut self) {
        let _ = mci(&format!("pause {ALIAS} wait"));
    }
    fn continue_(&mut self) {
        // `cdaudio` goes on with a `play` without `from` (from the current position), up to the
        // same end.
        let controller = match self.until {
            Some(a) => format!("play {ALIAS} to {a}"),
            None => format!("play {ALIAS}"),
        };
        let _ = mci(&controller);
    }
    fn playing_strip(&self) -> u32 {
        mci(&format!("status {ALIAS} current track wait"))
            .ok()
            .and_then(|r| r.parse().ok())
            .unwrap_or(0)
    }
    fn finished(&mut self) -> bool {
        if !self.playing {
            return false;
        }
        use windows_sys::Win32::Media::Multimedia::{MCI_MODE_STOP, MCI_STATUS_MODE};
        // By number: the mode text may come in the Windows language (see `mci_state`).
        match mci_state(ALIAS, MCI_STATUS_MODE as u32, 0) {
            Some(m) if m == MCI_MODE_STOP as usize => {
                self.playing = false;
                true
            }
            Some(_) => false,
            None => {
                self.playing = false;
                false
            }
        }
    }
    fn volume(&mut self, v: f32) {
        use windows_sys::Win32::Media::Audio::auxSetVolume;
        // SAFETY: only values.
        unsafe {
            auxSetVolume(self.aux, cd::aux_word(v));
        }
    }
    fn name(&self) -> String {
        format!("Windows CD drive (aux {})", self.aux)
    }
}

#[cfg(windows)]
impl Drop for MciReader {
    /// The `cd_exit` of `DLLClose` (`cd_stop` and close).
    fn drop(&mut self) {
        let _ = mci(&format!("stop {ALIAS} wait"));
        let _ = mci(&format!("close {ALIAS} wait"));
    }
}


/// The extensions that the folder plays.
pub const EXTENSIONS: [&str; 4] = ["wav", "ogg", "mp3", "flac"];

/// The music files of the folder, in name order (ignoring case).
pub fn folder_files(folder: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        })
        .collect();
    v.sort_by_key(|p| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    v
}

/// The folder as a music CD: file `k` is track `k` (1..n).
pub struct FolderReader {
    files: Vec<PathBuf>,
    device: Option<String>,
    output: Option<lm24_audio_cpal::CpalOutput>,
    font: Option<Box<dyn Decoder>>,
    converter: Option<Converter>,
    gain: f32,
    current: u32,
    playing: bool,
}

impl FolderReader {
    /// Lists the folder (and creates it if missing, so that the player knows where to put the
    /// files).
    pub fn open(folder: &Path, device: Option<&str>) -> Self {
        if !folder.exists() {
            match std::fs::create_dir_all(folder) {
                Ok(()) => println!("music: created the folder {}", folder.display()),
                Err(e) => println!("music: could not create the folder {}: {e}", folder.display()),
            }
        }
        FolderReader {
            files: folder_files(folder),
            device: device.map(str::to_string),
            output: None,
            font: None,
            converter: None,
            gain: 1.0,
            current: 0,
            playing: false,
        }
    }

    /// The music output, on the chosen card (like `Sound`: the original's format and then that of
    /// the CD).
    fn output(&mut self) -> Option<&mut lm24_audio_cpal::CpalOutput> {
        if self.output.is_none() {
            for f in [Format::FROM_ORIGINAL, Format::CD] {
                if let Ok(s) = lm24_audio_cpal::CpalOutput::open_node(self.device.as_deref(), f)
                    .or_else(|_| lm24_audio_cpal::CpalOutput::open_node(None, f))
                {
                    self.output = Some(s);
                    break;
                }
            }
        }
        self.output.as_mut()
    }
}

impl Reader for FolderReader {
    fn strips(&self) -> Vec<u32> {
        (1..=self.files.len() as u32).collect()
    }
    fn play(&mut self, t: Stretch) -> bool {
        let Some(path) = (t.from as usize)
            .checked_sub(1)
            .and_then(|i| self.files.get(i))
            .cloned()
        else {
            return false;
        };
        let Some(format) = self.output().map(|s| s.format()) else {
            return false;
        };
        match open_decoder(&path) {
            Ok(d) => {
                self.converter = Some(Converter::new(d.rate(), d.channels(), format));
                self.font = Some(d);
                self.current = t.from;
                self.playing = true;
                println!("music: track {} = {}", t.from, path.display());
                true
            }
            Err(e) => {
                println!("music: could not read {}: {e}", path.display());
                false
            }
        }
    }
    fn playing_strip(&self) -> u32 {
        self.current
    }
    fn finished(&mut self) -> bool {
        let empty = self.output.as_ref().is_none_or(|s| s.pending() == 0);
        if self.playing && self.font.is_none() && empty {
            self.playing = false;
            return true;
        }
        false
    }
    fn volume(&mut self, v: f32) {
        self.gain = cd::gain(v);
    }
    fn pause(&mut self) {
        // The queue gets full and `pump` decodes no more until it moves.
        if let Some(s) = self.output.as_ref() {
            s.pause();
        }
    }
    fn continue_(&mut self) {
        if let Some(s) = self.output.as_ref() {
            s.continue_();
        }
    }
    fn pump(&mut self) {
        let gain = self.gain;
        let (Some(output), Some(conv)) = (self.output.as_mut(), self.converter.as_mut()) else {
            return;
        };
        let f = output.format();
        // A quarter of a second ahead.
        let target = (f.rate as usize * f.channels as usize) / 4;
        while self.font.is_some() && output.pending() < target {
            match self.font.as_mut().and_then(|d| d.read()) {
                Some(block) => {
                    conv.push(&block);
                    let samples = conv.take(gain);
                    output.write(&samples);
                }
                None => self.font = None,
            }
        }
    }
    fn name(&self) -> String {
        format!("folder ({} .wav/.ogg/.mp3/.flac files)", self.files.len())
    }
}


/// An open sound file: returns blocks of interleaved samples in `-1..1`.
pub trait Decoder: Send + Sync {
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// The next block; `None` at the end.
    fn read(&mut self) -> Option<Vec<f32>>;
}

fn open_decoder(path: &Path) -> Result<Box<dyn Decoder>, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let f = File::open(path).map_err(|e| e.to_string())?;
    match ext.as_str() {
        "wav" => Ok(Box::new(Wav::open(BufReader::new(f))?)),
        "ogg" => Ok(Box::new(Ogg::open(BufReader::new(f))?)),
        "mp3" | "flac" => Ok(Box::new(Symphonia::open(f, &ext)?)),
        _ => Err(format!("unknown extension {ext}")),
    }
}

/// WAV (RIFF): PCM of 8/16/24/32 bits or 32-bit floating point.
pub struct Wav<R: Read + Send + Sync> {
    r: R,
    floating: bool,
    bits: u16,
    channels: u16,
    rate: u32,
    remain: u64,
}

impl<R: Read + Seek + Send + Sync> Wav<R> {
    pub fn open(mut r: R) -> Result<Self, String> {
        let mut cab = [0u8; 12];
        r.read_exact(&mut cab).map_err(|e| e.to_string())?;
        if &cab[0..4] != b"RIFF" || &cab[8..12] != b"WAVE" {
            return Err("not a WAV (RIFF/WAVE)".into());
        }
        let mut fmt: Option<(u16, u16, u32, u16)> = None;
        loop {
            let mut ch = [0u8; 8];
            r.read_exact(&mut ch).map_err(|_| "WAV without data".to_string())?;
            let tam = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]) as u64;
            match &ch[0..4] {
                b"fmt " => {
                    let mut b = vec![0u8; tam as usize];
                    r.read_exact(&mut b).map_err(|e| e.to_string())?;
                    if b.len() < 16 {
                        return Err("short fmt".into());
                    }
                    let mut format = u16::from_le_bytes([b[0], b[1]]);
                    // WAVE_FORMAT_EXTENSIBLE: the subformat in the first 2 bytes of the GUID.
                    if format == 0xfffe && b.len() >= 26 {
                        format = u16::from_le_bytes([b[24], b[25]]);
                    }
                    let channels = u16::from_le_bytes([b[2], b[3]]);
                    let rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                    let bits = u16::from_le_bytes([b[14], b[15]]);
                    fmt = Some((format, channels, rate, bits));
                    if tam % 2 == 1 {
                        r.seek(SeekFrom::Current(1)).map_err(|e| e.to_string())?;
                    }
                }
                b"data" => {
                    let (format, channels, rate, bits) = fmt.ok_or("data before fmt")?;
                    let floating = match (format, bits) {
                        (1, 8 | 16 | 24 | 32) => false,
                        (3, 32) => true,
                        _ => return Err(format!("format {format}/{bits} bits not supported")),
                    };
                    if channels == 0 || rate == 0 {
                        return Err("WAV without channels or rate".into());
                    }
                    return Ok(Wav {
                        r,
                        floating,
                        bits,
                        channels,
                        rate,
                        remain: tam,
                    });
                }
                _ => {
                    r.seek(SeekFrom::Current((tam + tam % 2) as i64))
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
}

impl<R: Read + Seek + Send + Sync> Decoder for Wav<R> {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn read(&mut self) -> Option<Vec<f32>> {
        let width = (self.bits / 8) as usize;
        let board = width * self.channels as usize;
        let n = (4096 * board as u64).min(self.remain - self.remain % board as u64) as usize;
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n];
        let read = read_full(&mut self.r, &mut b);
        self.remain = self.remain.saturating_sub(n as u64);
        let b = &b[..read - read % width];
        if b.is_empty() {
            self.remain = 0;
            return None;
        }
        let v = b
            .chunks_exact(width)
            .map(|s| match (width, self.floating) {
                (1, _) => (f32::from(s[0]) - 128.0) / 128.0,
                (2, _) => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0,
                (3, _) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
                (4, true) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                (_, _) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
            })
            .collect();
        Some(v)
    }
}

fn read_full(r: &mut impl Read, b: &mut [u8]) -> usize {
    let mut n = 0;
    while n < b.len() {
        match r.read(&mut b[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}

/// **OGG Vorbis** (`lewton`).
pub struct Ogg(std::sync::Mutex<lewton::inside_ogg::OggStreamReader<BufReader<File>>>, u32, u16);

impl Ogg {
    fn open(r: BufReader<File>) -> Result<Self, String> {
        let o = lewton::inside_ogg::OggStreamReader::new(r).map_err(|e| e.to_string())?;
        let rate = o.ident_hdr.audio_sample_rate;
        let channels = u16::from(o.ident_hdr.audio_channels);
        Ok(Ogg(std::sync::Mutex::new(o), rate, channels))
    }
}

impl Decoder for Ogg {
    fn rate(&self) -> u32 {
        self.1
    }
    fn channels(&self) -> u16 {
        self.2
    }
    fn read(&mut self) -> Option<Vec<f32>> {
        let o = self.0.get_mut().ok()?;
        loop {
            match o.read_dec_packet_itl() {
                Ok(Some(p)) if p.is_empty() => continue,
                Ok(Some(p)) => return Some(p.iter().map(|&s| f32::from(s) / 32768.0).collect()),
                _ => return None,
            }
        }
    }
}

/// MP3 and FLAC (`symphonia`, only with these two formats). It opens by decoding the 1st block,
/// which gives the rate and the channels.
pub struct Symphonia {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    strip: u32,
    rate: u32,
    channels: u16,
    samples: Option<symphonia::core::audio::SampleBuffer<f32>>,
    pending: Option<Vec<f32>>,
}

impl Symphonia {
    pub fn open(f: File, extension: &str) -> Result<Self, String> {
        use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
        use symphonia::core::formats::FormatOptions;
        use symphonia::core::io::MediaSourceStream;
        use symphonia::core::meta::MetadataOptions;
        use symphonia::core::probe::Hint;
        let font = MediaSourceStream::new(Box::new(f), Default::default());
        let mut hint = Hint::new();
        hint.with_extension(extension);
        let probed = symphonia::default::get_probe()
            .format(&hint, font, &FormatOptions::default(), &MetadataOptions::default())
            .map_err(|e| e.to_string())?;
        let format = probed.format;
        let strip = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or("no audio track")?;
        let id = strip.id;
        let decoder = symphonia::default::get_codecs()
            .make(&strip.codec_params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;
        let mut s = Symphonia {
            format,
            decoder,
            strip: id,
            rate: 0,
            channels: 0,
            samples: None,
            pending: None,
        };
        let first = s.decode().ok_or("no audio")?;
        if s.rate == 0 || s.channels == 0 {
            return Err("no rate or channels".into());
        }
        s.pending = Some(first);
        Ok(s)
    }

    /// The next block (not empty) already interleaved; sets the rate and channels of the 1st one.
    fn decode(&mut self) -> Option<Vec<f32>> {
        use symphonia::core::errors::Error;
        loop {
            let package = self.format.next_packet().ok()?;
            if package.track_id() != self.strip {
                continue;
            }
            let block = match self.decoder.decode(&package) {
                Ok(b) => b,
                Err(Error::DecodeError(_)) => continue,
                Err(_) => return None,
            };
            if block.frames() == 0 {
                continue;
            }
            let espec = *block.spec();
            if self.rate == 0 {
                self.rate = espec.rate;
                self.channels = espec.channels.count() as u16;
            }
            let fit = self
                .samples
                .as_ref()
                .is_some_and(|a| a.capacity() >= block.capacity() * espec.channels.count());
            if !fit {
                self.samples = Some(symphonia::core::audio::SampleBuffer::new(
                    block.capacity() as u64,
                    espec,
                ));
            }
            let a = self.samples.as_mut()?;
            a.copy_interleaved_ref(block);
            return Some(a.samples().to_vec());
        }
    }
}

impl Decoder for Symphonia {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn read(&mut self) -> Option<Vec<f32>> {
        self.pending.take().or_else(|| self.decode())
    }
}

/// The conversion for the card: the channels (mono → both; more than two → the first two) and the
/// rate (interpolation).
pub struct Converter {
    channels_of: u16,
    this_step: f64,
    channels_to: u16,
    boards: Vec<[f32; 2]>,
    pos: f64,
}

impl Converter {
    pub fn new(rate_of: u32, channels_of: u16, to: Format) -> Self {
        Converter {
            channels_of: channels_of.max(1),
            this_step: f64::from(rate_of.max(1)) / f64::from(to.rate.max(1)),
            channels_to: to.channels.max(1),
            boards: Vec::new(),
            pos: 0.0,
        }
    }

    pub fn push(&mut self, interlaced: &[f32]) {
        for q in interlaced.chunks_exact(self.channels_of as usize) {
            let e = q[0];
            let d = if q.len() > 1 { q[1] } else { q[0] };
            self.boards.push([e, d]);
        }
    }

    pub fn take(&mut self, gain: f32) -> Vec<i16> {
        let sample = |v: f32| ((v * gain).clamp(-1.0, 1.0) * 32767.0) as i16;
        let mut out = Vec::new();
        while self.pos + 1.0 < self.boards.len() as f64 {
            let i = self.pos as usize;
            let t = (self.pos - i as f64) as f32;
            let (a, b) = (self.boards[i], self.boards[i + 1]);
            let e = a[0] + (b[0] - a[0]) * t;
            let d = a[1] + (b[1] - a[1]) * t;
            if self.channels_to == 1 {
                out.push(sample((e + d) * 0.5));
            } else {
                out.push(sample(e));
                out.push(sample(d));
                out.extend(std::iter::repeat_n(0, self.channels_to as usize - 2));
            }
            self.pos += self.this_step;
        }
        let used = (self.pos as usize).min(self.boards.len());
        self.boards.drain(..used);
        self.pos -= used as f64;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct False(Arc<Mutex<(Vec<Stretch>, Vec<f32>, bool, u32)>>, u32);

    impl Reader for False {
        fn strips(&self) -> Vec<u32> {
            (1..=self.1).collect()
        }
        fn play(&mut self, t: Stretch) -> bool {
            let mut g = self.0.lock().unwrap();
            g.0.push(t);
            g.3 = t.from;
            true
        }
        fn playing_strip(&self) -> u32 {
            self.0.lock().unwrap().3
        }
        fn finished(&mut self) -> bool {
            std::mem::take(&mut self.0.lock().unwrap().2)
        }
        fn volume(&mut self, v: f32) {
            self.0.lock().unwrap().1.push(v);
        }
        fn name(&self) -> String {
            "fake".into()
        }
    }

    fn played(f: &False) -> Vec<u32> {
        f.0.lock().unwrap().0.iter().map(|t| t.from).collect()
    }

    #[test]
    fn dll_open_plays_rand_strip_and_puts_volume() {
        let f = False(Default::default(), 10);
        let _m = RaceMusic::with_reader(Some(Box::new(f.clone())), 0.5, 1);
        assert_eq!(played(&f), [41 % 10 + 1]);
        assert_eq!(f.0.lock().unwrap().1, [0.5]);
        let empty = False(Default::default(), 0);
        let _m = RaceMusic::with_reader(Some(Box::new(empty.clone())), 0.5, 1);
        assert!(played(&empty).is_empty());
    }

    #[derive(Clone, Default)]
    struct Record(Arc<Mutex<Vec<String>>>);

    impl Reader for Record {
        fn strips(&self) -> Vec<u32> {
            vec![1, 2, 3]
        }
        fn play(&mut self, t: Stretch) -> bool {
            self.0.lock().unwrap().push(format!("play {}", t.from));
            true
        }
        fn playing_strip(&self) -> u32 {
            1
        }
        fn finished(&mut self) -> bool {
            false
        }
        fn volume(&mut self, _: f32) {}
        fn pause(&mut self) {
            self.0.lock().unwrap().push("pause".into());
        }
        fn continue_(&mut self) {
            self.0.lock().unwrap().push("resume".into());
        }
        fn name(&self) -> String {
            "log".into()
        }
    }

    #[test]
    fn music_pause_pause_to_open_and_continues_to_return() {
        let r = Record::default();
        let mut m = RaceMusic::with_reader(Some(Box::new(r.clone())), 1.0, 1);
        m.music_pause = true;
        let mut e = MusicState::default();
        r.0.lock().unwrap().clear();
        m.request(MusicRequest::OpenPause, &mut e);
        m.request(MusicRequest::Strip { go_up: true }, &mut e);
        m.request(MusicRequest::ClosePause, &mut e);
        m.request(MusicRequest::ClosePause, &mut e);
        assert_eq!(
            *r.0.lock().unwrap(),
            ["pause", "play 2", "pause", "resume"]
        );
        let r = Record::default();
        let mut m = RaceMusic::with_reader(Some(Box::new(r.clone())), 1.0, 1);
        r.0.lock().unwrap().clear();
        m.request(MusicRequest::OpenPause, &mut e);
        m.request(MusicRequest::ClosePause, &mut e);
        assert!(r.0.lock().unwrap().is_empty());
    }

    #[test]
    fn pause_total_rele_and_strip_and_arrows_play() {
        let f = False(Default::default(), 4);
        let mut m = RaceMusic::with_reader(Some(Box::new(f.clone())), 1.0, 1);
        let mut e = MusicState::default();
        m.request(MusicRequest::OpenPause, &mut e);
        assert_eq!((e.total_4b076c, e.strip_4b0700), (4, 41 % 4 + 1));
        m.request(MusicRequest::Strip { go_up: true }, &mut e);
        assert_eq!(e.strip_4b0700, 3);
        assert_eq!(played(&f), [2, 3]);
        m.request(MusicRequest::Mode { go_up: true }, &mut e);
        assert_eq!(e.mode, CdMode::RepeatStrip, "2 → 0");
        m.request(MusicRequest::Volume(40), &mut e);
        assert_eq!(f.0.lock().unwrap().1, [1.0, 0.4]);
    }

    #[test]
    fn strip_end_only_count_in_race() {
        let f = False(Default::default(), 4);
        let mut m = RaceMusic::with_reader(Some(Box::new(f.clone())), 1.0, 1);
        let mut e = MusicState {
            mode: CdMode::RepeatCd,
            strip_4b0700: 4,
            total_4b076c: 4,
            title: None,
        };
        f.0.lock().unwrap().2 = true;
        m.run_step(&mut e, false, &mut |_| unreachable!());
        assert_eq!(played(&f), [2], "outside the race the notice is lost");
        f.0.lock().unwrap().2 = true;
        m.run_step(&mut e, true, &mut |_| unreachable!());
        assert_eq!((played(&f), e.strip_4b0700), (vec![2, 1], 1));
        let mut e = MusicState::default();
        f.0.lock().unwrap().2 = true;
        m.run_step(&mut e, true, &mut |n| n);
        assert_eq!(played(&f).last(), Some(&1));
    }

    #[test]
    fn the_16_bit_wav_reads_if_and_conversion_duplicates_mono() {
        let mut b = Vec::new();
        let data: [i16; 4] = [0, 16384, -16384, 32767];
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36u32 + 8).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes()); // PCM
        b.extend_from_slice(&1u16.to_le_bytes()); // mono
        b.extend_from_slice(&22050u32.to_le_bytes());
        b.extend_from_slice(&44100u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&8u32.to_le_bytes());
        for s in data {
            b.extend_from_slice(&s.to_le_bytes());
        }
        let mut w = Wav::open(std::io::Cursor::new(b)).expect("wav");
        assert_eq!((w.rate(), w.channels()), (22050, 1));
        let v = w.read().unwrap();
        assert_eq!(v, [0.0, 0.5, -0.5, 32767.0 / 32768.0]);
        assert!(w.read().is_none());
        let mut c = Converter::new(22050, 1, Format { rate: 44100, channels: 2 });
        c.push(&v);
        let s = c.take(1.0);
        assert_eq!(&s[..4], &[0, 0, 8191, 8191]);
        assert_eq!(s.len() % 2, 0);
    }

    #[test]
    fn folder_plays_four_formats_by_name_order() {
        let folder = std::env::temp_dir().join(format!("lm24-music-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for n in ["b.OGG", "a.wav", "c.txt", "Z.wav", "d.MP3", "e.Flac", "f.m4a"] {
            std::fs::write(folder.join(n), b"x").unwrap();
        }
        let names: Vec<String> = folder_files(&folder)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.wav", "b.OGG", "d.MP3", "e.Flac", "Z.wav"]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn flac_crc(data: &[u8], bits: u32, poly: u32) -> u32 {
        let top = 1u32 << (bits - 1);
        let mask = if bits == 32 { u32::MAX } else { (1u32 << bits) - 1 };
        let mut c = 0u32;
        for &b in data {
            c ^= u32::from(b) << (bits - 8);
            for _ in 0..8 {
                c = if c & top != 0 { (c << 1) ^ poly } else { c << 1 } & mask;
            }
        }
        c
    }

    fn flac_minimum(samples: &[i16; 16]) -> Vec<u8> {
        let mut b = b"fLaC".to_vec();
        b.extend_from_slice(&[0x80, 0, 0, 34]);
        b.extend_from_slice(&16u16.to_be_bytes());
        b.extend_from_slice(&16u16.to_be_bytes());
        b.extend_from_slice(&[0; 6]);
        let fields: u64 = (44100u64 << 44) | (15u64 << 36) | 16;
        b.extend_from_slice(&fields.to_be_bytes());
        b.extend_from_slice(&[0; 16]);
        let start = b.len();
        b.extend_from_slice(&[0xFF, 0xF8, 0x69, 0x08, 0x00, 15]);
        let crc8 = flac_crc(&b[start..], 8, 0x07) as u8;
        b.push(crc8);
        b.push(0x02);
        for s in samples {
            b.extend_from_slice(&s.to_be_bytes());
        }
        let crc16 = flac_crc(&b[start..], 16, 0x8005) as u16;
        b.extend_from_slice(&crc16.to_be_bytes());
        b
    }

    #[test]
    fn flac_reads_if_with_rate_channels_and_samples() {
        let mut samples = [0i16; 16];
        for (k, a) in samples.iter_mut().enumerate() {
            *a = (k as i16 - 8) * 4096;
        }
        let path = std::env::temp_dir().join(format!("lm24-flac-{}.flac", std::process::id()));
        std::fs::write(&path, flac_minimum(&samples)).unwrap();
        let mut d = open_decoder(&path).expect("flac");
        assert_eq!((d.rate(), d.channels()), (44100, 1));
        let v = d.read().expect("1st block");
        let expected: Vec<f32> = samples.iter().map(|&s| f32::from(s) / 32768.0).collect();
        assert_eq!(v.len(), 16);
        for (a, e) in v.iter().zip(&expected) {
            assert!((a - e).abs() < 1e-4, "{a} != {e}");
        }
        assert!(d.read().is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn readers_this_machine() {
        println!("drives with audio tracks: {:?}", readers_with_audio_strips());
        let l = MciReader::open(None);
        println!("automatic: {:?}", l.as_ref().map(|l| l.strips.clone()));
    }

    #[test]
    fn chosen_reader_and_first_with_audio_strips() {
        let strips = |c: &&str| match *c {
            "cdaudio" | "G:" => Some(0),
            "J:" => Some(12),
            "K:" => Some(5),
            _ => None,
        };
        assert_eq!(
            choose_reader(["cdaudio", "C:", "G:", "I:", "J:", "K:"], strips),
            Some("J:")
        );
        assert_eq!(
            choose_reader(["cdaudio", "J:"], |_: &&str| Some(3)),
            Some("cdaudio")
        );
        assert_eq!(choose_reader(["cdaudio", "G:"], strips), None);
    }

    #[test]
    fn one_mp3_or_spoiled_flac_does_not_open_and_does_not_burst() {
        for ext in ["mp3", "flac"] {
            let path =
                std::env::temp_dir().join(format!("lm24-bad-{}.{ext}", std::process::id()));
            std::fs::write(&path, b"this is not audio").unwrap();
            assert!(open_decoder(&path).is_err(), "{ext}");
            let _ = std::fs::remove_file(&path);
        }
    }
}


/// The music per update (runs after `frame_system`): the requests of the pause menu of the frames
/// and the end of the track.
pub fn music_system(
    music: Option<bevy::prelude::ResMut<RaceMusic>>,
    state: Option<bevy::prelude::ResMut<MusicState>>,
    record: Option<bevy::prelude::ResMut<crate::frame_binding::FrameRecord>>,
    drawing: Option<bevy::prelude::ResMut<crate::drawing_bevy::FrameDrawing>>,
    frame: Option<bevy::prelude::Res<crate::start::FrameState>>,
) {
    use lm24_engine::particles::Random;
    let Some(mut state) = state else {
        return;
    };
    let mut without_reader;
    let music: &mut RaceMusic = match music {
        Some(m) => m.into_inner(),
        None => {
            without_reader = RaceMusic::with_reader(None, 0.0, 0);
            &mut without_reader
        }
    };
    if let Some(mut r) = record {
        for p in std::mem::take(&mut r.music) {
            music.request(p, &mut state);
        }
    }
    // `DAT_006c9fd0 == 3`: the race mounted and still without the final `6c9fd0 = 0`.
    let in_race = frame.is_some_and(|f| !f.state_to_zero);
    match drawing {
        Some(mut d) => {
            let rng = &mut d.frame_link.rng;
            music.run_step(&mut state, in_race, &mut |n| rng.rand_module(n as i32) as u32);
        }
        None => music.run_step(&mut state, false, &mut |n| n),
    }
}
