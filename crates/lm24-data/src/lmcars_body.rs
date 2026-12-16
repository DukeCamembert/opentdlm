//! The byte layout of the car body in `Data\lmcars\lmcars.trk`.
//!
//! A `BODY` section is: the name block, the type byte `0x03`, a 48-byte transform, 3 `i16`, the
//! mesh in the layout of the engine's mesh constructor (`FUN_00453ac0`) and, at the end, the 4
//! wheel parts of 146 bytes each.

use std::fmt;

//
// Constants: the wheel part
//

/// Size of a part (the wheel) inside the `BODY` section: `0x92` = 146 B.
pub const WHEEL_PART_LEN: usize = 0x92;

/// `u64` with the wheel number (`1..=4`).
pub const WHEEL_NUMBER_OFF: usize = 0x00;

/// `u8` with the genre of the record (`0x01`).
pub const WHEEL_GENRE_OFF: usize = 0x08;

/// The genre byte.
pub const WHEEL_GENRE: u8 = 0x01;

/// Name block (32 B).
pub const WHEEL_NAME_OFF: usize = 0x09;

/// Length of the name block (`0x20`).
pub const WHEEL_NAME_LEN: usize = 0x20;

/// `u8` with the type of the record (`0x02`).
pub const WHEEL_TYPE_OFF: usize = 0x29;

/// The type byte of a wheel part.
pub const WHEEL_TYPE: u8 = 0x02;

/// Start of the payload of a part (104 B).
pub const WHEEL_DATA_OFF: usize = 0x2A;

/// Length of the payload of a part (`0x68` = 104).
pub const WHEEL_DATA_LEN: usize = 0x68;

/// The block of `105` bytes: type + payload.
pub const WHEEL_DATA_WITH_TYPE: usize = WHEEL_DATA_LEN + 1;

/// 1.0 in 12-bit fixed point (the value of the scale/diagonal `i32`).
pub const FIXED_ONE: i32 = 4096;

/// Offsets of the 3 `i32` that are [`FIXED_ONE`].
pub const W_SCALE: [usize; 3] = [0x0C, 0x1C, 0x2C];

/// Offset of the `i32` of the lateral distance (left +).
pub const W_LATERAL: usize = 0x00;

/// Offset of the `i32` of the height (the 2nd `i32` of the position).
pub const W_HEIGHT: usize = 0x04;

/// Offset of the `i32` of the longitudinal distance (front +).
pub const W_LONGITUDINAL: usize = 0x08;

/// The 3 offsets of the wheel position in the payload (`x, y, z` = lateral, height, longitudinal),
/// in 12-bit fixed point.
pub const W_POS: [usize; 3] = [W_LATERAL, W_HEIGHT, W_LONGITUDINAL];

/// Offset of the 3×3 matrix of the wheel (9 `u32`, step of 4 B), the same form as the body
/// transform.
pub const W_MATRIX: usize = 0x0C;

/// Offsets of the 4 UVs (`f32` in `[0,1]`).
pub const W_UVS: [usize; 4] = [0x4C, 0x50, 0x54, 0x58];

/// Offset of the `u32` with the tag [`TAG_E2`].
pub const W_TAG: usize = 0x5C;

/// The tag `0xE2` (the same as in the `LMCARnn`).
pub const TAG_E2: u32 = 0xE200_0000;

/// Offset of the 8 zero bytes at the end of the payload.
pub const W_ZERO_TAIL: usize = 0x60;

/// The 4 part names (the order in the file varies by car).
pub const WHEEL_NAMES: [&str; 4] = ["FLWHEEL", "FRWHEEL", "BLWHEEL", "BRWHEEL"];

//
// Constants: the body
//

/// `u8` with the type of the body record, relative to the name block (`0x03`).
pub const BODY_TYPE_OFF: usize = 0x20;

/// The type byte of a `BODY` record (the `CarDesc` object).
pub const BODY_TYPE: u8 = 0x03;

/// The start of the body payload, relative to the name block (`0x21`).
pub const BODY_PAYLOAD_OFF: usize = 0x21;

/// Length of the header of the body payload: three groups of `(i32, i32, i32, i32)` whose 4th is
/// [`FIXED_ONE`], as in the wheel.
pub const BODY_HEADER_LEN: usize = 0x30;

//
// Errors
//

/// Errors of the body/part reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyError {
    /// The data end before what the layout needs.
    Truncated { at: usize },
    /// The signature of the part is not the expected one (type/genre/number/name).
    NotAWheelPart {
        at: usize,
        number: u64,
        genre: u8,
        kind: u8,
        name: String,
    },
    /// The record is not a `BODY` (the type byte at `name + 0x20` is not `0x03`).
    NotABody { name_offset: usize, kind: u8 },
}

impl fmt::Display for BodyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BodyError::Truncated { at } => write!(f, "data truncated at 0x{at:X}"),
            BodyError::NotAWheelPart {
                at,
                number,
                genre,
                kind,
                name,
            } => write!(
                f,
                "at 0x{at:X} it is not a wheel part: no. {number}, genre 0x{genre:02X}, type 0x{kind:02X}, name '{name}'"
            ),
            BodyError::NotABody { name_offset, kind } => write!(
                f,
                "the record at 0x{name_offset:X} is not a BODY (type 0x{kind:02X})"
            ),
        }
    }
}

impl std::error::Error for BodyError {}

//
// The wheel part
//

