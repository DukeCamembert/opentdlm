//! `.sav`: the career/championship save of the frontend (`Data\Save\<name>.sav`). Read only.
//!
//! A file of fixed size, always 192,640 bytes, with three blocks
//! (`WriteCareerSave`/`LoadCareerSave` of `frontend.dll`, `0x100445c0`/`0x100443f0`):
//!
//! | # | Size | Offset | Contents |
//! |---|---|---|---|
//! | 1 | `0x80` | `0x00000` | text header |
//! | 2 | `0x2EFF0` | `0x00080` | career state: 3 regions of `0xF988` bytes and a tail |
//! | 3 | `0x10` | `0x2F070` | save name |
//!
//! Each region has a table of up to 50 e-mails and a trailer with the round, the player's team and
//! the standings.

use std::fmt;
use std::path::Path;

/// Size of block 1 (text header).
pub const HEADER_SIZE: usize = 0x80;
/// Size of block 2 (career state).
pub const STATE_SIZE: usize = 0x2EFF0;
/// Size of block 3 (save name).
pub const NAME_SIZE: usize = 0x10;
/// Total file size: `0x80 + 0x2EFF0 + 0x10` = 192,640.
pub const FILE_SIZE: usize = HEADER_SIZE + STATE_SIZE + NAME_SIZE;

/// Number of regions of `0xF988` bytes in block 2. Regions 0 and 1 are the two championships;
/// region 2 is the Le Mans race.
pub const REGION_COUNT: usize = 3;

/// Step of a region inside block 2.
pub const REGION_STRIDE: usize = 0xF988;

/// Step of a record (e-mail) inside the record table.
pub const RECORD_STRIDE: usize = 0x4F4;

/// Maximum number of records per region (the table has exactly 50 places).
pub const RECORD_CAPACITY: usize = 50;

/// Offset of the start of the record table, inside the region.
pub const RECORDS_OFFSET: usize = 0x24;

/// Offset of the trailer of the region, inside the region.
pub const TRAILER_OFFSET: usize = 0xF7CC;

/// Offset of the player name inside region 0.
pub const PLAYER_NAME_OFFSET: usize = 0x00;

/// Maximum length of the player name field.
pub const PLAYER_NAME_MAX: usize = 0x20;

/// Offset of the byte with the current region index (inside the region).
pub const REGION_INDEX_OFFSET: usize = 0x20;

/// Offset of the byte with the career stage (inside the region).
pub const STAGE_OFFSET: usize = 0x21;

/// E-mail class (`+0x00` of the record).
pub const REC_CLASS: usize = 0x00;
/// Team id (`+0x01`).
pub const REC_TEAM_ID: usize = 0x01;
/// Read flag (`+0x02`).
pub const REC_READ: usize = 0x02;
/// Number of lines of the body (`+0x03`).
pub const REC_LINES: usize = 0x03;
/// Start of the body (`+0x04`).
pub const REC_BODY: usize = 0x04;
/// Maximum number of lines of the body.
pub const REC_BODY_LINES: usize = 8;
/// Length of each line of the body.
pub const REC_BODY_LINE_LEN: usize = 0x96;
/// Start of the subject/title (`+0x4B4`).
pub const REC_SUBJECT: usize = 0x4B4;
/// Maximum length of the subject.
pub const REC_SUBJECT_LEN: usize = 0x40;

/// Number of records, in the trailer (`+0x00`).
pub const TR_COUNT: usize = 0x00;
/// Selected record (`+0x01`).
pub const TR_SELECTED: usize = 0x01;
/// First visible / scroll (`+0x03`).
pub const TR_SCROLL: usize = 0x03;
/// Round number (`+0x04`).
pub const TR_ROUND: usize = 0x04;
/// Id of the player's team (`+0x08`).
pub const TR_PLAYER_TEAM: usize = 0x08;
/// Id of the team in "View Car" (`+0x09`).
pub const TR_VIEW_TEAM: usize = 0x09;
/// Start of the id table of the standings (`+0x0A`).
pub const TR_STANDINGS_IDS: usize = 0x0A;
/// Start of the points table of the standings (`+0x114`).
pub const TR_STANDINGS_POINTS: usize = 0x114;
/// Number of entries of the standings (16).
pub const TR_STANDINGS_COUNT: usize = 16;

