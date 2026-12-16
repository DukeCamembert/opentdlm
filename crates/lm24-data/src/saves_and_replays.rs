//! Records, saves and snapshots: the parts of `.rec`/`hi.dat` and `.sav` that [`crate::rec`] and
//! [`crate::sav`] do not cover, the race snapshot (`.lmp`/`.lma`) and the start of the replay
//! (`.rac`). Read only.
//!
//! A snapshot is a `0x1B8`-byte header, the car indices, 18 session fields and one state block per
//! car, in the order in which `FUN_0042d0d0` writes them.

use std::fmt;
use std::path::Path;


//
// .rec: the 6 categories and the 2 extra times
//

//
// .sav: the tail (the extra offers)
//

/// Offset of the 3 flags of extra offers inside the tail (`block 2 + 0x2EFE4` = `0x1024e1c4`).
pub const TAIL_OFFER_FLAGS_OFFSET: usize = 0x34C;

/// How many flags of extra offers there are (read by `FUN_100201c0`).
pub const TAIL_OFFER_FLAG_COUNT: usize = 3;

/// The 3 flags of extra offers at the end of the tail (`0x1024e1c4/1c8/1cc`). `None` if the tail is
/// short.
pub fn tail_offer_flags(tail: &[u8]) -> Option<[u32; TAIL_OFFER_FLAG_COUNT]> {
    let end = TAIL_OFFER_FLAGS_OFFSET + TAIL_OFFER_FLAG_COUNT * 4;
    if tail.len() < end {
        return None;
    }
    let mut out = [0u32; TAIL_OFFER_FLAG_COUNT];
    for (i, v) in out.iter_mut().enumerate() {
        let off = TAIL_OFFER_FLAGS_OFFSET + i * 4;
        *v = u32::from_le_bytes(tail[off..off + 4].try_into().unwrap());
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// .lmp / .lma — o snapshot
// ---------------------------------------------------------------------------

/// Size of the header of the `.lmp`/`.lma` (a fixed block at `0x6c77d0`).
pub const LMP_HEADER_SIZE: usize = 0x1B8;

/// The `0x1B8` bytes of the header.
#[derive(Debug, Clone)]
pub struct SnapshotHeader {
    bytes: [u8; LMP_HEADER_SIZE],
}

impl SnapshotHeader {
    /// The raw `0x1B8` bytes.
    pub fn raw(&self) -> &[u8; LMP_HEADER_SIZE] {
        &self.bytes
    }

    /// The `u32` at the given offset (the caller guarantees it fits).
    pub fn u32_at(&self, offset: usize) -> u32 {
        u32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap())
    }

    /// The session type (`+0x04`).
    pub fn session_type(&self) -> u32 {
        self.u32_at(0x004)
    }

    /// The track number (`+0x08`).
    pub fn track(&self) -> u32 {
        self.u32_at(0x008)
    }

    /// The number of cars (`+0x0C`), equal to the number of car indices that follow.
    pub fn car_count(&self) -> u32 {
        self.u32_at(0x00C)
    }
}

/// A field of the session state stream (after the header).
#[derive(Debug, Clone, Copy)]
pub struct StreamField {
    /// Offset in the car in memory: the order defines the file.
    pub car_offset: usize,
    /// Size, in bytes.
    pub size: usize,
    /// Short name.
    pub name: &'static str,
}

/// The 18 session state fields, in the order in which `FUN_0042d0d0` writes/reads them (after the
/// `0x1B8` header).
pub const LMP_SESSION_FIELDS: &[StreamField] = &[
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "framecounter_DAT_004bc828",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_004bcf64",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_004bd980",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_00a281bc",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_00a281c4",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_00a281e0",
    },
    StreamField {
        car_offset: 0x0,
        size: 2,
        name: "DAT_00a281de",
    },
    StreamField {
        car_offset: 0x0,
        size: 2,
        name: "DAT_00a281dc",
    },
    StreamField {
        car_offset: 0x0,
        size: 2,
        name: "DAT_00a281d4",
    },
    StreamField {
        car_offset: 0x0,
        size: 1,
        name: "rain_DAT_00706268",
    },
    StreamField {
        car_offset: 0x0,
        size: 1,
        name: "weather_DAT_006fd856",
    },
    StreamField {
        car_offset: 0x0,
        size: 1,
        name: "DAT_006fe1de",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "time_of_day_DAT_006c1ab0",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_00706264",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_006c1a94",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_006c1a9c",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_004bd960",
    },
    StreamField {
        car_offset: 0x0,
        size: 4,
        name: "DAT_004bd3ec",
    },
];