fn i32_at(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes([
        b[at],
        b[at + 1],
        b[at + 2],
        b[at + 3],
        b[at + 4],
        b[at + 5],
        b[at + 6],
        b[at + 7],
    ])
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// A validated wheel part (`0x92` = 146 B).
#[derive(Debug, Clone, PartialEq)]
pub struct WheelPart {
    /// Where the part starts in the file.
    pub offset: usize,
    /// The `u64` with the wheel number (`1..=4`).
    pub number: u64,
    /// The name read from the 32 B block.
    pub name: String,
    /// The 104 bytes of the payload (the placement).
    pub data: [u8; WHEEL_DATA_LEN],
}

impl WheelPart {
    /// The lateral distance (`i32` at payload `+0x00`; left +).
    pub fn lateral(&self) -> i32 {
        i32_at(&self.data, W_LATERAL)
    }

    /// The longitudinal distance (`i32` at payload `+0x08`; front +).
    pub fn longitudinal(&self) -> i32 {
        i32_at(&self.data, W_LONGITUDINAL)
    }

    /// The wheel position in body space, in `1/4096`: `[lateral, height, longitudinal]` (`+0x00`,
    /// `+0x04`, `+0x08`).
    pub fn position(&self) -> [i32; 3] {
        [
            i32_at(&self.data, W_POS[0]),
            i32_at(&self.data, W_POS[1]),
            i32_at(&self.data, W_POS[2]),
        ]
    }

    /// `wheel+0x134` of the game (`i16`, payload `+0x30`): the vertical radius/offset
    /// `CarUpdateBodyPlayer` subtracts from the height.
    pub fn wheel_134(&self) -> i16 {
        i16::from_le_bytes([self.data[0x30], self.data[0x31]])
    }

    /// `wheel+0x136` of the game (`i16`, payload `+0x32`).
    pub fn wheel_136(&self) -> i16 {
        i16::from_le_bytes([self.data[0x32], self.data[0x33]])
    }

    /// `wheel+0x138` of the game (`i16`, payload `+0x34`). `(0x138 − 0x136) >> 1` is half the width
    /// of the tyre marks (`FUN_00482ed0`).
    pub fn wheel_138(&self) -> i16 {
        i16::from_le_bytes([self.data[0x34], self.data[0x35]])
    }

    /// The 3×3 matrix of the wheel (9 `u32` from `+0x0C`), in 12-bit fixed point, the same form as
    /// the body transform.
    pub fn matrix(&self) -> [[i32; 3]; 3] {
        let mut m = [[0i32; 3]; 3];
        for (r, row) in m.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = i32_at(&self.data, W_MATRIX + (r * 3 + c) * 4);
            }
        }
        m
    }

    /// The wheel matrix is the identity (diagonal `4096`, the rest `≈ 0`)? True for every wheel.
    pub fn matrix_is_identity(&self) -> bool {
        let m = self.matrix();
        (0..3).all(|r| {
            (0..3).all(|c| {
                if r == c {
                    m[r][c] == FIXED_ONE
                } else {
                    m[r][c].abs() <= 4
                }
            })
        })
    }

    /// The 3 scale `i32` (`+0x0C`, `+0x1C`, `+0x2C`), always [`FIXED_ONE`].
    pub fn scales(&self) -> [i32; 3] {
        [
            i32_at(&self.data, W_SCALE[0]),
            i32_at(&self.data, W_SCALE[1]),
            i32_at(&self.data, W_SCALE[2]),
        ]
    }

    /// The 4 UVs (`f32`), always in `[0,1]`.
    pub fn uvs(&self) -> [f32; 4] {
        [
            f32_at(&self.data, W_UVS[0]),
            f32_at(&self.data, W_UVS[1]),
            f32_at(&self.data, W_UVS[2]),
            f32_at(&self.data, W_UVS[3]),
        ]
    }

    /// The `u32` tag at `+0x5C`, always [`TAG_E2`].
    pub fn tag(&self) -> u32 {
        u32_at(&self.data, W_TAG)
    }

    /// Does the name say the wheel is on the left (`FLWHEEL` / `BLWHEEL`)?
    pub fn side(&self) -> Option<&'static str> {
        match self.name.as_str() {
            "FLWHEEL" | "BLWHEEL" => Some("left"),
            "FRWHEEL" | "BRWHEEL" => Some("right"),
            _ => None,
        }
    }

    /// Does the name say the wheel is a front one?
    pub fn axle(&self) -> Option<&'static str> {
        match self.name.as_str() {
            "FLWHEEL" | "FRWHEEL" => Some("front"),
            "BLWHEEL" | "BRWHEEL" => Some("rear"),
            _ => None,
        }
    }

    /// Does the part have the full signature (type `0x02`, scale `4096` in the 3, 4 UVs in `[0,1]`,
    /// tag `0xE2` and the 8 zeros at the end)?
    pub fn is_canonical(&self) -> bool {
        self.scales() == [FIXED_ONE; 3]
            && self.uvs().iter().all(|v| (0.0..=1.0).contains(v))
            && self.tag() == TAG_E2
            && self.data[W_ZERO_TAIL..W_ZERO_TAIL + 8]
                .iter()
                .all(|&c| c == 0)
    }
}

/// Reads and validates the wheel part that starts at `at`: number `1..=4`, genre [`WHEEL_GENRE`],
/// type [`WHEEL_TYPE`] and one of the 4 names.
pub fn parse_wheel_part(b: &[u8], at: usize) -> Result<WheelPart, BodyError> {
    if at + WHEEL_PART_LEN > b.len() {
        return Err(BodyError::Truncated { at });
    }
    let number = u64_at(b, at + WHEEL_NUMBER_OFF);
    let genre = b[at + WHEEL_GENRE_OFF];
    let kind = b[at + WHEEL_TYPE_OFF];
    let block = &b[at + WHEEL_NAME_OFF..at + WHEEL_NAME_OFF + WHEEL_NAME_LEN];
    let end = block.iter().position(|&c| c == 0).unwrap_or(block.len());
    let name = String::from_utf8_lossy(&block[..end]).into_owned();
    if !(1..=4).contains(&number)
        || genre != WHEEL_GENRE
        || kind != WHEEL_TYPE
        || !WHEEL_NAMES.contains(&name.as_str())
    {
        return Err(BodyError::NotAWheelPart {
            at,
            number,
            genre,
            kind,
            name,
        });
    }
    let mut data = [0u8; WHEEL_DATA_LEN];
    data.copy_from_slice(&b[at + WHEEL_DATA_OFF..at + WHEEL_DATA_OFF + WHEEL_DATA_LEN]);
    Ok(WheelPart {
        offset: at,
        number,
        name,
        data,
    })
}

/// The wheel parts in `[from, to)` of the file (in order), found by their signature.
pub fn find_wheel_parts(b: &[u8], from: usize, to: usize) -> Vec<WheelPart> {
    let mut out = Vec::new();
    let mut at = from;
    while at + WHEEL_PART_LEN <= to.min(b.len()) {
        if let Ok(p) = parse_wheel_part(b, at) {
            at = p.offset + WHEEL_PART_LEN;
            out.push(p);
        } else {
            at += 1;
        }
    }
    out
}

/// The aggregate verdict on the wheel parts of a `BODY`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WheelInvariants {
    /// How many parts were read.
    pub parts: usize,
    /// How many have the full signature ([`WheelPart::is_canonical`]).
    pub canonical: usize,
    /// How many cars have the 4 parts numbered `1..=4`.
    pub numbers_are_1_4: usize,
    /// How many cars have the 4 names.
    pub names_are_4: usize,
    /// How many cars have the 146 B step and the last part ending exactly at the end of the section
    /// data.
    pub step_is_146: usize,
    /// How many parts have the lateral distance with the sign of the side in the name.
    pub lateral_sign_ok: usize,
    /// How many parts have the longitudinal distance with the sign of the axle.
    pub longitudinal_sign_ok: usize,
}

/// Measures the wheel parts of a `BODY` against `body_end` (the end of the section data; see
/// `CarSection::data_end`).
pub fn wheel_invariants(parts: &[WheelPart], body_end: usize) -> WheelInvariants {
    let mut inv = WheelInvariants {
        parts: parts.len(),
        ..Default::default()
    };
    for p in parts {
        if p.is_canonical() {
            inv.canonical += 1;
        }
        if let (Some(side), Some(axle)) = (p.side(), p.axle()) {
            let lat_ok = (side == "left") == (p.lateral() > 0);
            let lon_ok = (axle == "front") == (p.longitudinal() > 0);
            if lat_ok {
                inv.lateral_sign_ok += 1;
            }
            if lon_ok {
                inv.longitudinal_sign_ok += 1;
            }
        }
    }
    // The step and the boundary, by consecutive parts (the `BODY` has 4).
    if parts.len() == 4 {
        let steps_ok = parts
            .windows(2)
            .all(|w| w[1].offset - w[0].offset == WHEEL_PART_LEN);
        if steps_ok && parts[0].offset + 4 * WHEEL_PART_LEN == body_end {
            inv.step_is_146 = 1;
        }
        let mut nums: Vec<u64> = parts.iter().map(|p| p.number).collect();
        nums.sort_unstable();
        if nums == [1, 2, 3, 4] {
            inv.numbers_are_1_4 = 1;
        }
        let mut names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        names.sort_unstable();
        if names == ["BLWHEEL", "BRWHEEL", "FLWHEEL", "FRWHEEL"] {
            inv.names_are_4 = 1;
        }
    }
    inv
}

//
// The body
//

/// The `BODY` record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyRecord {
    /// Offset of the name block (`lmcars::CarSection::name_offset`).
    pub name_offset: usize,
    /// The genre byte, before the name (`0x01`).
    pub genre: u8,
    /// The type byte, at `name_offset + `[`BODY_TYPE_OFF`] (`0x03`).
    pub kind: u8,
    /// *Offset* do *payload* (`name_offset + `[`BODY_PAYLOAD_OFF`]).
    pub payload_offset: usize,
    /// Offset of the end of the section data.
    pub payload_end: usize,
}

