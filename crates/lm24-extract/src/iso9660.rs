//! Reads the disc's `.iso` image without mounting it (ISO 9660, ECMA-119). Covers only what the
//! game disc uses: 2048-byte sectors, the primary descriptor (type 1) and, if present, Joliet (type
//! 2 with the sequences `%/@`, `%/C` or `%/E`, names in big-endian UCS-2), which holds the long
//! names.
//!
//! - **Descriptors** from sector 16 up to the terminator (type 255).
//! - **Directory record** (34 bytes + name): length `@0` (0 = the rest of the sector is empty),
//!   first sector `@2` (u32 LE), size `@10` (u32 LE), flags `@25` (2 = folder, 0x80 = the file
//!   continues in another record), name length `@32`, name `@33`. The root record is in the
//!   descriptor at `@156`. The names `\0` and `\1` are the folder itself and its parent.
//! - **Names:** without the `;1` version or the trailing `.`; compared without case.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Size of a sector.
pub const SECTOR: u64 = 2048;

/// A file or folder of the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub sector: u32,
    pub size: u32,
    pub folder: bool,
}

/// The open image.
#[derive(Debug)]
pub struct Iso {
    file: File,
    root: Input,
    joliet: bool,
}

fn u32_le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn record(b: &[u8]) -> Input {
    Input {
        sector: u32_le(b, 2),
        size: u32_le(b, 10),
        folder: b[25] & 2 != 0,
    }
}

/// The name of a record, without the `;n` version or the trailing `.`.
fn record_name(name: &[u8], joliet: bool) -> String {
    let mut s: String = if joliet {
        char::decode_utf16(name.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])))
            .map(|c| c.unwrap_or('\u{fffd}'))
            .collect()
    } else {
        name.iter().map(|&c| char::from(c)).collect()
    };
    if let Some(i) = s.find(';') {
        s.truncate(i);
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

impl Iso {
    /// Opens the image and reads the descriptors.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file =
            File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut primary = None;
        let mut joliet = None;
        for n in 16u64.. {
            let mut d = [0u8; SECTOR as usize];
            file
                .seek(SeekFrom::Start(n * SECTOR))
                .and_then(|_| file.read_exact(&mut d))
                .map_err(|e| format!("descriptor {n}: {e}"))?;
            if &d[1..6] != b"CD001" {
                return Err(format!("sector {n}: not ISO 9660 (`CD001` is missing)"));
            }
            match d[0] {
                1 => primary = Some(record(&d[156..190])),
                2 if matches!(&d[88..91], b"%/@" | b"%/C" | b"%/E") => {
                    joliet = Some(record(&d[156..190]));
                }
                255 => break,
                _ => {}
            }
        }
        let (root, is_joliet) = match (joliet, primary) {
            (Some(r), _) => (r, true),
            (None, Some(r)) => (r, false),
            (None, None) => return Err("the image has no primary descriptor".into()),
        };
        Ok(Self {
            file,
            root,
            joliet: is_joliet,
        })
    }

    /// Reads `n` bytes starting at `sector`.
    fn read_in(&mut self, sector: u32, n: u32) -> Result<Vec<u8>, String> {
        let mut b = vec![0u8; n as usize];
        self.file
            .seek(SeekFrom::Start(u64::from(sector) * SECTOR))
            .and_then(|_| self.file.read_exact(&mut b))
            .map_err(|e| format!("sector {sector}: {e}"))?;
        Ok(b)
    }

    /// The entries of a folder: (name, entry).
    pub fn list(&mut self, folder: Input) -> Result<Vec<(String, Input)>, String> {
        let data = self.read_in(folder.sector, folder.size)?;
        let mut r = Vec::new();
        let mut o = 0usize;
        while o < data.len() {
            let len = usize::from(data[o]);
            if len == 0 {
                // The rest of the sector is empty: the next record starts in the following sector.
                o = (o / SECTOR as usize + 1) * SECTOR as usize;
                continue;
            }
            let reg = data
                .get(o..o + len)
                .filter(|r| r.len() >= 33)
                .ok_or_else(|| format!("truncated record in the folder at sector {}", folder.sector))?;
            let n_name = usize::from(reg[32]);
            let name = reg
                .get(33..33 + n_name)
                .ok_or_else(|| format!("truncated name in the folder at sector {}", folder.sector))?;
            if name != [0] && name != [1] {
                let name = record_name(name, self.joliet);
                if reg[25] & 0x80 != 0 {
                    return Err(format!("{name}: file split in several parts, not supported"));
                }
                r.push((name, record(reg)));
            }
            o += len;
        }
        Ok(r)
    }

    /// Looks up `path` (folders separated by `\` or `/`), ignoring case.
    pub fn search(&mut self, path: &str) -> Result<Option<Input>, String> {
        let mut current = self.root;
        for part in path.split(['\\', '/']).filter(|s| !s.is_empty()) {
            if !current.folder {
                return Ok(None);
            }
            let Some((_, e)) = self
                .list(current)?
                .into_iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(part))
            else {
                return Ok(None);
            };
            current = e;
        }
        Ok(Some(current))
    }

    /// The bytes of a file.
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        match self.search(path)? {
            Some(e) if !e.folder => self.read_in(e.sector, e.size),
            _ => Err(format!("{path}: not in the image")),
        }
    }

    /// A reader over just the part of the image that is the file (files are contiguous).
    pub fn open_file(&self, path: &str) -> Result<Slice, String> {
        let mut own = Self {
            file: self.file.try_clone().map_err(|e| e.to_string())?,
            root: self.root,
            joliet: self.joliet,
        };
        match own.search(path)? {
            Some(e) if !e.folder => Ok(Slice {
                file: own.file,
                start: u64::from(e.sector) * SECTOR,
                size: u64::from(e.size),
                pos: 0,
            }),
            _ => Err(format!("{path}: not in the image")),
        }
    }
}

