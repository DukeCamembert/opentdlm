//! The CD music (CD TRACK and CD MODE of the pause menu): the original's rules, without any player.
//! The host plays it (`lm24-app::music`): the Windows CD drive, as the original, or a folder of
//! files (improvement over the original).
//!
//! - `sound.dll` opens the MCI device `cdaudio` (`cd_init` `0x10001000`), counts the audio tracks
//!   (`cd_NumTracks` `0x100010e0`) and plays one at a time (`cd_Play` `0x100012b0`). Any music CD
//!   works.
//! - `DLLOpen` (`0x10002750`) runs when each race loads: it seeds `rand()` with the time and plays
//!   track `rand() % n + 1`.
//! - At the end of a track, [`CdMode`] decides what comes next.

/// The CD mode (`DAT_004b0768`): what plays when a track ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CdMode {
    /// `0`, *CD MODE - TRACK REPEAT*: the same track again (`cd_RestartTrack`).
    RepeatStrip,
    /// `1`, *CD MODE - CD REPEAT*: the next track, and after the last the first.
    RepeatCd,
    /// `2`, *CD MODE - RANDOM*: a random track. The default (`0x42a251`).
    #[default]
    ToRandom,
}

impl CdMode {
    /// The ← arrow (`FUN_004729e0`): 0 → 2, 1 → 0, 2 → 1.
    pub fn left(self) -> Self {
        match self {
            CdMode::RepeatStrip => CdMode::ToRandom,
            CdMode::RepeatCd => CdMode::RepeatStrip,
            CdMode::ToRandom => CdMode::RepeatCd,
        }
    }

    /// The → arrow (`FUN_00472ae0`): 0 → 1, 1 → 2, 2 → 0.
    pub fn right(self) -> Self {
        match self {
            CdMode::RepeatStrip => CdMode::RepeatCd,
            CdMode::RepeatCd => CdMode::ToRandom,
            CdMode::ToRandom => CdMode::RepeatStrip,
        }
    }

    /// The English text of the item (the app reads the 6 versions from `lemans.exe`).
    pub fn text_en(self) -> &'static str {
        match self {
            CdMode::RepeatStrip => "CD MODE - TRACK REPEAT",
            CdMode::RepeatCd => "CD MODE - CD REPEAT",
            CdMode::ToRandom => "CD MODE - RANDOM",
        }
    }
}

/// The English label of CD TRACK (`0x709710`): the item writes `"%s %d"` (`0x4a4684`), hence the
/// two spaces before the number.
pub const STRIP_EN_LABEL: &str = "CD TRACK - ";

/// The text of the CD TRACK item with the label already translated (`"%s %d"`).
pub fn strip_text(label: &str, strip: u32) -> String {
    format!("{label} {strip}")
}

/// The ← arrow of CD TRACK (`0x472be0`): only goes down above 1.
pub fn left_strip(strip: u32) -> u32 {
    if strip > 1 {
        strip - 1
    } else {
        strip
    }
}

/// The → arrow of CD TRACK (`0x472c50`): only goes up below the total.
pub fn right_strip(strip: u32, total: u32) -> u32 {
    if total > strip {
        strip + 1
    } else {
        strip
    }
}

/// The MUSIC VOLUME of the pause menu (0..100) as `cd_SetVolume` receives it: `v / 100.0`
/// (`0x4728f0..0x47295b`).
pub fn pause_volume(v: u32) -> f32 {
    v as f32 / 100.0
}

/// `cd_SetVolume(v)` (`0x10001480`): `auxSetVolume(device, ftol(v · 255) · 0x1000100)`, the same
/// value `n << 8` in both halves (left and right).
pub fn aux_word(v: f32) -> u32 {
    // `__ftol` truncates towards zero.
    let n = (v * 255.0) as i32;
    (n as u32).wrapping_mul(0x0100_0100)
}

