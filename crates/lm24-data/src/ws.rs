//! Parser of the `.ws`, the weather script (`Data\Weather\june.ws`).
//!
//! It is text obfuscated like the `.ls` ([`crate::obfuscation`]), with three kinds of line:
//!
//! ```text
//! ; comment (the line starts with ';')
//! WCONDNUM   <n>
//! WCOND      <R> <F> <L> <FogDist> <FogR> <FogG> <FogB> <RainDensity> <StartChance>   ; <name>
//! WCONDTABLE <row> <weight0> <weight1> … <weight{n-1}>
//! ```
//!
//! `WCONDTABLE` is the transition matrix: the chance (in %) of going from one condition to another.

use std::fmt;
use std::path::Path;

use crate::obfuscation;

/// A weather condition, from a `WCOND` line. The fields are in the order in which the game reads
/// them.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherCondition {
    /// Index of the condition (the order in the file, 0-based).
    pub index: usize,
    /// Column `R`: rain (0/1).
    pub rain: u8,
    /// Column `F`: fog (0/1).
    pub fog: u8,
    /// Column `L`: lightning (0/1).
    pub lightning: u8,
    /// Column `FogDist`: fog distance (accepts decimals).
    pub fog_distance: f32,
    /// Column `FogR`: red component of the fog colour.
    pub fog_r: u8,
    /// Column `FogG`: green component of the fog colour.
    pub fog_g: u8,
    /// Column `FogB`: blue component of the fog colour.
    pub fog_b: u8,
    /// Column `RainDensity`: rain density (integer).
    pub rain_density: u32,
    /// Column `StartChance`: chance of starting the race with it, in percent.
    pub start_chance: u32,
    /// The name after the `;`, if any (e.g. `Sunny`).
    pub name: Option<String>,
}

/// A parsed `.ws`.
#[derive(Debug, Clone, Default)]
pub struct WeatherScript {
    /// The value declared in `WCONDNUM` (0 if the file does not declare it).
    pub declared_conditions: usize,
    /// The conditions, in file order.
    pub conditions: Vec<WeatherCondition>,
    /// The transition matrix: `transition[origin][destination]`.
    pub transition: Vec<Vec<u32>>,
    /// Non-fatal problems found while reading (strange lines, counts that do not match, rows that
    /// do not add up to 100, …).
    pub warnings: Vec<String>,
}

impl WeatherScript {
    /// Parses text already decoded (without obfuscation).
    pub fn parse(text: &str) -> Self {
        let mut declared: Option<usize> = None;
        let mut conditions: Vec<WeatherCondition> = Vec::new();
        let mut rows: Vec<Option<Vec<u32>>> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();

        for (i, raw) in text.lines().enumerate() {
            let line_no = i + 1;

            // Everything after ';' is a comment (and, in `WCOND`, the name).
            let (body, comment) = match raw.find(';') {
                Some(p) => (&raw[..p], raw[p + 1..].trim()),
                None => (raw, ""),
            };

            let mut sc = Scanner::new(body);
            let keyword = sc.read_word();
            if keyword.is_empty() {
                // Empty line or just a comment: nothing to do.
                continue;
            }

            match keyword.as_str() {
                "WCONDNUM" => match sc.read_int() {
                    Some(n) if n >= 0 => declared = Some(n as usize),
                    _ => warnings.push(format!("line {line_no}: WCONDNUM without a valid number")),
                },
                "WCOND" => match read_condition(&mut sc, conditions.len(), comment) {
                    Some(c) => conditions.push(c),
                    None => warnings.push(format!(
                        "line {line_no}: WCOND with missing fields (expected 9)"
                    )),
                },
                "WCONDTABLE" => {
                    let Some(row) = sc.read_int() else {
                        warnings.push(format!("line {line_no}: WCONDTABLE without a row index"));
                        continue;
                    };
                    let mut values = Vec::new();
                    while let Some(v) = sc.read_int() {
                        values.push(v.max(0) as u32);
                    }
                    let row = row.max(0) as usize;
                    if rows.len() <= row {
                        rows.resize(row + 1, None);
                    }
                    if rows[row].is_some() {
                        warnings.push(format!("line {line_no}: WCONDTABLE repeats row {row}"));
                    }
                    rows[row] = Some(values);
                }
                other => warnings.push(format!("line {line_no}: unknown command `{other}`")),
            }
        }

        // Builds the `n × n` matrix from the rows read.
        let n = declared.unwrap_or(conditions.len());
        let mut transition = vec![vec![0u32; n]; n];
        for (r, row) in rows.iter().enumerate() {
            if r >= n {
                warnings.push(format!(
                    "WCONDTABLE has a row {r} out of range (n={n})"
                ));
                continue;
            }
            let Some(values) = row else { continue };
            if values.len() != n {
                warnings.push(format!(
                    "WCONDTABLE row {r}: {} values (expected {n})",
                    values.len()
                ));
            }
            for (c, v) in values.iter().enumerate().take(n) {
                transition[r][c] = *v;
            }
        }
        if let Some(d) = declared {
            if d != conditions.len() {
                warnings.push(format!(
                    "WCONDNUM declares {d} conditions but {} were read",
                    conditions.len()
                ));
            }
        }
        if declared.is_none() {
            warnings.push("the file does not declare WCONDNUM; using the number of conditions read".into());
        }

        Self {
            declared_conditions: n,
            conditions,
            transition,
            warnings,
        }
    }