/// The 31 fields per car, in the order of `FUN_0042d0d0` (plus the 4 wheels). `car_offset` is the
/// offset inside the car in memory.
pub const LMP_CAR_FIELDS: &[StreamField] = &[
    StreamField {
        car_offset: 0x1EA0,
        size: 4,
        name: "state_bits",
    },
    StreamField {
        car_offset: 0x2094,
        size: 4,
        name: "engine_temp_2094",
    },
    StreamField {
        car_offset: 0x2090,
        size: 4,
        name: "fuel_2090",
    },
    StreamField {
        car_offset: 0x1E98,
        size: 4,
        name: "field_1e98",
    },
    StreamField {
        car_offset: 0x25E5,
        size: 1,
        name: "finished",
    },
    StreamField {
        car_offset: 0x0512,
        size: 1,
        name: "flag_512",
    },
    StreamField {
        car_offset: 0x0514,
        size: 1,
        name: "flag_514",
    },
    StreamField {
        car_offset: 0x20B0,
        size: 4,
        name: "brakes_20b0",
    },
    StreamField {
        car_offset: 0x1EA4,
        size: 4,
        name: "field_1ea4",
    },
    StreamField {
        car_offset: 0x1EA8,
        size: 4,
        name: "field_1ea8",
    },
    StreamField {
        car_offset: 0x2180,
        size: 4,
        name: "tyres_2180",
    },
    StreamField {
        car_offset: 0x1EAC,
        size: 4,
        name: "field_1eac",
    },
    StreamField {
        car_offset: 0x2534,
        size: 4,
        name: "lap",
    },
    StreamField {
        car_offset: 0x253C,
        size: 4,
        name: "gates_in_lap",
    },
    StreamField {
        car_offset: 0x2538,
        size: 4,
        name: "gates_discounted",
    },
    StreamField {
        car_offset: 0x2540,
        size: 4,
        name: "time_gate_0",
    },
    StreamField {
        car_offset: 0x2544,
        size: 0xC,
        name: "times_gate_1_3",
    },
    StreamField {
        car_offset: 0x2550,
        size: 4,
        name: "distance_in_lap",
    },
    StreamField {
        car_offset: 0x264C,
        size: 4,
        name: "distance_total",
    },
    StreamField {
        car_offset: 0x2558,
        size: 4,
        name: "race_position",
    },
    StreamField {
        car_offset: 0x0540,
        size: 4,
        name: "track_node",
    },
    StreamField {
        car_offset: 0x0018,
        size: 0xC,
        name: "position_xyz",
    },
    StreamField {
        car_offset: 0x00A4,
        size: 0x24,
        name: "matrix_3x3",
    },
    StreamField {
        car_offset: 0x25D4,
        size: 4,
        name: "recovery_timer",
    },
    StreamField {
        car_offset: 0x25DC,
        size: 4,
        name: "recovery_counter",
    },
    StreamField {
        car_offset: 0x25E4,
        size: 1,
        name: "recovery_pending",
    },
    StreamField {
        car_offset: 0x25E6,
        size: 1,
        name: "flag_25e6",
    },
    StreamField {
        car_offset: 0x1EB8,
        size: 4,
        name: "phase_1eb8",
    },
    StreamField {
        car_offset: 0x1EB4,
        size: 4,
        name: "angle_1eb4",
    },
    StreamField {
        car_offset: 0x1EC4,
        size: 1,
        name: "flag_1ec4",
    },
    StreamField {
        car_offset: 0x1EB0,
        size: 4,
        name: "field_1eb0",
    },
];