impl BodyRecord {
    /// Size of the payload in bytes.
    pub fn payload_len(&self) -> usize {
        self.payload_end.saturating_sub(self.payload_offset)
    }
}

/// Reads the `BODY` record from the offset of the name. The layout is `[genre][name 0x20][kind =
/// 0x03][payload]`.
pub fn parse_body(
    b: &[u8],
    name_offset: usize,
    payload_end: usize,
) -> Result<BodyRecord, BodyError> {
    if name_offset + BODY_PAYLOAD_OFF > b.len() {
        return Err(BodyError::Truncated { at: name_offset });
    }
    let kind = b[name_offset + BODY_TYPE_OFF];
    if kind != BODY_TYPE {
        return Err(BodyError::NotABody { name_offset, kind });
    }
    let genre = if name_offset > 0 {
        b[name_offset - 1]
    } else {
        0
    };
    Ok(BodyRecord {
        name_offset,
        genre,
        kind,
        payload_offset: name_offset + BODY_PAYLOAD_OFF,
        payload_end,
    })
}

/// Does the `0x30`-byte header of the body payload have the same form as that of a wheel (three
/// groups of `(i32, i32, i32, 4096)`)?
pub fn body_header_matches_wheel(b: &[u8], rec: &BodyRecord) -> bool {
    let p = rec.payload_offset;
    p + BODY_HEADER_LEN <= b.len()
        && i32_at(b, p + 0x0C) == FIXED_ONE
        && i32_at(b, p + 0x1C) == FIXED_ONE
        && i32_at(b, p + 0x2C) == FIXED_ONE
}

/// The payload of the car (the mesh): the stretch of the `BODY` payload before the 4 wheel parts.
pub fn car_payload_range(b: &[u8], rec: &BodyRecord) -> (usize, usize) {
    let parts = find_wheel_parts(b, rec.payload_offset, rec.payload_end);
    let end = parts
        .first()
        .map(|p| p.offset)
        .unwrap_or(rec.payload_end)
        .min(rec.payload_end);
    (rec.payload_offset, end)
}

/// A candidate solution of the mesh probe: an offset from which the modelled layout closes exactly
/// at the end of the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshClose {
    /// Offset (in the file) where the mesh starts.
    pub at: usize,
    /// Bytes read before the count (`0`, `16` or `32`).
    pub pre: usize,
    /// Width of the count reads (2 or 4).
    pub count_width: usize,
    /// Size of a vertex (4, 6, 8 or 12).
    pub vertex_size: usize,
    /// Size of a face record (`0x14` or `0x1C`).
    pub face_size: usize,
}

/// What the probe measured about the body payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshProbe {
    /// Size of the payload.
    pub payload_len: usize,
    /// How many combinations (offset × parameters) were tested.
    pub combinations: usize,
    /// The combinations that close exactly at the end of the payload.
    pub closes: Vec<MeshClose>,
}

/// Walks the mesh layout (`FUN_00453ac0`) from `pos` and returns the offset where it ends, or
/// `None` if the numbers do not close.
fn walk_mesh(
    b: &[u8],
    pos: usize,
    vertex_size: usize,
    face_size: usize,
    count_width: usize,
    pre: usize,
    with_tail: bool,
) -> Option<usize> {
    let rd = |p: &mut usize| -> Option<i64> {
        if *p + count_width > b.len() {
            return None;
        }
        let v = if count_width == 4 {
            let v = i32_at(b, *p) as i64;
            *p += 4;
            v
        } else {
            let v = u16::from_le_bytes([b[*p], b[*p + 1]]) as i64;
            *p += 2;
            v
        };
        Some(v)
    };
    let mut p = pos.checked_add(pre)?;
    if p >= b.len() {
        return None;
    }
    let n = rd(&mut p)?;
    if n <= 0 || n > 400_000 {
        return None;
    }
    p = p.checked_add(n as usize * vertex_size)?;
    p = p.checked_add(12)?;
    if p + count_width > b.len() {
        return None;
    }
    let m = rd(&mut p)?;
    if m < 0 || m > 400_000 {
        return None;
    }
    p = p.checked_add(m as usize * face_size)?;
    if !with_tail {
        return (p <= b.len()).then_some(p);
    }
    for size in [0x24usize, 8, 0x14] {
        if p + count_width > b.len() {
            return None;
        }
        let c = rd(&mut p)?;
        if c < 0 || c > 400_000 {
            return None;
        }
        p = p.checked_add(c as usize * size)?;
    }
    (p <= b.len()).then_some(p)
}

