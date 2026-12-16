//! `LeMans.sam`: the game's sample bank (`Data\LeMans.sam`).
//!
//! Despite its name, it is not a new format: it is 50 standard RIFF WAVE files (16-bit mono PCM)
//! one after the other, with padding between them.

use std::fmt;
use std::path::Path;

/// Signature of each sub-file.
pub const MAGIC: &[u8; 4] = b"RIFF";

/// Error opening/parsing a `.sam`.
#[derive(Debug)]
pub enum SamError {
    /// Input/output failure.
    Io(std::io::Error),
    /// A sub-file would be declared outside the file.
    Truncated { at: usize, size: usize, len: usize },
    /// No sub-file found.
    NoWaves,
}

impl fmt::Display for SamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SamError::Io(e) => write!(f, "I/O error: {e}"),
            SamError::Truncated { at, size, len } => {
                write!(f, "block at {at:#X} with {size} bytes goes beyond the end ({len})")
            }
            SamError::NoWaves => write!(f, "no RIFF found"),
        }
    }
}

impl std::error::Error for SamError {}

impl From<std::io::Error> for SamError {
    fn from(e: std::io::Error) -> Self {
        SamError::Io(e)
    }
}

/// The `fmt ` of a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaveFormat {
    /// `1` = PCM.
    pub format_tag: u16,
    /// Channels (`1` = mono).
    pub channels: u16,
    /// Sample rate.
    pub sample_rate: u32,
    /// Bits per sample.
    pub bits_per_sample: u16,
}

impl WaveFormat {
    /// Duration, in seconds, of `data_len` bytes of samples.
    pub fn duration_seconds(&self, data_len: usize) -> f64 {
        let frame = self.channels as usize * (self.bits_per_sample as usize / 8);
        if frame == 0 || self.sample_rate == 0 {
            return 0.0;
        }
        (data_len / frame) as f64 / self.sample_rate as f64
    }
}

/// A sample (a WAVE sub-file) inside the bank.
#[derive(Debug, Clone)]
pub struct Wave {
    /// Position in the bank (0 = first).
    pub index: usize,
    /// Where the `RIFF` starts.
    pub offset: usize,
    /// How many bytes until the next sub-file (or the end of the file).
    pub span_len: usize,
    /// The size declared in the `RIFF` header.
    pub riff_size: u32,
    /// The `fmt ` (if present).
    pub format: Option<WaveFormat>,
    /// Where the body of `data` starts.
    pub data_offset: usize,
    /// Size of `data`.
    pub data_len: usize,
    /// The sample name, from `LIST`/`INFO` → `INAM` (when present).
    pub name: Option<String>,
    /// The `ISFT` (program that wrote it) of `LIST`/`INFO`.
    pub software: Option<String>,
    /// O `ICRD` (data) do `LIST`/`INFO`.
    pub date: Option<String>,
}

impl Wave {
    /// Duration of this sample (0 if there is no `fmt `).
    pub fn duration_seconds(&self) -> f64 {
        match &self.format {
            Some(f) => f.duration_seconds(self.data_len),
            None => 0.0,
        }
    }
}

/// The parsed `LeMans.sam`.
#[derive(Debug)]
pub struct SampleBank {
    data: Vec<u8>,
    waves: Vec<Wave>,
}

impl SampleBank {
    /// Reads the bank of the installation at run time.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SamError> {
        Ok(Self::parse(std::fs::read(path)?)?)
    }

    /// Parses the bank already in memory: looks for each `RIFF` and reads its chunks up to the next
    /// `RIFF`.
    pub fn parse(data: Vec<u8>) -> Result<Self, SamError> {
        let len = data.len();
        let mut starts = Vec::new();
        let mut i = 0usize;
        while i + 4 <= len {
            if &data[i..i + 4] == MAGIC {
                starts.push(i);
                i += 4;
            } else {
                i += 1;
            }
        }
        if starts.is_empty() {
            return Err(SamError::NoWaves);
        }
        let mut waves = Vec::with_capacity(starts.len());
        for (index, &offset) in starts.iter().enumerate() {
            let end = starts.get(index + 1).copied().unwrap_or(len);
            waves.push(parse_wave(&data, index, offset, end)?);
        }
        Ok(SampleBank { data, waves })
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The samples, in file order.
    pub fn waves(&self) -> &[Wave] {
        &self.waves
    }

    /// Sum of the `data` bodies (bytes of samples, without headers).
    pub fn total_data_bytes(&self) -> usize {
        self.waves.iter().map(|w| w.data_len).sum()
    }

    /// Sum of the durations of all the samples.
    pub fn total_duration_seconds(&self) -> f64 {
        self.waves.iter().map(|w| w.duration_seconds()).sum()
    }
}

/// Reads a little-endian `u32`, if it fits.
fn u32le(data: &[u8], o: usize) -> Option<u32> {
    let b = data.get(o..o + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Reads a little-endian `u16`, if it fits.
fn u16le(data: &[u8], o: usize) -> Option<u16> {
    let b = data.get(o..o + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

/// A byte string ended by `0x00`.
fn cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end])
        .trim_end()
        .to_string()
}

fn parse_wave(data: &[u8], index: usize, offset: usize, end: usize) -> Result<Wave, SamError> {
    if offset + 12 > end {
        return Err(SamError::Truncated {
            at: offset,
            size: 12,
            len: end,
        });
    }
    let riff_size = u32le(data, offset + 4).unwrap_or(0);
    let mut wave = Wave {
        index,
        offset,
        span_len: end - offset,
        riff_size,
        format: None,
        data_offset: offset,
        data_len: 0,
        name: None,
        software: None,
        date: None,
    };
    // Walks the chunks from `offset + 12` to the end of the span (which may exceed the declared
    // size).
    let mut p = offset + 12;
    while p + 8 <= end {
        let id = &data[p..p + 4];
        let size = match u32le(data, p + 4) {
            Some(s) => s as usize,
            None => break,
        };
        let body = p + 8;
        if body + size > end {
            // The last block may be larger than the span: accepted if it fits in the whole file;
            // otherwise stop.
            if body + size > data.len() {
                return Err(SamError::Truncated {
                    at: p,
                    size,
                    len: data.len(),
                });
            }
            break;
        }
        match id {
            b"fmt " if size >= 16 => {
                wave.format = Some(WaveFormat {
                    format_tag: u16le(data, body).unwrap_or(0),
                    channels: u16le(data, body + 2).unwrap_or(0),
                    sample_rate: u32le(data, body + 4).unwrap_or(0),
                    bits_per_sample: u16le(data, body + 14).unwrap_or(0),
                });
            }
            b"data" => {
                wave.data_offset = body;
                wave.data_len = size;
            }
            b"LIST" if size >= 4 && &data[body..body + 4] == b"INFO" => {
                let mut q = body + 4;
                while q + 8 <= body + size {
                    let sub = &data[q..q + 4];
                    let n = u32le(data, q + 4).unwrap_or(0) as usize;
                    if q + 8 + n > body + size {
                        break;
                    }
                    let text = cstr(&data[q + 8..q + 8 + n]);
                    if !text.is_empty() {
                        match sub {
                            b"INAM" => wave.name = Some(text),
                            b"ISFT" => wave.software = Some(text),
                            b"ICRD" => wave.date = Some(text),
                            _ => {}
                        }
                    }
                    q += 8 + n + (n & 1);
                }
            }
            _ => {}
        }
        p = body + size + (size & 1);
    }
    Ok(wave)
}