/// Offset of the tail of block 2 (right after the 3 regions).
pub const TAIL_OFFSET: usize = REGION_COUNT * REGION_STRIDE;

/// Error opening/parsing a `.sav`.
#[derive(Debug)]
pub enum SavError {
    /// Input/output failure.
    Io(std::io::Error),
    /// The file does not have the expected fixed size.
    BadSize {
        /// Size found, in bytes.
        got: usize,
    },
}

impl fmt::Display for SavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SavError::Io(e) => write!(f, "I/O error: {e}"),
            SavError::BadSize { got } => write!(
                f,
                "`.sav` with {got} bytes; expected exactly {FILE_SIZE} ({HEADER_SIZE} + {STATE_SIZE} + {NAME_SIZE})"
            ),
        }
    }
}

impl From<std::io::Error> for SavError {
    fn from(e: std::io::Error) -> Self {
        SavError::Io(e)
    }
}

impl std::error::Error for SavError {}

/// Reads a text field ended by `0x00` (or by the end of the field), removing spaces on the right.
fn cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end])
        .trim_end()
        .to_string()
}

/// Reads a little-endian `u32` from a guaranteed place (the length is validated when the region is
/// built).
fn u32_at(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

/// A career `.sav`, already in memory. The three blocks are kept raw; the fields are read on
/// demand.
#[derive(Debug, Clone)]
pub struct SavFile {
    header: Vec<u8>,
    state: Vec<u8>,
    name: Vec<u8>,
}

impl SavFile {
    /// Reads a `.sav` of the installation at run time.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SavError> {
        Self::from_bytes(std::fs::read(path)?)
    }

    /// Parses bytes already in memory.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, SavError> {
        if data.len() != FILE_SIZE {
            return Err(SavError::BadSize { got: data.len() });
        }
        let header = data[..HEADER_SIZE].to_vec();
        let state = data[HEADER_SIZE..HEADER_SIZE + STATE_SIZE].to_vec();
        let name = data[HEADER_SIZE + STATE_SIZE..].to_vec();
        Ok(SavFile {
            header,
            state,
            name,
        })
    }

    /// The raw block 2 (192,496 bytes): the career state.
    pub fn state(&self) -> &[u8] {
        &self.state
    }

    /// The text line of block 1 (e.g. `Save: Wed Oct 14 23:07:15 2026`).
    pub fn header_line(&self) -> String {
        cstr(&self.header)
    }

    /// The save name (block 3, e.g. `DUKE`).
    pub fn name(&self) -> String {
        cstr(&self.name)
    }

    /// The player name (region 0, `+0x00`).
    pub fn player_name(&self) -> String {
        cstr(&self.state[PLAYER_NAME_OFFSET..PLAYER_NAME_OFFSET + PLAYER_NAME_MAX])
    }

    /// The current region index (byte at `+0x20`).
    pub fn region_index(&self) -> u8 {
        self.state[REGION_INDEX_OFFSET]
    }

    /// The career stage (byte at `+0x21`; it is not the round).
    pub fn stage(&self) -> u8 {
        self.state[STAGE_OFFSET]
    }

    /// Region `r` (`0`, `1` or `2`), or `None` if out of range.
    pub fn region(&self, r: usize) -> Option<Region<'_>> {
        if r >= REGION_COUNT {
            return None;
        }
        let start = r * REGION_STRIDE;
        Some(Region {
            data: &self.state[start..start + REGION_STRIDE],
        })
    }

    /// The tail of block 2, after the three regions (856 bytes): the 18 stages of the Challenge and
    /// the extra offers.
    pub fn tail(&self) -> &[u8] {
        &self.state[TAIL_OFFSET..]
    }
}

/// An entry of the standings: a team id and its points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// Team id (index in the name table).
    pub team_id: u8,
    /// Points (dword).
    pub points: u32,
}

/// One of the regions of block 2 (see the module header).
#[derive(Debug, Clone, Copy)]
pub struct Region<'a> {
    data: &'a [u8],
}

