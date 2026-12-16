//! The InstallShield 5 archive on the game disc (`data1.hdr` + `data1.cab`, signature `ISc(`,
//! version `0x01005201`). The format is the one documented by `unshield` (libunshield). A
//! `lemans.exe` extracted here is identical, byte for byte, to the installed one.
//!
//! - **Common header** (`data1.hdr`): `ISc(`, version, `volume_info`, then the offset and size of
//!   the descriptor.
//! - **Descriptor** (from its offset `d`): `+0x0c` the file table `ft`, `+0x1c` the number of
//!   folders, `+0x28` the number of files. The table holds one `u32` per folder and one per file,
//!   relative to `d + ft`: the folder names and the file descriptors.
//! - **File** (version <= 5): name (`u32`), folder (`u32`), flags (`u16`: 4 compressed, 8 invalid),
//!   final size (`u32`), compressed size (`u32`), 0x14 bytes, the offset in `data1.cab` (`u32`)
//!   and, in version 5, the MD5 (16 bytes).
//! - **Compressed data:** blocks `[u16 n][n bytes of raw deflate]`, each inflated on its own and
//!   joined up to the final size.

use std::io::{Read, Seek, SeekFrom};

/// Flag `4`: the data comes in deflate blocks.
pub const COMPRESSED: u16 = 4;
/// Flag `8`: invalid entry (not extracted).
pub const INVALID: u16 = 8;

/// One file of the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// The folder, with `\` as on the disc (for example `Data\track07`).
    pub folder: String,
    pub name: String,
    pub flags: u16,
    pub size: u32,
    pub compressed: u32,
    /// Offset of the data in `data1.cab`.
    pub displacement: u32,
    pub md5: [u8; 16],
}

impl File {
    /// The relative path, with `\`.
    #[must_use]
    pub fn path(&self) -> String {
        if self.folder.is_empty() {
            self.name.clone()
        } else {
            format!("{}\\{}", self.folder, self.name)
        }
    }
}

/// The index read from `data1.hdr`.
#[derive(Debug, Clone)]
pub struct Index {
    pub version: u32,
    pub folders: Vec<String>,
    pub files: Vec<File>,
}

fn u16_in(b: &[u8], o: usize) -> Result<u16, String> {
    b.get(o..o + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| format!("index too short at {o:#x}"))
}

fn u32_in(b: &[u8], o: usize) -> Result<u32, String> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| format!("index too short at {o:#x}"))
}

fn text_in(b: &[u8], o: usize) -> Result<String, String> {
    let rest = b.get(o..).ok_or_else(|| format!("name outside the index at {o:#x}"))?;
    let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
    // Latin-1: each byte is its own code point.
    Ok(rest[..end].iter().map(|&c| char::from(c)).collect())
}

impl Index {
    /// Reads `data1.hdr`.
    pub fn read(hdr: &[u8]) -> Result<Self, String> {
        if hdr.get(..4) != Some(b"ISc(") {
            return Err("not an InstallShield index (`ISc(` is missing)".into());
        }
        let version = u32_in(hdr, 4)?;
        let largest = if version >> 24 == 1 { (version >> 12) & 0xf } else { 0 };
        if largest != 5 {
            return Err(format!("InstallShield version {version:#x} is not supported (only 5)"));
        }
        let d = u32_in(hdr, 12)? as usize;
        let ft = u32_in(hdr, d + 0x0c)? as usize;
        let n_folders = u32_in(hdr, d + 0x1c)? as usize;
        let n_files = u32_in(hdr, d + 0x28)? as usize;
        let base = d + ft;
        let table = (0..n_folders + n_files)
            .map(|i| u32_in(hdr, base + 4 * i).map(|v| v as usize))
            .collect::<Result<Vec<_>, _>>()?;
        let folders = table[..n_folders]
            .iter()
            .map(|&o| text_in(hdr, base + o))
            .collect::<Result<Vec<_>, _>>()?;
        let mut files = Vec::with_capacity(n_files);
        for &o in &table[n_folders..] {
            let p = base + o;
            let name = text_in(hdr, base + u32_in(hdr, p)? as usize)?;
            let folder = u32_in(hdr, p + 4)? as usize;
            let mut md5 = [0u8; 16];
            md5.copy_from_slice(
                hdr.get(p + 0x2a..p + 0x3a).ok_or("index too short at the MD5")?,
            );
            files.push(File {
                folder: folders.get(folder).cloned().unwrap_or_default(),
                name,
                flags: u16_in(hdr, p + 8)?,
                size: u32_in(hdr, p + 10)?,
                compressed: u32_in(hdr, p + 14)?,
                displacement: u32_in(hdr, p + 0x26)?,
                md5,
            });
        }
        Ok(Self {
            version,
            folders,
            files,
        })
    }
}

/// Reads the bytes of `f` from `data1.cab` and checks the MD5.
pub fn extract(cab: &mut (impl Read + Seek), f: &File) -> Result<Vec<u8>, String> {
    cab.seek(SeekFrom::Start(u64::from(f.displacement)))
        .map_err(|e| format!("{}: {e}", f.path()))?;
    let mut data = vec![0u8; f.compressed as usize];
    cab.read_exact(&mut data)
        .map_err(|e| format!("{}: {e}", f.path()))?;
    let output = if f.flags & COMPRESSED != 0 {
        let mut output = Vec::with_capacity(f.size as usize);
        let mut k = 0;
        while output.len() < f.size as usize && k + 2 <= data.len() {
            let n = usize::from(u16::from_le_bytes([data[k], data[k + 1]]));
            k += 2;
            let block = data
                .get(k..k + n)
                .ok_or_else(|| format!("{}: block outside the data", f.path()))?;
            let part = miniz_oxide::inflate::decompress_to_vec(block)
                .map_err(|e| format!("{}: deflate: {e:?}", f.path()))?;
            output.extend_from_slice(&part);
            k += n;
        }
        output
    } else {
        data
    };
    if output.len() != f.size as usize {
        return Err(format!(
            "{}: {} bytes instead of {}",
            f.path(),
            output.len(),
            f.size
        ));
    }
    if crate::md5::md5(&output) != f.md5 {
        return Err(format!("{}: the MD5 does not match", f.path()));
    }
    Ok(output)
}