/// The probe of the mesh layout over the body payload: tries every offset and every combination of
/// the parameters.
pub fn probe_body_mesh(b: &[u8], rec: &BodyRecord) -> MeshProbe {
    let (from, to) = car_payload_range(b, rec);
    let to = to.min(b.len());
    let mut combinations = 0usize;
    let mut closes = Vec::new();
    for at in from..to {
        for pre in [0usize, 16, 32] {
            for count_width in [2usize, 4] {
                for vertex_size in [4usize, 6, 8, 12] {
                    for face_size in [0x14usize, 0x1C] {
                        for with_tail in [true, false] {
                            combinations += 1;
                            if walk_mesh(b, at, vertex_size, face_size, count_width, pre, with_tail)
                                == Some(to)
                            {
                                closes.push(MeshClose {
                                    at,
                                    pre,
                                    count_width,
                                    vertex_size,
                                    face_size,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    closes.sort_by_key(|c| (c.at, c.pre, c.count_width, c.vertex_size, c.face_size));
    MeshProbe {
        payload_len: to - from,
        combinations,
        closes,
    }
}

//
// The COMPLETE layout of the mesh constructor (`FUN_00453ac0`)
//

/// `u32` reads before the vertex count, when `param_5 != 0`.
pub const MESH_PRE_READS: usize = 8;

/// Size of a vertex in the file: `3 × u32` (the engine keeps only the low `i16` and, with
/// `param_5`, does `>> 3`).
pub const MESH_VERTEX_LEN: usize = 12;

/// The 6 `i16` of the box (`min/max` per axis) after the vertices.
pub const MESH_BOUNDS_LEN: usize = 12;

/// Size of a face record with `param_5 != 0` (the car).
pub const MESH_FACE_LEN_5: usize = 0x14;

/// Size of a face record with `param_5 == 0` (the track cells).
pub const MESH_FACE_LEN_0: usize = 0x1C;

/// Size of a record of the object list (`0x24`).
pub const MESH_OBJECT_LEN: usize = 0x24;

/// Size of a face vertex: `1 × u32` + `4 × f32`.
pub const MESH_FACE_VERTEX_LEN: usize = 0x14;

/// How many `i16` are read at the end of the constructor (15 × 2 = 30 B).
pub const MESH_TAIL_SHORTS: usize = 15;

/// A count read by the mesh constructor (for diagnosis).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshCount {
    /// Tag of the field (see the order in [`walk_mesh_layout`]).
    pub tag: char,
    /// Where the count was read.
    pub at: usize,
    /// The value, already with the sign the engine gives it.
    pub value: i64,
}

/// The result of walking the layout of the mesh constructor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshWalk {
    /// Where the walk started.
    pub start: usize,
    /// Where it ended (the offset right after the last read).
    pub end: usize,
    /// `true` for the car body (`param_5 = 1`).
    pub stop5: bool,
    /// The counts read, in order.
    pub counts: Vec<MeshCount>,
}

impl MeshWalk {
    /// The bytes consumed by the walk.
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    /// Is the walk empty (0 bytes)?
    pub fn is_empty(&self) -> bool {
        self.end == self.start
    }

    /// The count with tag `tag`, if it exists.
    pub fn count(&self, tag: char) -> Option<i64> {
        self.counts.iter().find(|c| c.tag == tag).map(|c| c.value)
    }
}

struct MeshCursor<'a> {
    b: &'a [u8],
    p: usize,
    limit: usize,
    counts: Vec<MeshCount>,
}

impl<'a> MeshCursor<'a> {
    fn fits(&self, n: usize) -> bool {
        self.p + n <= self.limit.min(self.b.len())
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        self.fits(n).then(|| {
            self.p += n;
        })
    }

    fn u32(&mut self) -> Option<u32> {
        if !self.fits(4) {
            return None;
        }
        let v = u32_at(self.b, self.p);
        self.p += 4;
        Some(v)
    }

    fn i16(&mut self) -> Option<i16> {
        if !self.fits(2) {
            return None;
        }
        let v = i16::from_le_bytes([self.b[self.p], self.b[self.p + 1]]);
        self.p += 2;
        Some(v)
    }

    fn note(&mut self, tag: char, at: usize, value: i64) {
        self.counts.push(MeshCount { tag, at, value });
    }

    /// Skips `count` records of `size` bytes (checking for overflow).
    fn skip_records(&mut self, count: i64, size: usize) -> Option<()> {
        if count <= 0 {
            return Some(());
        }
        let n = (count as usize).checked_mul(size)?;
        self.skip(n)
    }
}

/// Walks the complete layout of the mesh constructor (`FUN_00453ac0`, `0x453ac0`) from `at` and
/// returns where it ends and the counts.
pub fn walk_mesh_layout(b: &[u8], at: usize, stop5: bool, limit: usize) -> Option<MeshWalk> {
    let mut c = MeshCursor {
        b,
        p: at,
        limit,
        counts: Vec::new(),
    };
    if stop5 {
        c.skip(MESH_PRE_READS * 4)?;
    }
    let n_at = c.p;
    let n_raw = c.u32()?;
    let n = (n_raw as u16) as i16;
    c.note('n', n_at, n as i64);
    if n_raw as u16 == 0 {
        return Some(MeshWalk {
            start: at,
            end: c.p,
            stop5,
            counts: c.counts,
        });
    }
    if n > 0 {
        c.skip_records(n as i64, MESH_VERTEX_LEN)?;
    }
    c.skip(MESH_BOUNDS_LEN)?;
    let m_at = c.p;
    let m_raw = c.u32()?;
    let m = (m_raw as u16) as i16;
    c.note('m', m_at, m as i64);
    if m > 0 {
        let face_len = if stop5 {
            MESH_FACE_LEN_5
        } else {
            MESH_FACE_LEN_0
        };
        c.skip_records(m as i64, face_len)?;
    }
    let k_at = c.p;
    let k_raw = c.u32()?;
    let k = (k_raw as u16) as i16;
    c.note('k', k_at, k as i64);
    if k > 0 {
        c.skip_records(k as i64, MESH_OBJECT_LEN)?;
    }
    let f_at = c.p;
    let c47 = (c.u32()? & 0xFF) as u8;
    c.note('F', f_at, c47 as i64);
    if c47 != 0 {
        c.skip_records(c47 as i64, 8)?;
    }
    let v_at = c.p;
    let c24_raw = c.u32()?;
    let c24 = (c24_raw as u16) as i16;
    c.note('V', v_at, c24 as i64);
    if c24 > 0 {
        c.skip_records(c24 as i64, MESH_FACE_VERTEX_LEN)?;
    }
    let a_at = c.p;
    let c44 = c.u32()?;
    c.note('a', a_at, c44 as i64);
    let b_at = c.p;
    let c48 = c.u32()?;
    c.note('b', b_at, c48 as i64);
    let c_at = c.p;
    let c52 = c.i16()?;
    c.note('c', c_at, c52 as i64);
    if c52 != 0 {
        for _ in 0..c52.max(0) as usize {
            let v = c.i16()?;
            c.skip(4)?;
            if v > 0 {
                c.skip_records(v as i64, 2)?;
            }
        }
    }
    let d_at = c.p;
    let c4c = c.i16()?;
    c.note('d', d_at, c4c as i64);
    if c4c != 0 {
        c.skip_records(c4c as i64, 2)?;
    }
    let e_at = c.p;
    let c4e = c.i16()?;
    c.note('e', e_at, c4e as i64);
    if c4e != 0 {
        if c4c == 0 {
            c.skip_records(c4e as i64, 2)?;
        } else if c4e > 0 {
            c.skip_records(c4e as i64, 1)?;
        }
    }
    let f2_at = c.p;
    let ca = c.i16()?;
    c.note('f', f2_at, ca as i64);
    if ca != 0 {
        c.skip_records(ca as i64, 4)?;
    }
    let g_at = c.p;
    let c50 = c.i16()?;
    c.note('g', g_at, c50 as i64);
    if c50 != 0 {
        c.skip_records(c50 as i64, 4)?;
    }
    c.skip(MESH_TAIL_SHORTS * 2)?;
    Some(MeshWalk {
        start: at,
        end: c.p,
        stop5,
        counts: c.counts,
    })
}

//
// The reader of the body mesh
//

/// Length of the transform before the mesh: 3 position `u32` + 9 `u32` of a 3×3 matrix (`0x30` = 48
/// B). See [`parse_body_transform`].
pub const BODY_TRANSFORM_LEN: usize = 0x30;

/// The 3 `i16` the `CarDesc` branch (`0x45637c`) reads before the mesh.
pub const BODY_PRE_SHORTS: usize = 3;

/// Where the body mesh starts, relative to the start of the `BODY` payload: `0x30` (transform) + `3
/// × 2` (the 3 `i16`).
pub const BODY_MESH_PREFIX: usize = BODY_TRANSFORM_LEN + BODY_PRE_SHORTS * 2;

/// The transform before the body mesh (48 B), read by the branch of type `0x03` (`CarDesc`): 3
/// position `u32` and a 3×3 matrix in 12-bit fixed point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BodyTransform {
    /// The 3 position `u32` (`+0x20`, `+0x24`, `+0x28` of the object).
    pub pos: [i32; 3],
    /// The 3×3 matrix in 12-bit fixed point.
    pub matrix: [[i32; 3]; 3],
}

impl BodyTransform {
    /// The matrix in `f32` (`1.0` = `4096`).
    pub fn matrix_f32(&self) -> [[f32; 3]; 3] {
        self.matrix
            .map(|row| row.map(|v| v as f32 / FIXED_ONE as f32))
    }

    /// Is the matrix the identity (diagonal `4096`, the rest `≈ 0`)? Accepts up to 4 units outside
    /// the diagonal.
    pub fn is_identity(&self) -> bool {
        let mut ok = true;
        for (r, row) in self.matrix.iter().enumerate() {
            for (c, &v) in row.iter().enumerate() {
                if r == c {
                    ok &= v == FIXED_ONE;
                } else {
                    ok &= v.abs() <= 4;
                }
            }
        }
        ok
    }
}

/// Reads the transform of `BODY_TRANSFORM_LEN` bytes that starts at `at`.
pub fn parse_body_transform(b: &[u8], at: usize) -> Option<BodyTransform> {
    if at + BODY_TRANSFORM_LEN > b.len() {
        return None;
    }
    let mut out = BodyTransform::default();
    for (k, p) in out.pos.iter_mut().enumerate() {
        *p = i32_at(b, at + k * 4);
    }
    // The matrix: 9 aligned `u32` after the 3 positions.
    for row in 0..3 {
        for col in 0..3 {
            let o = at + 0x0C + (row * 3 + col) * 4;
            out.matrix[row][col] = i32_at(b, o);
        }
    }
    Some(out)
}

/// A face record of the body (`0x14` = 20 B): `+0x00` = index of the 1st face vertex; `+0x04` = the
/// plane; `+0x0d` = material code and flags; `+0x10` = object/texture index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyFace {
    /// Index of the 1st face vertex in the list.
    pub first: i32,
    /// The plane: 4 `i16` (unit normal in 12 bits + the distance).
    pub plane: [i16; 4],
    /// The two `i32` at `+0x0C` and `+0x10`.
    pub extra: [i32; 2],
}

impl BodyFace {
    /// The plane normal, in `f32` (`1.0` = `4096`).
    pub fn normal(&self) -> [f32; 3] {
        [
            self.plane[0] as f32 / FIXED_ONE as f32,
            self.plane[1] as f32 / FIXED_ONE as f32,
            self.plane[2] as f32 / FIXED_ONE as f32,
        ]
    }

    /// Field `+0x10` of the file (the engine uses it as an index of the object list).
    pub fn index(&self) -> i32 {
        self.extra[1]
    }

    /// The material code of the group: byte `+0x0d` of the record, `& 0x1f`. It is the index of the
    /// material type table.
    pub fn without_cull(&self) -> bool {
        ((self.extra[0] >> 8) & 0x80) != 0
    }

    pub fn code(&self) -> u8 {
        ((self.extra[0] as u32 >> 8) & 0x1f) as u8
    }
}

/// A face vertex (`0x14` = 20 B): `1 × u32` + `4 × f32`. The low 16 bits of the `u32` are the
/// position index, the high 16 the colour index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyFaceVertex {
    /// The raw `u32`: `position | color << 16`.
    pub raw: u32,
    /// As 4 UVs (`u, v, u, v`).
    pub uv: [f32; 4],
}

impl BodyFaceVertex {
    /// The position index (the low 16 bits).
    pub fn position(&self) -> usize {
        (self.raw & 0xFFFF) as usize
    }

    /// The colour index (the high 16 bits).
    pub fn color_index(&self) -> u16 {
        (self.raw >> 16) as u16
    }
}

/// A colour group of `c52` (`object+0xb4` in the engine): a colour `(R,G,B)` and the list of values
/// of the table `+0xc0` it applies to.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorGroup {
    /// The colour `(R, G, B)` of the group.
    pub color: [u8; 3],
    /// The indices of the table `+0xc0` in the list (bit 15 already removed). The list is a stream,
    /// not a set.
    pub indices: Vec<u16>,
    /// The subset of [`ColorGroup::indices`] that had bit 15 set in the file (the calculation
    /// entries; the others are destinations).
    pub lit: Vec<u16>,
    /// The raw list, in file order (bit 15 intact): the only way to reproduce `FUN_0045efc0`
    /// (`0x45efc0`), which walks it in order.
    pub raw_values: Vec<u16>,
}

/// The body mesh of a car, read from the `BODY` (type `0x03`).
#[derive(Debug, Clone, PartialEq)]
pub struct BodyMesh {
    /// Where the mesh starts (the 1st of the 8 `u32` reads).
    pub start: usize,
    /// Where it ends (== the end of the body).
    pub end: usize,
    /// The 8 `u32` reads that only exist with `param_5 != 0`.
    pub pre: [u32; 8],
    /// The vertices (3 `i16`, already with the engine's `>> 3`).
    pub vertices: Vec<[i16; 3]>,
    /// The box: 6 `i16` (`min x`, `max x`, `min y`, `max y`, `min z`, `max z`).
    pub bounds: [i16; 6],
    /// As faces (`m`).
    pub faces: Vec<BodyFace>,
    /// The objects (`k` records of `0x24`).
    pub objects: Vec<[u8; MESH_OBJECT_LEN]>,
    /// The 8 B records (`F`).
    pub list8: Vec<[u8; 8]>,
    /// The face vertices (`V`).
    pub face_vertices: Vec<BodyFaceVertex>,
    /// The colour table per vertex (`+0xc0` of the model object). The size comes from the low `u16`
    /// of `a`/`b`.
    pub colors: Vec<[u8; 3]>,
    /// The colour groups of `c52` (`object+0xb4`), which `FUN_0045efc0` lights every frame.
    pub color_groups: Vec<ColorGroup>,
    /// The block of `c4c`: the `u16` list of the reflection (`object+0xb8`, `FUN_0045e4e0`
    /// `0x45e4e0`), in groups of 3.
    pub c4c: Vec<u16>,
    /// The two `u32` without data (`a`, `b`).
    pub tail_u32: [u32; 2],
    /// The counts of the rest of the layout: `(c, d, e, f, g)`.
    pub rest_counts: [i64; 5],
    /// The 15 final `i16`.
    pub tail_shorts: [i16; MESH_TAIL_SHORTS],
}

impl BodyMesh {
    /// The number of vertices.
    pub fn len(&self) -> usize {
        self.vertices.len()
    }

    /// Does the mesh have no vertices?
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// Vertex `i`, in `f32`.
    pub fn vertex_f32(&self, i: usize) -> Option<[f32; 3]> {
        self.vertices.get(i).map(|v| {
            [
                v[0] as f32 / FIXED_ONE as f32,
                v[1] as f32 / FIXED_ONE as f32,
                v[2] as f32 / FIXED_ONE as f32,
            ]
        })
    }

    /// The vertex colour of index `i` (table `+0xc0`). Outside the table it returns black, like the
    /// engine, which allocates it zeroed.
    pub fn color(&self, i: u16) -> [u8; 3] {
        self.colors.get(i as usize).copied().unwrap_or([0, 0, 0])
    }

    /// The triangles of the mesh: `(3 positions, normal, the 3 UVs, color, index)`. Faces with 4
    /// corners give 2 triangles.
    pub fn triangles(&self) -> Vec<BodyTriangle> {
        let mut out = Vec::new();
        for f in &self.faces {
            if f.first < 0 {
                continue;
            }
            let first = f.first as usize;
            let Some(fv) = self.face_vertices.get(first..first + 3) else {
                continue;
            };
            let mut pos = [[0f32; 3]; 3];
            let mut uv = [[0f32; 2]; 3];
            let mut colors = [[0u8; 3]; 3];
            let mut color_indices = [0u16; 3];
            let mut vertices = [0u16; 3];
            let mut ok = true;
            for (k, v) in fv.iter().enumerate() {
                match self.vertex_f32(v.position()) {
                    Some(p) => pos[k] = p,
                    None => {
                        ok = false;
                        break;
                    }
                }
                uv[k] = [v.uv[0], v.uv[1]];
                colors[k] = self.color(v.color_index());
                color_indices[k] = v.color_index();
                vertices[k] = v.position() as u16;
            }
            if !ok {
                continue;
            }
            out.push(BodyTriangle {
                positions: pos,
                normal: f.normal(),
                distance: f.plane[3] as f32 / FIXED_ONE as f32,
                uvs: uv,
                color_index: fv[0].color_index(),
                color_indices,
                index: f.index(),
                code: f.code(),
                without_cull: f.without_cull(),
                colors,
                vertices,
            });
        }
        out
    }

    /// The faces with the corners the file stores (3 or 4), in the order and with the discards of
    /// [`BodyMesh::triangles`].
    pub fn faces_with_corners(&self) -> Vec<BodyQuad> {
        let mut out = Vec::with_capacity(self.faces.len());
        let total = self.face_vertices.len();
        for (i, f) in self.faces.iter().enumerate() {
            if f.first < 0 {
                continue;
            }
            let first = f.first as usize;
            let end = self
                .faces
                .get(i + 1)
                .map(|g| g.first)
                .filter(|g| *g >= 0)
                .map(|g| g as usize)
                .filter(|g| *g > first)
                .unwrap_or(total)
                .min(total);
            let n = end.saturating_sub(first).clamp(3, 4);
            let Some(fv) = self.face_vertices.get(first..first + n) else {
                continue;
            };
            let mut corners: Vec<([f32; 3], [f32; 2], u16, [u8; 3], u16)> = Vec::with_capacity(n);
            for v in fv {
                match self.vertex_f32(v.position()) {
                    Some(p) => corners.push((
                        p,
                        [v.uv[0], v.uv[1]],
                        v.color_index(),
                        self.color(v.color_index()),
                        v.position() as u16,
                    )),
                    None => break,
                }
            }
            if corners.len() < 3 {
                continue;
            }
            let tri = |a: usize, b: usize, c: usize| BodyTriangle {
                positions: [corners[a].0, corners[b].0, corners[c].0],
                normal: f.normal(),
                distance: f.plane[3] as f32 / FIXED_ONE as f32,
                uvs: [corners[a].1, corners[b].1, corners[c].1],
                color_index: corners[a].2,
                color_indices: [corners[a].2, corners[b].2, corners[c].2],
                index: f.index(),
                code: f.code(),
                without_cull: f.without_cull(),
                colors: [corners[a].3, corners[b].3, corners[c].3],
                vertices: [corners[a].4, corners[b].4, corners[c].4],
            };
            out.push(BodyQuad {
                triangle: tri(0, 1, 2),
                second: (corners.len() == 4).then(|| tri(0, 2, 3)),
            });
        }
        out
    }

    /// The box (minimum and maximum) of the positions, in `f32`.
    pub fn bounds_f32(&self) -> ([f32; 3], [f32; 3]) {
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for i in 0..self.vertices.len() {
            if let Some(p) = self.vertex_f32(i) {
                for k in 0..3 {
                    mn[k] = mn[k].min(p[k]);
                    mx[k] = mx[k].max(p[k]);
                }
            }
        }
        (mn, mx)
    }
}

/// A face with the corners the file stores (3 or 4), from [`BodyMesh::faces_with_corners`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyQuad {
    /// The triangle `(0,1,2)`.
    pub triangle: BodyTriangle,
    /// The triangle `(0,2,3)`, only with 4 corners.
    pub second: Option<BodyTriangle>,
}

/// A triangle ready to draw, from [`BodyMesh::triangles`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyTriangle {
    /// The 3 positions.
    pub positions: [[f32; 3]; 3],
    /// The plane normal.
    pub normal: [f32; 3],
    /// The plane distance: the 4th `i16` of field `+0x04`, in `f32`. The engine uses it for the
    /// back-face test.
    pub distance: f32,
    /// As 3 UVs.
    pub uvs: [[f32; 2]; 3],
    /// The colour index of the 1st face vertex.
    pub color_index: u16,
    /// The 3 colour indices (one per corner), with which the engine indexes the table `+0xc0` per
    /// vertex.
    pub color_indices: [u16; 3],
    /// Field `+0x10` of the face (texture/object index).
    pub index: i32,
    /// The material code of the face (`+0xd & 0x1f`, see [`BodyFace::code`]).
    pub code: u8,
    /// Bit `+0xd & 0x80` = no culling: `CullModelGroups` (`0x459f20`) always draws these faces,
    /// without testing the plane.
    pub without_cull: bool,
    /// The colour per vertex (one per face point), read from the table `+0xc0`.
    pub colors: [[u8; 3]; 3],
    /// The model vertex of each corner (the index in the pool `+0x54`): the damage deformation
    /// applies to it.
    pub vertices: [u16; 3],
}