impl<'a> Region<'a> {
    /// The raw `0xF988` bytes of the region.
    pub fn raw(&self) -> &'a [u8] {
        self.data
    }

    /// The raw trailer (`0x1BC` bytes).
    pub fn trailer_raw(&self) -> &'a [u8] {
        &self.data[TRAILER_OFFSET..]
    }

    /// The byte of the trailer at this offset.
    pub fn trailer_byte(&self, off: usize) -> u8 {
        self.data[TRAILER_OFFSET + off]
    }

    /// The number of records (e-mails) in this region.
    pub fn record_count(&self) -> u8 {
        self.trailer_byte(TR_COUNT)
    }

    /// The selected record.
    pub fn selected(&self) -> u8 {
        self.trailer_byte(TR_SELECTED)
    }

    /// The first visible record (scroll).
    pub fn scroll(&self) -> u8 {
        self.trailer_byte(TR_SCROLL)
    }

    /// The round number (`trailer + 0x04`).
    pub fn round(&self) -> u8 {
        self.trailer_byte(TR_ROUND)
    }

    /// Id of the player's team (`0` = no team yet).
    pub fn player_team(&self) -> u8 {
        self.trailer_byte(TR_PLAYER_TEAM)
    }

    /// Id of the team in "View Car".
    pub fn view_team(&self) -> u8 {
        self.trailer_byte(TR_VIEW_TEAM)
    }

    /// Record (place) `i` of the table, regardless of the count.
    pub fn slot(&self, i: usize) -> Option<Record<'a>> {
        if i >= RECORD_CAPACITY {
            return None;
        }
        let off = RECORDS_OFFSET + i * RECORD_STRIDE;
        Some(Record {
            data: &self.data[off..off + RECORD_STRIDE],
        })
    }

    /// The records present (the first [`Region::record_count`]).
    pub fn records(&self) -> Vec<Record<'a>> {
        let n = (self.record_count() as usize).min(RECORD_CAPACITY);
        (0..n).filter_map(|i| self.slot(i)).collect()
    }

    /// The standings: `TR_STANDINGS_COUNT` pairs `(team id, points)`. The ids come from `trailer +
    /// 0x0A` and the points from `trailer + 0x114`.
    pub fn standings(&self) -> Vec<Standing> {
        (0..TR_STANDINGS_COUNT)
            .map(|i| Standing {
                team_id: self.data[TRAILER_OFFSET + TR_STANDINGS_IDS + i],
                points: u32_at(self.data, TRAILER_OFFSET + TR_STANDINGS_POINTS + i * 4),
            })
            .collect()
    }
}

/// A record (e-mail) of a region.
#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    data: &'a [u8],
}