/// How many dwords are stored per wheel.
pub const LMP_WHEEL_DWORDS: usize = 5;

/// Size, in bytes, of the state block of a car (31 fields + 4 wheels).
pub const LMP_CAR_BLOCK_SIZE: usize = 0xEA; // 234

/// The two extra blocks of the player's car (`car+0x1cc` and `car+0x1fc`), written only when the
/// vtable test at `0x42d61x` passes.
pub const LMP_PLAYER_EXTRA_SIZE: usize = 0x30;

/// Error opening/parsing a `.lmp`/`.lma`.
#[derive(Debug)]
pub enum SnapshotError {
    /// Input/output failure.
    Io(std::io::Error),
    /// The file is shorter than the minimum (`0x1B8`).
    TooShort { min: usize, got: usize },
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SnapshotError::Io(e) => write!(f, "I/O error: {e}"),
            SnapshotError::TooShort { min, got } => {
                write!(f, "snapshot with {got} bytes; the header has {min}")
            }
        }
    }
}

impl From<std::io::Error> for SnapshotError {
    fn from(e: std::io::Error) -> Self {
        SnapshotError::Io(e)
    }
}

impl std::error::Error for SnapshotError {}

/// A race snapshot (`.lmp`/`.lma`). The file size varies: header + car indices + session fields +
/// one state block per car.
#[derive(Debug, Clone)]
pub struct Snapshot {
    header: SnapshotHeader,
    session_state: Vec<u8>,
    car_indices: Vec<u32>,
    cars: Vec<Value>,
    rest: Vec<u8>,
}

/// A block of values: the `size` bytes of each field, in table order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    /// The fields, one per entry of the table that produced them.
    pub fields: Vec<Vec<u8>>,
}

impl Value {
    /// Field `i` as a little-endian `u32` (if it has exactly 4 bytes).
    pub fn u32_at(&self, i: usize) -> Option<u32> {
        let b = self.fields.get(i)?;
        (b.len() == 4).then(|| u32::from_le_bytes(b[..4].try_into().unwrap()))
    }
}