/// Reads the body mesh that starts at `at` and ends at `limit`: the complete reader of the mesh
/// constructor (`FUN_00453ac0`) with `param_5 = 1`.
pub fn parse_body_mesh(b: &[u8], at: usize, limit: usize) -> Option<BodyMesh> {
    let mut c = MeshCursor {
        b,
        p: at,
        limit,
        counts: Vec::new(),
    };
    let mut pre = [0u32; MESH_PRE_READS];
    for p in pre.iter_mut() {
        *p = c.u32()?;
    }
    let n_at = c.p;
    let n_raw = c.u32()?;
    let n = (n_raw as u16) as i16;
    c.note('n', n_at, n as i64);
    if n_raw as u16 == 0 {
        return None;
    }
    let mut vertices = Vec::new();
    if n > 0 {
        vertices.reserve(n as usize);
        for _ in 0..n {
            let mut v = [0i16; 3];
            for x in v.iter_mut() {
                let raw = c.u32()?;
                *x = ((raw as u16) as i16) >> 3;
            }
            vertices.push(v);
        }
    }
    let mut bounds = [0i16; MESH_BOUNDS_LEN / 2];
    for s in bounds.iter_mut() {
        *s = c.i16()?;
    }
    let m_at = c.p;
    let m_raw = c.u32()?;
    let m = (m_raw as u16) as i16;
    c.note('m', m_at, m as i64);
    let mut faces = Vec::new();
    if m > 0 {
        faces.reserve(m as usize);
        for _ in 0..m {
            let first = c.u32()? as i32;
            let mut plane = [0i16; 4];
            for s in plane.iter_mut() {
                *s = c.i16()?;
            }
            let extra = [c.u32()? as i32, c.u32()? as i32];
            faces.push(BodyFace {
                first,
                plane,
                extra,
            });
        }
    }
    let k_at = c.p;
    let k_raw = c.u32()?;
    let k = (k_raw as u16) as i16;
    c.note('k', k_at, k as i64);
    let mut objects = Vec::new();
    if k > 0 {
        objects.reserve(k as usize);
        for _ in 0..k {
            let mut raw = [0u8; MESH_OBJECT_LEN];
            for byte in raw.iter_mut() {
                *byte = c.b[c.p];
                c.skip(1)?;
            }
            objects.push(raw);
        }
    }
    let f_at = c.p;
    let c47 = (c.u32()? & 0xFF) as u8;
    c.note('F', f_at, c47 as i64);
    let mut list8 = Vec::new();
    if c47 != 0 {
        list8.reserve(c47 as usize);
        for _ in 0..c47 {
            let mut raw = [0u8; 8];
            for byte in raw.iter_mut() {
                *byte = c.b[c.p];
                c.skip(1)?;
            }
            list8.push(raw);
        }
    }
    let v_at = c.p;
    let c24_raw = c.u32()?;
    let c24 = (c24_raw as u16) as i16;
    c.note('V', v_at, c24 as i64);
    let mut face_vertices = Vec::new();
    if c24 > 0 {
        face_vertices.reserve(c24 as usize);
        for _ in 0..c24 {
            let raw = c.u32()?;
            let mut uv = [0f32; 4];
            for u in uv.iter_mut() {
                *u = f32_at(c.b, c.p);
                if !c.fits(4) {
                    return None;
                }
                c.p += 4;
            }
            face_vertices.push(BodyFaceVertex { raw, uv });
        }
    }
    let a = c.u32()?;
    let bb = c.u32()?;
    // The colour table (`+0xc0`): the low `u16` of `b` gives its size (the engine allocates `size ×
    // 4`, zeroed).
    let n_colors = (bb & 0xFFFF) as usize;
    let mut colors = vec![[0u8; 3]; n_colors];
    let c_at = c.p;
    let c52 = c.i16()?;
    c.note('c', c_at, c52 as i64);
    // The colour groups of `c52`: `i16 n` + `R,G,B` + the flag (read and discarded, like the engine
    // at `0x4544f5`) + `n` `u16` indices.
    let mut color_groups: Vec<ColorGroup> = Vec::new();
    if c52 > 0 {
        color_groups.reserve(c52 as usize);
        for _ in 0..c52 as usize {
            let n = c.i16()?;
            if !c.fits(4) {
                return None;
            }
            let color = [c.b[c.p], c.b[c.p + 1], c.b[c.p + 2]];
            c.skip(4)?;
            let n = n.max(0) as usize;
            let mut indices = Vec::with_capacity(n);
            let mut lit = Vec::new();
            let mut raw_values = Vec::with_capacity(n);
            for _ in 0..n {
                let raw_value = c.i16()? as u16;
                let value = raw_value & 0x7FFF;
                indices.push(value);
                raw_values.push(raw_value);
                if raw_value & 0x8000 != 0 {
                    // Bit 15: a calculation entry of `FUN_0045efc0` (`0x45efc0`): normal `value`
                    // gives the lit colour the next entries receive.
                    lit.push(value);
                }
            }
            color_groups.push(ColorGroup {
                color,
                indices,
                lit,
                raw_values,
            });
        }
    }
    let d_at = c.p;
    let c4c = c.i16()?;
    c.note('d', d_at, c4c as i64);
    // The block of `c4c` (`object+0xb8`): the recipe of the reflection (`FUN_0045e4e0`,
    // `0x45e4e0`).
    let mut data_c4c: Vec<u16> = Vec::new();
    if c4c > 0 {
        data_c4c.reserve(c4c as usize);
        for _ in 0..c4c as usize {
            data_c4c.push(c.i16()? as u16);
        }
    }
    let e_at = c.p;
    let c4e = c.i16()?;
    c.note('e', e_at, c4e as i64);
    if c4c == 0 {
        c.skip_records(c4e as i64, 2)?;
    } else if c4e > 0 {
        c.skip_records(c4e as i64, 1)?;
    }
    let f2_at = c.p;
    let ca = c.i16()?;
    c.note('f', f2_at, ca as i64);
    // The colour block: `ca` entries of 4 B `(R, G, B, index)`; the entry says where the colour
    // goes in the table (`FUN_00455540`).
    if ca > 0 {
        for _ in 0..ca as usize {
            let r = *c.b.get(c.p)?;
            let g = *c.b.get(c.p + 1)?;
            let bb_ = *c.b.get(c.p + 2)?;
            let idx = *c.b.get(c.p + 3)?;
            c.skip(4)?;
            if let Some(slot) = colors.get_mut(idx as usize) {
                *slot = [r, g, bb_];
            }
        }
    }
    let g_at = c.p;
    let c50 = c.i16()?;
    c.note('g', g_at, c50 as i64);
    c.skip_records(c50 as i64, 4)?;
    let mut tail_shorts = [0i16; MESH_TAIL_SHORTS];
    for s in tail_shorts.iter_mut() {
        *s = c.i16()?;
    }
    if c.p != limit {
        return None;
    }
    Some(BodyMesh {
        start: at,
        end: c.p,
        pre,
        vertices,
        bounds,
        faces,
        objects,
        list8,
        face_vertices,
        colors,
        color_groups,
        c4c: data_c4c,
        tail_u32: [a, bb],
        rest_counts: [c52 as i64, c4c as i64, c4e as i64, ca as i64, c50 as i64],
        tail_shorts,
    })
}