/// A file inside the image, read as if it were a separate file.
#[derive(Debug)]
pub struct Slice {
    file: File,
    start: u64,
    size: u64,
    pos: u64,
}

impl Read for Slice {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let remain = self.size.saturating_sub(self.pos);
        let n = (buf.len() as u64).min(remain) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let read = self.file.read(&mut buf[..n])?;
        self.pos += read as u64;
        Ok(read)
    }
}

impl Seek for Slice {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let new = match from {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.size.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = new.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "position before the start")
        })?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a directory record at `b[o..]`; returns its length.
    fn put_record(b: &mut [u8], o: usize, sector: u32, size: u32, folder: bool, name: &[u8]) -> usize {
        let len = (33 + name.len() + 1) & !1;
        b[o] = len as u8;
        b[o + 2..o + 6].copy_from_slice(&sector.to_le_bytes());
        b[o + 10..o + 14].copy_from_slice(&size.to_le_bytes());
        b[o + 25] = if folder { 2 } else { 0 };
        b[o + 32] = name.len() as u8;
        b[o + 33..o + 33 + name.len()].copy_from_slice(name);
        len
    }

    /// A minimal image: root (sector 18) with the folder `LANG` (sector 19), which holds the file
    /// `INSTALL_MAX.DAT;1` (sector 20, "1").
    #[test]
    fn read_one_minimum_image() {
        let s = SECTOR as usize;
        let mut b = vec![0u8; 21 * s];
        b[16 * s] = 1;
        b[16 * s + 1..16 * s + 6].copy_from_slice(b"CD001");
        put_record(&mut b, 16 * s + 156, 18, SECTOR as u32, true, &[0]);
        b[17 * s] = 255;
        b[17 * s + 1..17 * s + 6].copy_from_slice(b"CD001");
        let mut o = 18 * s;
        o += put_record(&mut b, o, 18, SECTOR as u32, true, &[0]);
        o += put_record(&mut b, o, 18, SECTOR as u32, true, &[1]);
        put_record(&mut b, o, 19, SECTOR as u32, true, b"LANG");
        let mut o = 19 * s;
        o += put_record(&mut b, o, 19, SECTOR as u32, true, &[0]);
        o += put_record(&mut b, o, 18, SECTOR as u32, true, &[1]);
        put_record(&mut b, o, 20, 1, false, b"INSTALL_MAX.DAT;1");
        b[20 * s] = b'1';
        let path = std::env::temp_dir().join(format!("lm24-iso-{}.iso", std::process::id()));
        std::fs::write(&path, &b).unwrap();
        let mut iso = Iso::open(&path).unwrap();
        assert_eq!(iso.read(r"lang\install_max.dat").unwrap(), b"1");
        assert!(iso.search("lang/nothing.dat").unwrap().is_none());
        let mut f = iso.open_file("LANG/INSTALL_MAX.DAT").unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        assert_eq!(v, b"1");
        drop((iso, f));
        let _ = std::fs::remove_file(&path);
    }
}