/// The linear gain (0..1) that [`aux_word`] gives each channel (`(n << 8) / 0xffff`), applied to
/// the samples of the folder player.
pub fn gain(v: f32) -> f32 {
    (aux_word(v) & 0xffff) as f32 / 65535.0
}

/// O `rand()` do CRT do `sound.dll` (`FUN_10003e6e`, `0x343fd`/`0x269ec3`, 15 bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrtRand(pub u32);

impl CrtRand {
    /// `srand(seed)` (`FUN_10003e64`); `DLLOpen` passes `time(NULL)`.
    pub fn seeded(seed: u32) -> Self {
        CrtRand(seed)
    }

    /// `rand()`.
    pub fn rand(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
        (self.0 >> 16) & 0x7fff
    }
}

/// The track `DLLOpen` starts with (`0x100027b8..0x100027d7`): `rand() % n + 1` (unsigned `DIV`),
/// nothing without tracks.
pub fn initial_strip(total: u32, rand: &mut CrtRand) -> Option<u32> {
    (total > 0).then(|| rand.rand() % total + 1)
}

/// A piece to play: from track `from` to the start of `until` (`None` = to the end of the disc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stretch {
    pub from: u32,
    pub until: Option<u32>,
}

/// The CD state in `sound.dll`: the table of audio tracks (`DAT_1000f1dc`), the last one played
/// (`DAT_1000f1d0`) and "must restart" (`DAT_1001f0c0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdReader {
    /// The audio track numbers, in order (`cd_NumTracks`). For a folder, `1..=n`.
    pub strips: Vec<u32>,
    /// `DAT_1000f1d0`: the number (in the table) of the last track played.
    pub last: u32,
    /// `DAT_1001f0c0`: set by `cd_init` and `cd_RestartTrack`; `cd_Play` clears it.
    pub restart: bool,
}

impl CdReader {
    /// `cd_init` (`0x10001000`): the drive open, with `DAT_1001f0c0 = 1`.
    pub fn new(strips: Vec<u32>) -> Self {
        CdReader {
            strips,
            last: 0,
            restart: true,
        }
    }

    /// O `cd_NumTracks`.
    pub fn total(&self) -> u32 {
        self.strips.len() as u32
    }

    /// `cd_Play(i)` (`0x100012b0`):
    /// - the same track again, without "restart", does nothing;
    /// - without tracks it does nothing;
    /// - plays from `i` (the index, not the table number: that is what the original passes to MCI)
    ///   to the next one.
    pub fn play(&mut self, i: u32) -> Option<Stretch> {
        if !self.restart && self.last == i {
            return None;
        }
        let n = self.total();
        if n == 0 {
            return None;
        }
        let real = *self.strips.get((i as usize).checked_sub(1)?)?;
        let until = if real == n { None } else { Some((i + 1) & 0xff) };
        self.last = real;
        self.restart = false;
        Some(Stretch { from: i & 0xff, until: until.filter(|&a| a != 0) })
    }

    /// O `cd_RestartTrack` (`0x10001500`): `DAT_1001f0c0 = 1` e `cd_Play(DAT_1000f1d0)`.
    pub fn restart(&mut self) -> Option<Stretch> {
        self.restart = true;
        self.play(self.last)
    }

    /// `cd_CurrTrack` (`0x100011d0`): the position (1..) in the table of the number `current` the
    /// drive reports; 0 if it is not there.
    pub fn current_strip(&self, current: u32) -> u32 {
        self.strips
            .iter()
            .position(|&f| f == current)
            .map_or(0, |p| p as u32 + 1)
    }
}

/// What the end of a track asks for ([`strip_end`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripEnd {
    /// `cd_RestartTrack`.
    Restart,
    /// `cd_Play(strip)`.
    Play(u32),
}