/// Reads the mesh of the `BODY` of a car: the transform (`0x30`), the 3 `i16` and the mesh. Returns
/// `None` if the layout does not close.
pub fn parse_car_body(b: &[u8], rec: &BodyRecord) -> Option<(BodyTransform, BodyMesh)> {
    let (from, to) = car_payload_range(b, rec);
    let transform = parse_body_transform(b, from)?;
    let at = from + BODY_MESH_PREFIX;
    let mesh = parse_body_mesh(b, at, to)?;
    Some((transform, mesh))
}

//
// Tests (without the real file)
//

#[cfg(test)]
mod tests {
    use super::*;

    fn build_part(number: u64, name: &str, lat: i32, lon: i32) -> Vec<u8> {
        let mut p = vec![0u8; WHEEL_PART_LEN];
        p[..8].copy_from_slice(&number.to_le_bytes());
        p[WHEEL_GENRE_OFF] = WHEEL_GENRE;
        p[WHEEL_NAME_OFF..WHEEL_NAME_OFF + name.len()].copy_from_slice(name.as_bytes());
        p[WHEEL_TYPE_OFF] = WHEEL_TYPE;
        let d = WHEEL_DATA_OFF;
        p[d..d + 4].copy_from_slice(&lat.to_le_bytes());
        p[d + 8..d + 12].copy_from_slice(&lon.to_le_bytes());
        for off in W_SCALE {
            p[d + off..d + off + 4].copy_from_slice(&FIXED_ONE.to_le_bytes());
        }
        for (k, off) in W_UVS.iter().enumerate() {
            p[d + off..d + off + 4].copy_from_slice(&(0.25 * (k as f32 + 1.0)).to_le_bytes());
        }
        p[d + W_TAG..d + W_TAG + 4].copy_from_slice(&TAG_E2.to_le_bytes());
        p
    }