    /// Decodes the obfuscation (XOR `0x80`) and parses.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let decoded = obfuscation::toggle_high_bit(bytes);
        Self::parse(&String::from_utf8_lossy(&decoded))
    }

    /// Opens and parses a `.ws` from disk (decoding the obfuscation).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, WsError> {
        let bytes = std::fs::read(path)?;
        Ok(Self::from_bytes(&bytes))
    }

    /// The sum of the `StartChance` of all the conditions.
    pub fn start_chance_sum(&self) -> u32 {
        self.conditions.iter().map(|c| c.start_chance).sum()
    }

    /// The sum of each row of the transition table.
    pub fn row_sums(&self) -> Vec<u32> {
        self.transition.iter().map(|r| r.iter().sum()).collect()
    }

    /// The indices of the table rows that do not add up to 100 (the cumulative chance the game uses
    /// requires 100 in each row).
    pub fn rows_not_summing_to_100(&self) -> Vec<(usize, u32)> {
        self.row_sums()
            .into_iter()
            .enumerate()
            .filter(|(_, s)| *s != 100)
            .collect()
    }
}

/// Reads the nine fields of a `WCOND` line (in the game's order).
fn read_condition(sc: &mut Scanner, index: usize, comment: &str) -> Option<WeatherCondition> {
    let rain = sc.read_int()?;
    let fog = sc.read_int()?;
    let lightning = sc.read_int()?;
    let fog_distance = sc.read_float()?;
    let fog_r = sc.read_int()?;
    let fog_g = sc.read_int()?;
    let fog_b = sc.read_int()?;
    let rain_density = sc.read_int()?;
    let start_chance = sc.read_int()?;

    Some(WeatherCondition {
        index,
        rain: clamp_u8(rain),
        fog: clamp_u8(fog),
        lightning: clamp_u8(lightning),
        fog_distance: fog_distance as f32,
        fog_r: clamp_u8(fog_r),
        fog_g: clamp_u8(fog_g),
        fog_b: clamp_u8(fog_b),
        rain_density: rain_density.max(0) as u32,
        start_chance: start_chance.max(0) as u32,
        name: (!comment.is_empty()).then(|| comment.to_string()),
    })
}

/// Clamps an integer to `u8` (the game stores these fields as bytes).
fn clamp_u8(v: i64) -> u8 {
    v.clamp(0, 255) as u8
}

/// Error opening/parsing a `.ws`.
#[derive(Debug)]
pub enum WsError {
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for WsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WsError::Io(e) => write!(f, "I/O error reading the .ws: {e}"),
        }
    }
}

impl std::error::Error for WsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let WsError::Io(e) = self;
        Some(e)
    }
}

impl From<std::io::Error> for WsError {
    fn from(e: std::io::Error) -> Self {
        WsError::Io(e)
    }
}

//
// Reading the fields like the game's reader
//

/// A simple reader over the text of a line: words (letters/digits) and numbers.
struct Scanner {
    chars: Vec<char>,
    pos: usize,
}

impl Scanner {
    fn new(s: &str) -> Self {
        Self {
            chars: s.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) {
        self.pos += 1;
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.bump();
            } else {
                break;
            }
        }
    }

    /// Reads a word: letters, digits and `_`. Returns `""` if there is none.
    fn read_word(&mut self) -> String {
        self.skip_ws();
        let mut out = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                out.push(c);
                self.bump();
            } else {
                break;
            }
        }
        out
    }

    /// Reads a decimal integer (optional sign). `None` if there is no digit.
    fn read_int(&mut self) -> Option<i64> {
        self.skip_ws();
        let mut s = String::new();
        if self.peek() == Some('-') {
            s.push('-');
            self.bump();
        }
        let digits_start = s.len();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                s.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if s.len() == digits_start {
            return None;
        }
        s.parse().ok()
    }

    /// Reads a number with an optional fraction (accepts `4` and `4.0`).
    fn read_float(&mut self) -> Option<f64> {
        self.skip_ws();
        let mut s = String::new();
        if self.peek() == Some('-') {
            s.push('-');
            self.bump();
        }
        let mut any = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                s.push(c);
                self.bump();
                any = true;
            } else {
                break;
            }
        }
        if self.peek() == Some('.') {
            s.push('.');
            self.bump();
            while let Some(c) = self.peek() {
                if c.is_ascii_digit() {
                    s.push(c);
                    self.bump();
                    any = true;
                } else {
                    break;
                }
            }
        }
        if !any {
            return None;
        }
        s.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