/// The end of a track (`0x46446d..0x4644bf`), by mode:
/// - `0`: `cd_RestartTrack`;
/// - `1`: `4b0700 + 1`, back to 1 past the total; stores it in `4b0700` and plays;
/// - `2`: plays `RandModulo(total) + 1`, without storing it.
pub fn strip_end(
    mode: CdMode,
    strip_4b0700: &mut u32,
    total: u32,
    rand_module: &mut dyn FnMut(u32) -> u32,
) -> StripEnd {
    match mode {
        CdMode::RepeatStrip => StripEnd::Restart,
        CdMode::RepeatCd => {
            let mut f = strip_4b0700.wrapping_add(1);
            if total < f {
                f = 1;
            }
            *strip_4b0700 = f;
            StripEnd::Play(f)
        }
        CdMode::ToRandom => StripEnd::Play(rand_module(total).wrapping_add(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_arrows_brake_in_1_and_in_total() {
        assert_eq!(left_strip(1), 1);
        assert_eq!(left_strip(0), 0);
        assert_eq!(left_strip(5), 4);
        assert_eq!(right_strip(5, 5), 5);
        assert_eq!(right_strip(0, 5), 1);
        assert_eq!(right_strip(0, 0), 0);
        assert_eq!(strip_text(STRIP_EN_LABEL, 7), "CD TRACK -  7");
    }

    #[test]
    fn volume_and_from_aux_set_volume() {
        assert_eq!(aux_word(1.0), 0xff00_ff00);
        assert_eq!(aux_word(0.0), 0);
        assert_eq!(aux_word(0.5), 0x7f00_7f00, "ftol truncates 127.5");
        assert!((gain(1.0) - 0xff00 as f32 / 65535.0).abs() < 1e-6);
        assert_eq!(pause_volume(50), 0.5);
    }

    #[test]
    fn crt_rand_and_from_msvc() {
        let mut r = CrtRand::seeded(1);
        assert_eq!([r.rand(), r.rand(), r.rand()], [41, 18467, 6334]);
        let mut r = CrtRand::seeded(1);
        assert_eq!(initial_strip(10, &mut r), Some(41 % 10 + 1));
        assert_eq!(initial_strip(0, &mut CrtRand::seeded(1)), None);
    }

    #[test]
    fn cd_play_plays_one_strip_and_last_until_to_end() {
        let mut l = CdReader::new(vec![1, 2, 3]);
        assert_eq!(l.play(2), Some(Stretch { from: 2, until: Some(3) }));
        assert_eq!(l.play(2), None, "the same track without restarting");
        assert_eq!(l.restart(), Some(Stretch { from: 2, until: Some(3) }));
        assert_eq!(l.play(3), Some(Stretch { from: 3, until: None }));
        assert_eq!(l.play(4), None, "outside the table");
        assert_eq!(CdReader::new(vec![]).play(1), None);
    }

    #[test]
    fn one_cd_with_data_front_plays_by_index() {
        let mut l = CdReader::new(vec![2, 3, 4]);
        assert_eq!(l.play(1), Some(Stretch { from: 1, until: Some(2) }));
        assert_eq!(l.last, 2);
        assert_eq!(l.current_strip(3), 2);
        assert_eq!(l.current_strip(1), 0);
    }

    #[test]
    fn strip_end_follows_mode() {
        let mut f = 3;
        let mut r = |_n| unreachable!();
        assert_eq!(strip_end(CdMode::RepeatStrip, &mut f, 3, &mut r), StripEnd::Restart);
        assert_eq!(strip_end(CdMode::RepeatCd, &mut f, 3, &mut r), StripEnd::Play(1));
        assert_eq!(f, 1);
        assert_eq!(strip_end(CdMode::RepeatCd, &mut f, 3, &mut r), StripEnd::Play(2));
        let mut requests = Vec::new();
        let mut r = |n| {
            requests.push(n);
            1
        };
        assert_eq!(strip_end(CdMode::ToRandom, &mut f, 3, &mut r), StripEnd::Play(2));
        assert_eq!(f, 2, "mode 2 does not store the track");
        assert_eq!(requests, [3]);
    }
}