impl Snapshot {
    /// Reads a `.lmp`/`.lma` of the installation at run time.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SnapshotError> {
        Self::from_bytes(std::fs::read(path)?)
    }

    /// Parses bytes already in memory.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, SnapshotError> {
        if data.len() < LMP_HEADER_SIZE {
            return Err(SnapshotError::TooShort {
                min: LMP_HEADER_SIZE,
                got: data.len(),
            });
        }
        let mut bytes = [0u8; LMP_HEADER_SIZE];
        bytes.copy_from_slice(&data[..LMP_HEADER_SIZE]);
        let header = SnapshotHeader { bytes };

        let mut pos = LMP_HEADER_SIZE;
        let session_size: usize = LMP_SESSION_FIELDS.iter().map(|f| f.size).sum();
        let session_state = take(&data, pos, session_size);
        pos += session_size;

        // One car index per car of the session.
        let count = header.car_count() as usize;
        let mut car_indices = Vec::with_capacity(count);
        for _ in 0..count {
            if pos + 4 > data.len() {
                break;
            }
            car_indices.push(u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()));
            pos += 4;
        }

        // One state block per car (in the order of the pointer table).
        let mut cars = Vec::with_capacity(car_indices.len());
        for _ in 0..car_indices.len() {
            if pos + LMP_CAR_BLOCK_SIZE > data.len() {
                break;
            }
            cars.push(parse_block(&data, pos, LMP_CAR_FIELDS));
            // Only the 31 fields (154 B): `LMP_CAR_BLOCK_SIZE` (0xEA = 234) includes the 4 wheels,
            // which are read next.
            pos += LMP_CAR_FIELDS.iter().map(|f| f.size).sum::<usize>();
            // The 4 wheels, always right after.
            for _ in 0..4 {
                let wheel = [
                    StreamField {
                        car_offset: 0x0C,
                        size: 4,
                        name: "w_c",
                    },
                    StreamField {
                        car_offset: 0x10,
                        size: 4,
                        name: "w_10",
                    },
                    StreamField {
                        car_offset: 0x14,
                        size: 4,
                        name: "w_14",
                    },
                    StreamField {
                        car_offset: 0x18,
                        size: 4,
                        name: "w_18",
                    },
                    StreamField {
                        car_offset: 0x1C,
                        size: 4,
                        name: "w_1c",
                    },
                ];
                if pos + 20 > data.len() {
                    break;
                }
                let v = parse_block(&data, pos, &wheel);
                if let Some(last) = cars.last_mut() {
                    last.fields.extend(v.fields);
                }
                pos += 20;
            }
        }

        let rest = data[pos.min(data.len())..].to_vec();
        Ok(Snapshot {
            header,
            session_state,
            car_indices,
            cars,
            rest,
        })
    }

    /// The `0x1B8` header.
    pub fn header(&self) -> &SnapshotHeader {
        &self.header
    }

    /// The bytes of the session state stream (the sum of [`LMP_SESSION_FIELDS`] = 57).
    pub fn session_state(&self) -> &[u8] {
        &self.session_state
    }

    /// The indices of the cars in the global table (`DAT_004bd410`, step `0x18`).
    pub fn car_indices(&self) -> &[u32] {
        &self.car_indices
    }

    /// The state blocks of the cars, in that order.
    pub fn cars(&self) -> &[Value] {
        &self.cars
    }

    /// What is left at the end of the file (the two `0x30` blocks of the player's car, when
    /// present).
    pub fn rest(&self) -> &[u8] {
        &self.rest
    }
}

/// Reads `size` bytes of `data[at..]` (empty if there are none).
fn take(data: &[u8], at: usize, size: usize) -> Vec<u8> {
    if at + size > data.len() {
        return Vec::new();
    }
    data[at..at + size].to_vec()
}

/// Reads a block following the field table (only uses `size`, not `car_offset`).
fn parse_block(data: &[u8], at: usize, table: &[StreamField]) -> Value {
    let mut fields = Vec::with_capacity(table.len());
    let mut pos = at;
    for f in table {
        if pos + f.size <= data.len() {
            fields.push(data[pos..pos + f.size].to_vec());
        } else {
            fields.push(Vec::new());
        }
        pos += f.size;
    }
    Value { fields }
}

//
// .rac: the replays
//

//
// What screen 22 reads from the start of a replay to run it (`FUN_1003f8f0`)
//

/// Bytes `FUN_1003f8f0` (`frontend.dll`, `0x1003f8f0`) reads from the start of a `.rac`/`.lap`.
pub const REPLAY_BYTE_SESSION: usize = 4 + 4 * 4 + 2 * 48 * 4 + 4 * 4;

/// The session fields the *Replays* screen copies from the file to the session structure before
/// playing the race.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaySession {
    /// `+0x10`: not identified.
    pub field_10: i32,
    /// `+0x209d8`: the session type (0 free race, 5 Le Mans, 11 qualifying…).
    pub session_kind: i32,
    /// `+0x20c7c`: the track.
    pub track: i32,
    /// `+0x20c80`: the number of cars.
    pub n_cars: i32,
    /// `+0x20c84..0x20d44`: 48 dwords (the car of each place).
    pub cars: [i32; 48],
    /// `+0x20d44..0x20e04`: 48 dwords (not identified).
    pub block_second: [i32; 48],
    /// `+0x20e04`: the player's car.
    pub car: i32,
    /// `+0x20e4c`: the weather.
    pub weather: i32,
    /// `+0x20e50`: the base time.
    pub hour: i32,
    /// `+0x20e54`.
    pub field_20e54: i32,
}