impl<'a> Record<'a> {
    /// The raw `0x4F4` bytes of the record.
    pub fn raw(&self) -> &'a [u8] {
        self.data
    }

    /// The e-mail class (`0`/`6` = offer; `1`/`2`/`3`/`8` = "continue"; `4`/`9` = only "back").
    pub fn class(&self) -> u8 {
        self.data[REC_CLASS]
    }

    /// The team id (index in the name table, step `0x10A`).
    pub fn team_id(&self) -> u8 {
        self.data[REC_TEAM_ID]
    }

    /// The read flag.
    pub fn is_read(&self) -> bool {
        self.data[REC_READ] != 0
    }

    /// The number of lines of the body (field `+0x03`).
    pub fn line_count(&self) -> u8 {
        self.data[REC_LINES]
    }

    /// The lines of the body, each cut at `0x00` and without spaces on the right. Always returns
    /// [`REC_BODY_LINES`] lines.
    pub fn body_lines(&self) -> Vec<String> {
        (0..REC_BODY_LINES)
            .map(|l| {
                let off = REC_BODY + l * REC_BODY_LINE_LEN;
                cstr(&self.data[off..off + REC_BODY_LINE_LEN])
            })
            .collect()
    }

    /// The subject/title (e.g. `GT2 Offer`).
    pub fn subject(&self) -> String {
        cstr(&self.data[REC_SUBJECT..REC_SUBJECT + REC_SUBJECT_LEN])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_blocks_sum_to_the_file_size() {
        assert_eq!(HEADER_SIZE, 128);
        assert_eq!(STATE_SIZE, 192_496);
        assert_eq!(NAME_SIZE, 16);
        assert_eq!(FILE_SIZE, 192_640);
    }

    fn synthetic() -> Vec<u8> {
        let mut b = vec![0u8; FILE_SIZE];
        b[..11].copy_from_slice(b"Save: tests");
        let s = HEADER_SIZE;
        b[s..s + 4].copy_from_slice(b"Test");
        b[s + REGION_INDEX_OFFSET] = 1;
        b[s + STAGE_OFFSET] = 7;
        let r0 = s + RECORDS_OFFSET;
        b[r0 + REC_CLASS] = 6;
        b[r0 + REC_TEAM_ID] = 0x31;
        b[r0 + REC_READ] = 1;
        b[r0 + REC_LINES] = 2;
        b[r0 + REC_BODY..r0 + REC_BODY + 4].copy_from_slice(b"ola ");
        let l2 = r0 + REC_BODY + REC_BODY_LINE_LEN;
        b[l2..l2 + 5].copy_from_slice(b"mundo");
        b[r0 + REC_SUBJECT..r0 + REC_SUBJECT + 9].copy_from_slice(b"GT2 Offer");
        let t0 = s + TRAILER_OFFSET;
        b[t0 + TR_COUNT] = 1;
        b[t0 + TR_ROUND] = 4;
        b[t0 + TR_PLAYER_TEAM] = 0x31;
        b[t0 + TR_STANDINGS_IDS] = 0x31;
        b[t0 + TR_STANDINGS_POINTS..t0 + TR_STANDINGS_POINTS + 4]
            .copy_from_slice(&123u32.to_le_bytes());
        b[HEADER_SIZE + STATE_SIZE..HEADER_SIZE + STATE_SIZE + 4].copy_from_slice(b"TEST");
        b
    }

    #[test]
    fn a_synthetic_save_parses() {
        let sav = SavFile::from_bytes(synthetic()).expect("should parse");
        assert_eq!(sav.header_line(), "Save: tests");
        assert_eq!(sav.name(), "TEST");
        assert_eq!(sav.player_name(), "Test");
        assert_eq!(sav.region_index(), 1);
        assert_eq!(sav.stage(), 7);

        let r = sav.region(0).expect("region 0");
        assert_eq!(r.record_count(), 1);
        assert_eq!(r.round(), 4);
        assert_eq!(r.player_team(), 0x31);
        let recs = r.records();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].class(), 6);
        assert_eq!(recs[0].team_id(), 0x31);
        assert!(recs[0].is_read());
        assert_eq!(recs[0].line_count(), 2);
        assert_eq!(recs[0].subject(), "GT2 Offer");

        let st = r.standings();
        assert_eq!(st.len(), TR_STANDINGS_COUNT);
        assert_eq!(st[0].team_id, 0x31);
        assert_eq!(st[0].points, 123);
        assert_eq!(st[1].points, 0);
    }

    #[test]
    fn a_wrong_size_is_a_clear_error() {
        let e = SavFile::from_bytes(vec![0u8; 10]).unwrap_err();
        let msg = e.to_string();
        assert!(msg.contains("192640") || msg.contains("192.640"), "{msg}");
        assert!(matches!(e, SavError::BadSize { got: 10 }));
    }

    #[test]
    fn regions_out_of_range_are_none() {
        let sav = SavFile::from_bytes(synthetic()).unwrap();
        assert!(sav.region(0).is_some());
        assert!(sav.region(REGION_COUNT - 1).is_some());
        assert!(sav.region(REGION_COUNT).is_none());
        assert!(sav.region(usize::MAX).is_none());
    }

    #[test]
    fn the_tail_is_the_rest_of_the_state() {
        let sav = SavFile::from_bytes(synthetic()).unwrap();
        assert_eq!(sav.tail().len(), STATE_SIZE - TAIL_OFFSET);
        assert_eq!(sav.state().len(), STATE_SIZE);
    }
}