    #[test]
    fn parses_a_synthetic_wheel_part_and_closes() {
        let mut b = vec![0u8; 16];
        b.extend_from_slice(&build_part(1, "FLWHEEL", 136, 207));
        let p = parse_wheel_part(&b, 16).expect("it should be a part");
        assert_eq!(p.number, 1);
        assert_eq!(p.name, "FLWHEEL");
        assert_eq!(p.lateral(), 136);
        assert_eq!(p.longitudinal(), 207);
        assert_eq!(p.scales(), [FIXED_ONE; 3]);
        assert_eq!(p.tag(), TAG_E2);
        assert!(p.is_canonical());
        assert_eq!(p.side(), Some("left"));
        assert_eq!(p.axle(), Some("front"));
    }

    #[test]
    fn finds_the_four_parts_at_a_step_of_146() {
        let mut b = vec![0u8; 32];
        for (k, name) in WHEEL_NAMES.iter().enumerate() {
            b.extend_from_slice(&build_part(k as u64 + 1, name, 100, 200));
        }
        assert_eq!(b.len(), 32 + 4 * WHEEL_PART_LEN);
        let parts = find_wheel_parts(&b, 32, b.len());
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[3].offset, 32 + 3 * WHEEL_PART_LEN);
        let inv = wheel_invariants(&parts, b.len());
        assert_eq!(inv.parts, 4);
        assert_eq!(inv.canonical, 4);
        assert_eq!(inv.numbers_are_1_4, 1);
        assert_eq!(inv.names_are_4, 1);
        assert_eq!(inv.step_is_146, 1);
    }

    #[test]
    fn refuses_a_block_that_is_not_a_part() {
        let b = vec![0x5Au8; WHEEL_PART_LEN];
        match parse_wheel_part(&b, 0) {
            Err(BodyError::NotAWheelPart { .. }) => {}
            other => panic!("expected NotAWheelPart, got {other:?}"),
        }
    }

    #[test]
    fn body_record_payload_starts_at_name_plus_0x21() {
        let mut b = vec![0u8; 0x60];
        b[8] = WHEEL_GENRE;
        b[9..13].copy_from_slice(b"BODY");
        b[9 + BODY_TYPE_OFF] = BODY_TYPE;
        let rec = parse_body(&b, 9, b.len()).expect("it should be a BODY");
        assert_eq!(rec.genre, WHEEL_GENRE);
        assert_eq!(rec.kind, BODY_TYPE);
        assert_eq!(rec.payload_offset, 9 + 0x21);
        assert_eq!(rec.payload_len(), b.len() - (9 + 0x21));
    }

    #[test]
    fn body_header_must_have_the_three_4096() {
        let mut b = vec![0u8; 0x80];
        b[1] = WHEEL_GENRE;
        b[2..6].copy_from_slice(b"BODY");
        b[2 + BODY_TYPE_OFF] = BODY_TYPE;
        let rec = parse_body(&b, 2, b.len()).unwrap();
        assert!(!body_header_matches_wheel(&b, &rec), "without the 4096s");
        for off in [0x0Cusize, 0x1C, 0x2C] {
            let p = rec.payload_offset + off;
            b[p..p + 4].copy_from_slice(&FIXED_ONE.to_le_bytes());
        }
        assert!(body_header_matches_wheel(&b, &rec));
    }

    fn build_mesh(n: i32, m: i32, _faces: i32, vertices: i32) -> Vec<u8> {
        fn i16s(b: &mut Vec<u8>, v: i16, k: usize) {
            for _ in 0..k {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        let mut b: Vec<u8> = Vec::new();
        for k in 0..MESH_PRE_READS as u32 {
            b.extend_from_slice(&(k * 10).to_le_bytes());
        }
        b.extend_from_slice(&n.to_le_bytes());
        for k in 0..n {
            for v in [100 + k * 8, -200, 300] {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        i16s(&mut b, -160, 6);
        b.extend_from_slice(&m.to_le_bytes());
        for k in 0..m {
            b.extend_from_slice(&(k * 3).to_le_bytes()); // first
            i16s(&mut b, 4096, 4);
            b.extend_from_slice(&0i32.to_le_bytes());
            b.extend_from_slice(&(k % 2).to_le_bytes());
        }
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&vertices.to_le_bytes());
        for k in 0..vertices as u32 {
            b.extend_from_slice(&((k % n as u32) & 0xFFFF).to_le_bytes());
            for u in [0.0f32, 0.25, 0.0, 0.25] {
                b.extend_from_slice(&u.to_le_bytes());
            }
        }
        b.extend_from_slice(&0u32.to_le_bytes()); // a
        b.extend_from_slice(&0u32.to_le_bytes()); // b
        i16s(&mut b, 0, 1);
        i16s(&mut b, 0, 1); // d (c4c)
        i16s(&mut b, 0, 1); // e (c4e)
        i16s(&mut b, 0, 1); // f (ca)
        i16s(&mut b, 0, 1); // g (c50)
        i16s(&mut b, 7, MESH_TAIL_SHORTS);
        b
    }

    #[test]
    fn reads_a_synthetic_car_mesh() {
        let b = build_mesh(3, 2, 2, 6);
        let end = b.len();
        let w = walk_mesh_layout(&b, 0, true, end).expect("the walk closes");
        assert_eq!(w.end, end);
        assert_eq!(w.count('n'), Some(3));
        assert_eq!(w.count('m'), Some(2));
        assert_eq!(w.count('k'), Some(0));
        assert_eq!(w.count('V'), Some(6));
        assert_eq!(w.count('c'), Some(0));
        assert_eq!(w.len(), end);

        let mesh = parse_body_mesh(&b, 0, end).expect("the mesh is read");
        assert_eq!(mesh.pre, [0, 10, 20, 30, 40, 50, 60, 70]);
        // `>> 3`: 100/8 = 12 · -200/8 = -25 · 300/8 = 37.
        assert_eq!(mesh.vertices, [[12, -25, 37], [13, -25, 37], [14, -25, 37]]);
        assert_eq!(mesh.bounds, [-160; 6]);
        assert_eq!(mesh.faces.len(), 2);
        assert_eq!(mesh.faces[1].index(), 1);
        assert_eq!(mesh.faces[0].first, 0);
        assert_eq!(mesh.faces[1].first, 3);
        assert_eq!(mesh.face_vertices.len(), 6);
        assert_eq!(mesh.face_vertices[3].position(), 0);
        assert_eq!(mesh.tail_shorts, [7; MESH_TAIL_SHORTS]);
        assert_eq!(mesh.end - mesh.start, end);
        assert!(!mesh.is_empty());
        let tris = mesh.triangles();
        assert_eq!(tris.len(), 2, "2 faces of 3 vertices");
        assert_eq!(
            tris[0].positions[0],
            [
                12.0 / FIXED_ONE as f32,
                -25.0 / FIXED_ONE as f32,
                37.0 / FIXED_ONE as f32
            ]
        );
        assert!((tris[0].normal[1] - 1.0).abs() < 1e-6, "plane normal");
        assert_eq!(tris[1].index, 1);
        let (mn, mx) = mesh.bounds_f32();
        assert!(mn[0] < mx[0]);
    }

    #[test]
    fn to_zero_vertex_count_ends_the_mesh() {
        let mut b = vec![0u8; MESH_PRE_READS * 4 + 4];
        b[MESH_PRE_READS * 4..].copy_from_slice(&0u32.to_le_bytes());
        let end = b.len();
        let w = walk_mesh_layout(&b, 0, true, end).unwrap();
        assert_eq!(w.end, end);
        assert_eq!(w.count('n'), Some(0));
        assert_eq!(w.count('m'), None);
        assert!(
            parse_body_mesh(&b, 0, end).is_none(),
            "without vertices there is no mesh"
        );
    }

    #[test]
    fn reads_the_body_transform_as_nine_u32() {
        let mut b = vec![0u8; BODY_TRANSFORM_LEN + 4];
        for (k, v) in [-9i32, 121, 279].iter().enumerate() {
            b[k * 4..k * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        for k in [0usize, 4, 8] {
            let o = 0x0C + k * 4;
            b[o..o + 4].copy_from_slice(&FIXED_ONE.to_le_bytes());
        }
        b[0x28..0x2C].copy_from_slice(&(-1i32).to_le_bytes());
        let tr = parse_body_transform(&b, 0).expect("the transform is read");
        assert_eq!(tr.pos, [-9, 121, 279]);
        assert_eq!(tr.matrix[0], [FIXED_ONE, 0, 0]);
        assert_eq!(tr.matrix[1], [0, FIXED_ONE, 0]);
        assert_eq!(tr.matrix[2], [0, -1, FIXED_ONE]);
        assert!(tr.is_identity(), "-1/4096 is still the identity");
        b[0x0C..0x10].copy_from_slice(&0i32.to_le_bytes());
        assert!(!parse_body_transform(&b, 0).unwrap().is_identity());
    }

    #[test]
    fn reads_the_wheel_position_and_matrix() {
        let mut b = vec![0u8; 16];
        b.extend_from_slice(&build_part(1, "FLWHEEL", 136, 207));
        let mut p = parse_wheel_part(&b, 16).expect("the wheel is read");
        p.data[W_HEIGHT..W_HEIGHT + 4].copy_from_slice(&(-33i32).to_le_bytes());
        assert_eq!(p.position(), [136, -33, 207]);
        assert!(p.matrix_is_identity(), "the 4096 scales are the diagonal");
        p.data[W_MATRIX + 4..W_MATRIX + 8].copy_from_slice(&100i32.to_le_bytes());
        assert!(!p.matrix_is_identity());
    }
}