impl ReplaySession {
    /// Reads the session from the first `bytes` of a replay (the 4-byte prologue is ignored).
    /// `None` if it is shorter than [`REPLAY_BYTE_SESSION`].
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < REPLAY_BYTE_SESSION {
            return None;
        }
        let dword = |i: usize| {
            let o = 4 + i * 4;
            i32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
        };
        let mut cars = [0i32; 48];
        let mut block_second = [0i32; 48];
        for i in 0..48 {
            cars[i] = dword(4 + i);
            block_second[i] = dword(4 + 48 + i);
        }
        Some(ReplaySession {
            field_10: dword(0),
            session_kind: dword(1),
            track: dword(2),
            n_cars: dword(3),
            cars,
            block_second,
            car: dword(4 + 96),
            weather: dword(4 + 97),
            hour: dword(4 + 98),
            field_20e54: dword(4 + 99),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_synthetic_snapshot_is_read() {
        let session_size: usize = LMP_SESSION_FIELDS.iter().map(|f| f.size).sum();
        let mut data = vec![0u8; LMP_HEADER_SIZE + session_size + 4 + LMP_CAR_BLOCK_SIZE];
        data[0x004..0x008].copy_from_slice(&0u32.to_le_bytes());
        data[0x008..0x00C].copy_from_slice(&2u32.to_le_bytes());
        data[0x00C..0x010].copy_from_slice(&1u32.to_le_bytes());
        data[0x190..0x194].copy_from_slice(&0x31u32.to_le_bytes());
        let car_at = LMP_HEADER_SIZE + session_size + 4;
        data[LMP_HEADER_SIZE + session_size..car_at].copy_from_slice(&7u32.to_le_bytes());
        let lap_at = car_at + LMP_CAR_FIELDS[..12].iter().map(|f| f.size).sum::<usize>();
        data[lap_at..lap_at + 4].copy_from_slice(&37u32.to_le_bytes());

        let snap = Snapshot::from_bytes(data).expect("should read");
        assert_eq!(snap.header().session_type(), 0);
        assert_eq!(snap.header().track(), 2);
        assert_eq!(snap.header().car_count(), 1);
        assert_eq!(snap.session_state().len(), session_size);
        assert_eq!(snap.car_indices(), &[7]);
        assert_eq!(snap.cars().len(), 1);
        assert_eq!(snap.cars()[0].u32_at(12), Some(37));
        assert!(snap.rest().is_empty());
    }

    #[test]
    fn one_short_snapshot_is_error() {
        let e = Snapshot::from_bytes(vec![0u8; 10]).unwrap_err();
        assert!(matches!(
            e,
            SnapshotError::TooShort {
                min: 0x1B8,
                got: 10
            }
        ));
        assert!(e.to_string().contains("0x1B8") || e.to_string().contains("440"));
    }

    #[test]
    fn replay_session_reads_frontend_fields_by_order() {
        assert_eq!(REPLAY_BYTE_SESSION, 420);
        let mut b = vec![0u8; REPLAY_BYTE_SESSION];
        let mut put = |i: usize, v: i32| {
            let o = 4 + i * 4;
            b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        };
        put(0, 7);
        put(1, 5);
        put(2, 7);
        put(3, 24);
        put(4, 12);
        put(4 + 47, 99);
        put(4 + 48, 3);
        put(4 + 96, 2);
        put(4 + 97, 1);
        put(4 + 98, 0xc4e0);
        put(4 + 99, 4);
        let s = ReplaySession::from_bytes(&b).unwrap();
        assert_eq!(
            (s.field_10, s.session_kind, s.track, s.n_cars),
            (7, 5, 7, 24)
        );
        assert_eq!((s.cars[0], s.cars[47], s.block_second[0]), (12, 99, 3));
        assert_eq!((s.car, s.weather, s.hour, s.field_20e54), (2, 1, 0xc4e0, 4));
        assert_eq!(ReplaySession::from_bytes(&b[..419]), None);
    }
}