; a comment
WCONDNUM\t3
WCOND\t0\t0\t0\t9.0\t10\t20\t30\t100\t60\t; Made up A
WCOND\t1\t1\t0\t2.5\t40\t50\t60\t200\t30\t; Made up B
WCOND\t2\t1\t1\t0.5\t70\t80\t90\t300\t10\t; Made up C
;WCOND\t9\t9\t9\t1.0\t1\t1\t1\t1\t0
WCONDTABLE\t0\t50\t50\t0
WCONDTABLE\t1\t10\t60\t30
WCONDTABLE\t2\t0\t25\t75
";

    #[test]
    fn parses_conditions_and_square_table() {
        let ws = WeatherScript::parse(SAMPLE);
        assert_eq!(ws.declared_conditions, 3);
        assert_eq!(ws.conditions.len(), 3);
        assert_eq!(ws.transition.len(), 3);
        assert!(ws.transition.iter().all(|r| r.len() == 3));
        assert!(ws.warnings.is_empty(), "warnings: {:?}", ws.warnings);
    }

    #[test]
    fn reads_the_documented_columns() {
        let ws = WeatherScript::parse(SAMPLE);
        let c = &ws.conditions[1];
        assert_eq!((c.index, c.rain, c.fog, c.lightning), (1, 1, 1, 0));
        assert!((c.fog_distance - 2.5).abs() < 1e-6);
        assert_eq!((c.fog_r, c.fog_g, c.fog_b), (40, 50, 60));
        assert_eq!((c.rain_density, c.start_chance), (200, 30));
        assert_eq!(c.name.as_deref(), Some("Made up B"));
    }

    #[test]
    fn commented_lines_are_ignored() {
        let ws = WeatherScript::parse(SAMPLE);
        assert_eq!(
            ws.conditions.len(),
            3,
            "the commented WCOND line should not count"
        );
    }

    #[test]
    fn sums_and_warnings() {
        let ws = WeatherScript::parse(SAMPLE);
        assert_eq!(ws.start_chance_sum(), 100);
        assert_eq!(ws.row_sums(), vec![100, 100, 100]);
        assert!(ws.rows_not_summing_to_100().is_empty());
    }

    #[test]
    fn a_row_that_does_not_sum_to_100_is_reported_not_panicking() {
        let ws = WeatherScript::parse("WCONDNUM 2\nWCOND 0 0 0 1.0 0 0 0 0 50\nWCOND 1 0 0 1.0 0 0 0 0 50\nWCONDTABLE 0 40 40\nWCONDTABLE 1 0 100\n");
        assert_eq!(ws.rows_not_summing_to_100(), vec![(0, 80)]);
    }

    #[test]
    fn a_number_stops_at_a_non_digit_byte() {
        let ws = WeatherScript::parse(
            "WCONDNUM 2\n\
             WCOND 0 0 0 1.0 0 0 0 0 100\n\
             WCOND 1 0 0 1.0 0 0 0 0 0\n\
             WCONDTABLE 0 100 0\n\
             WCONDTABLE 1 40 60\u{fffd}\n",
        );
        assert_eq!(ws.transition[0], vec![100, 0]);
        assert_eq!(ws.transition[1], vec![40, 60]);
        assert!(ws.warnings.is_empty(), "warnings: {:?}", ws.warnings);
    }

    #[test]
    fn declared_count_mismatch_is_a_warning() {
        let ws = WeatherScript::parse("WCONDNUM 5\nWCOND 0 0 0 1.0 0 0 0 0 100\n");
        assert_eq!(ws.declared_conditions, 5);
        assert!(ws.warnings.iter().any(|w| w.contains("declares 5")));
    }

    #[test]
    fn obfuscation_round_trip() {
        let mut bytes = SAMPLE.as_bytes().to_vec();
        obfuscation::toggle_high_bit_in_place(&mut bytes);
        let ws = WeatherScript::from_bytes(&bytes);
        assert_eq!(ws.conditions.len(), 3);
        assert_eq!(ws.transition[2], vec![0, 25, 75]);
    }
}
