//! The remaining fields of the `.trk` tail: the 16 B of each sound sample (besides `+0`, the offset
//! into `LeMans.sam`), the extra `u32` per region and the field order of the 132 B node of the list
//! (`DAT_006c1ab4`).
//!
//! Stand-alone test: it does not use `lm24_data::trk`. Without the installation, or without
//! `LeMans.sam`, the tests pass with a note.

use std::path::PathBuf;

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i32_at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i16_at(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

const SUBREC_BYTES: usize = 16;
const NODE_REC_BYTES: usize = 132;
const MAX_SAMPLES: u32 = 200;
const SCAN_TAIL: usize = 400_000;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn track_trk_files() -> Option<Vec<PathBuf>> {
    let root = game_root()?;
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("Data")).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.starts_with("track") {
            continue;
        }
        let trk = dir.join(format!("{name}.trk"));
        if trk.is_file() {
            out.push(trk);
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

fn name(p: &PathBuf) -> String {
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("?")
        .to_string()
}

struct Tail {
    n: u32,
    a_bytes: usize,
    b_bytes: usize,
    c_bytes: usize,
    nodes: i16,
    flag: i16,
}

impl Tail {
    fn total(&self) -> usize {
        self.a_bytes + self.b_bytes + self.c_bytes + 4 + self.nodes as usize * NODE_REC_BYTES + 1
    }
    fn part_d_start(&self) -> usize {
        self.a_bytes + self.b_bytes + self.c_bytes + 4
    }
}

fn parse_tail(b: &[u8], s: usize, end: usize) -> Option<Tail> {
    if end > b.len() || s + 4 > end {
        return None;
    }
    let n = u32_at(b, s);
    if n == 0 || n > 10_000 {
        return None;
    }
    let mut p = s + 4;
    for _ in 0..n {
        if p + 4 > end {
            return None;
        }
        let mi = u32_at(b, p);
        p += 4;
        if mi > 1_000_000 {
            return None;
        }
        let add = mi as usize * SUBREC_BYTES;
        if p + add > end {
            return None;
        }
        p += add;
        if n > 16 {
            if p + 4 > end {
                return None;
            }
            p += 4;
        }
    }
    let a_bytes = p - s;
    let b_bytes = 16 * n as usize;
    let c_bytes = 8 * n as usize;
    if p + b_bytes + c_bytes > end {
        return None;
    }
    p += b_bytes + c_bytes;
    if p + 4 > end {
        return None;
    }
    let nodes = i16_at(b, p);
    let flag = i16_at(b, p + 2);
    p += 4;
    if nodes < 0 {
        return None;
    }
    let d_bytes = nodes as usize * NODE_REC_BYTES;
    if p + d_bytes > end {
        return None;
    }
    p += d_bytes;
    if p + 1 > end {
        return None;
    }
    p += 1;
    if p != end {
        return None;
    }
    Some(Tail {
        n,
        a_bytes,
        b_bytes,
        c_bytes,
        nodes,
        flag,
    })
}

fn start_tail(b: &[u8], end: usize) -> Option<(usize, Tail)> {
    let lo = end.saturating_sub(SCAN_TAIL);
    let mut found: Option<(usize, Tail)> = None;
    for s in (lo..end).rev() {
        if let Some(c) = parse_tail(b, s, end) {
            assert!(found.is_none(), "more than one valid tail start at 0x{end:X}");
            found = Some((s, c));
        }
    }
    found
}

struct Track {
    name: String,
    bytes: Vec<u8>,
    tail: Tail,
    start_tail: usize,
    start_samples: usize,
    s_samples: u32,
}

fn summary(p: &PathBuf) -> Option<Track> {
    let b = std::fs::read(p).ok()?;
    let len = b.len();
    let mut found: Option<(usize, usize, u32, Tail)> = None;
    for a in (len.saturating_sub(20_000)..len).rev() {
        if a + 8 > len {
            continue;
        }
        let s = u32_at(&b, a);
        if s == 0 || s > MAX_SAMPLES {
            continue;
        }
        let body = 4 + 20 * s as usize;
        if a + body > len {
            continue;
        }
        let trailing = len - (a + body);
        if trailing == 0 || trailing > 2000 || u32_at(&b, a + 4) != 0 {
            continue;
        }
        if let Some((cs, c)) = start_tail(&b, a) {
            assert!(found.is_none(), "{}: more than one valid pair", p.display());
            found = Some((cs, a, s, c));
        }
    }
    let (cs, a, s, c) = found?;
    assert_eq!(
        cs + c.total(),
        a,
        "{}: the tail must end exactly where the samples begin",
        p.display()
    );
    Some(Track {
        name: name(p),
        bytes: b,
        tail: c,
        start_tail: cs,
        start_samples: a,
        s_samples: s,
    })
}

fn all() -> Option<Vec<Track>> {
    let files = track_trk_files()?;
    let mut out = Vec::new();
    for p in &files {
        out.push(summary(p).unwrap_or_else(|| panic!("could not close the tail of {}", p.display())));
    }
    (!out.is_empty()).then_some(out)
}

fn sam_bytes() -> Option<Vec<u8>> {
    let root = game_root()?;
    for name in ["LeMans.sam", "lemans.sam", "LEMANS.SAM"] {
        let p = root.join("Data").join(name);
        if p.is_file() {
            return std::fs::read(p).ok();
        }
    }
    None
}

#[test]
fn samples_point_to_wav_in_lemans_sam() {
    let Some(sb) = sam_bytes() else {
        eprintln!("NOTE: LeMans.sam not found; test skipped.");
        return;
    };
    let Some(ps) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let p0 = &ps[0];
    let base = p0.start_samples;
    let s = p0.s_samples;
    assert_eq!(s, 56, "S in the 14 tracks");
    let mut n_wav = 0usize;
    let mut rates = std::collections::BTreeMap::<u32, usize>::new();
    for i in 0..s as usize {
        let o = base + 4 + 20 * i;
        let off = u32_at(&p0.bytes, o) as usize;
        assert!(off + 44 <= sb.len(), "sample {i}: offset inside the .sam");
        assert_eq!(&sb[off..off + 4], b"RIFF", "sample {i}: RIFF");
        assert_eq!(&sb[off + 8..off + 12], b"WAVE", "sample {i}: WAVE");
        let fmt = u16::from_le_bytes([sb[off + 20], sb[off + 21]]);
        let ch = u16::from_le_bytes([sb[off + 22], sb[off + 23]]);
        let rate = u32_at(&sb, off + 24);
        let bits = u16::from_le_bytes([sb[off + 34], sb[off + 35]]);
        assert_eq!(fmt, 1, "sample {i}: PCM");
        assert_eq!(ch, 1, "sample {i}: mono");
        assert_eq!(bits, 16, "sample {i}: 16 bits");
        assert!(
            [11025u32, 22050, 44100].contains(&rate),
            "sample {i}: rate {rate} outside {{11025,22050,44100}}"
        );
        *rates.entry(rate).or_insert(0) += 1;
        n_wav += 1;
    }
    assert_eq!(n_wav, 56, "56 WAV no .sam");
    eprintln!("NOTE: 56 samples, all mono 16-bit PCM WAV; rates {rates:?}.");
}

#[test]
fn the_16_bytes_of_each_sample_beyond_offset() {
    let Some(sb) = sam_bytes() else {
        eprintln!("NOTE: LeMans.sam not found; test skipped.");
        return;
    };
    let Some(ps) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let p0 = &ps[0];
    let base = p0.start_samples;
    let s = p0.s_samples;
    let mut eq_size = 0usize;
    let mut eq_rate = 0usize;
    let mut offs = std::collections::BTreeSet::new();
    let mut dups = 0usize;
    let (mut f4_min, mut f4_max) = (u32::MAX, 0u32);
    let mut n_largest_len = 0usize;
    for i in 0..s as usize {
        let o = base + 4 + 20 * i;
        let off = u32_at(&p0.bytes, o) as usize;
        let f4 = u32_at(&p0.bytes, o + 4);
        let f8 = u32_at(&p0.bytes, o + 8);
        let len = u32_at(&p0.bytes, o + 16);
        let rate = u32_at(&sb, off + 24);
        let riff = u32_at(&sb, off + 4);
        let wav_total = riff + 8;
        assert!(wav_total <= len, "sample {i}: WAV ({wav_total}) > len ({len})");
        if wav_total == len {
            eq_size += 1;
        } else {
            n_largest_len += 1;
        }
        if rate == f8 {
            eq_rate += 1;
        }
        if !offs.insert(off) {
            dups += 1;
        }
        assert!((1..=0x4000).contains(&f4), "sample {i}: gain {f4} outside 1..=0x4000");
        f4_min = f4_min.min(f4);
        f4_max = f4_max.max(f4);
    }
    assert_eq!(eq_size, 43, "+0x10 == size of the WAV");
    assert_eq!(eq_rate, 31, "+0x08 == rate of the WAV");
    assert_eq!(offs.len(), 50, "distinct offsets");
    assert_eq!(dups, 6, "entries that repeat an offset");
    assert_eq!(f4_min, 3000);
    assert_eq!(f4_max, 16384);
    eprintln!(
        "NOTE: +0x10=size in {eq_size}/56; +0x08=rate in {eq_rate}/56; {n_largest_len} with +0x10 > size; {}/50 offsets (6 repeated); +0x04 ∈ [{f4_min},{f4_max}].",
        offs.len()
    );
}

#[test]
fn list_node_and_32_u32_plus_4_u8_and_fields_match() {
    let Some(ps) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(ps.len(), 14);
    let mut total_nodes = 0usize;
    for p in &ps {
        assert_eq!(p.tail.flag, 1, "{}: the header flag", p.name);
        assert!(p.tail.nodes > 0);
        let d = p.start_tail + p.tail.part_d_start();
        for i in 0..p.tail.nodes as usize {
            let o = d + NODE_REC_BYTES * i;
            assert!(o + NODE_REC_BYTES <= p.bytes.len());
            let mut pts = [[0i32; 3]; 8];
            for (k, pt) in pts.iter_mut().enumerate() {
                for (c, v) in pt.iter_mut().enumerate() {
                    *v = i32_at(&p.bytes, o + 4 * (3 * k + c));
                }
            }
            for a in 0..8 {
                for b in 0..8 {
                    for c in 0..3 {
                        let dif = (pts[a][c] as i64 - pts[b][c] as i64).abs();
                        assert!(
                            dif < 0x1_0000,
                            "{}: node {i}: |Δ| = {dif} does not fit an i16/2",
                            p.name
                        );
                    }
                }
            }
            for &idx in &[24usize, 26, 27, 28, 29] {
                let v = u32_at(&p.bytes, o + 4 * idx);
                assert!(v <= 0xfff, "{}: node {i}: angle #{idx} = {v} > 0xfff", p.name);
            }
            assert!(
                u32_at(&p.bytes, o + 4 * 25) > 0,
                "{}: node {i}: length 0",
                p.name
            );
            let _ = u32_at(&p.bytes, o + 4 * 31);
            let b129 = p.bytes[o + 129];
            let b130 = p.bytes[o + 130];
            assert!(b129 <= 1, "{}: node {i}: byte 129 = {b129}", p.name);
            assert!(b130 == 0 || b130 == 8, "{}: node {i}: byte 130 = {b130}", p.name);
            total_nodes += 1;
        }
        eprintln!(
            "NOTE {}: {} nodes of 132 B (32 u32 + 4 u8) in part D @0x{:X}.",
            p.name,
            p.tail.nodes,
            d
        );
    }
    assert!(total_nodes > 5_000, "nodes in the 14 `.trk`: {total_nodes}");
    eprintln!("NOTE: {total_nodes} nodes; 12-bit angles and coordinate Δ < 0x10000 in all.");
}

#[test]
fn u32_extra_per_region_is_zero_in_14() {
    let Some(ps) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total = 0usize;
    for p in &ps {
        assert_eq!(p.tail.n, 33, "{}: N", p.name);
        let mut pos = p.start_tail + 4;
        for j in 0..p.tail.n {
            let m = u32_at(&p.bytes, pos) as usize;
            pos += 4 + m * SUBREC_BYTES;
            let extra = u32_at(&p.bytes, pos);
            pos += 4;
            assert_eq!(extra, 0, "{}: region {j}: extra = {extra}", p.name);
            total += 1;
        }
    }
    assert_eq!(total, 14 * 33, "regions in the 14");
    eprintln!("NOTE: the extra is 0 in {total}/462 regions of the 14 tracks.");
}
