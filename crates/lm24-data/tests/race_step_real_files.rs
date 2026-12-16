//! Tests of the race step (`RaceSimulateCars`, `0x47a5e0`) against the real files: the track
//! regions.
//!
//! `CarRegionFlags` (`0x459a20`, called at `0x47a6ed`) walks regions 13..18, tests the box of each
//! one against the `(x, z)` of the car (`body+0x20`, `body+0x28`) and sets one bit per region.
//! Region 16 is the pit lane.

use std::path::PathBuf;


pub const RACE_SIMULATE_CARS: u32 = 0x0047_a5e0;
pub const CAR_REGION_FLAGS: u32 = 0x0045_9a20;
pub const FUN_0047C210: u32 = 0x0047_c210;
pub const SITE_REGION_FLAGS: u32 = 0x0047_a6ed;
pub const SITE_REGION16: u32 = 0x0047_a769;
pub const SITE_REGION16_GATE: u32 = 0x0047_cd65;
pub const REGION_TABLE: u32 = 0x006f_b784;
pub const BIT_TABLE: u32 = 0x004a_7900;

pub const PIT_REGION: usize = 0x10;
pub const REGIONS: usize = 33;
pub const MIN_REGION: usize = 0x0d;
pub const MAX_REGION_EXCL: usize = 0x13;
pub const OFF_BODY_REGION: i32 = 0xd8;
pub const OFF_OFF_TRACK: i32 = 0x21c4;
pub const MASK_OUTSIDE_TRACK: u32 = 0xc000;

pub const fn region_bit(i: usize) -> u32 {
    1u32 << i
}


const SUBREC_BYTES: usize = 16;
const NODE_REC_BYTES: usize = 132;
const SCAN_TAIL: usize = 400_000;
const FIXED_END: usize = 353 + 4 + 20 * 56;

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i32_at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i16_at(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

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

struct Tail {
    n: u32,
    a_bytes: usize,
    b_bytes: usize,
    c_bytes: usize,
    nodes: i16,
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
        p += mi as usize * SUBREC_BYTES;
        if p > end {
            return None;
        }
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
    p += 4;
    if nodes < 0 {
        return None;
    }
    p += nodes as usize * NODE_REC_BYTES;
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
    })
}

fn start_tail(b: &[u8], end: usize) -> Option<(usize, Tail)> {
    let lo = end.saturating_sub(SCAN_TAIL);
    let mut found = None;
    for s in (lo..end.saturating_sub(4)).rev() {
        if u32_at(b, s) != REGIONS as u32 {
            continue;
        }
        if let Some(c) = parse_tail(b, s, end) {
            assert!(found.is_none(), "more than one tail start at 0x{end:X}");
            found = Some((s, c));
        }
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ret {
    pub xmin: i32,
    pub xmax: i32,
    pub zmin: i32,
    pub zmax: i32,
}

impl Ret {
    pub fn contain(&self, x: i32, z: i32) -> bool {
        self.xmin <= x && x <= self.xmax && self.zmin <= z && z <= self.zmax
    }
}

pub struct Track {
    pub name: String,
    pub regions: Vec<Vec<Ret>>,
    pub nodes: Vec<[i32; 3]>,
}

impl Track {
    pub fn fun_47c210(&self, group: usize, x: i32, z: i32) -> bool {
        self.regions
            .get(group)
            .is_some_and(|rs| rs.iter().any(|r| r.contain(x, z)))
    }

    pub fn car_region_flags(&self, x: i32, z: i32) -> u32 {
        let mut bits = 0u32;
        for i in MIN_REGION..MAX_REGION_EXCL {
            if self.fun_47c210(i, x, z) {
                bits |= region_bit(i);
            }
        }
        bits
    }

    pub fn outside_track(&self, x: i32, z: i32) -> bool {
        (self.car_region_flags(x, z) & MASK_OUTSIDE_TRACK) != 0
    }
}

fn load(path: &PathBuf) -> Option<Track> {
    let b = std::fs::read(path).ok()?;
    let end = b.len().checked_sub(FIXED_END)?;
    let (s, c) = start_tail(&b, end)?;

    let n = u32_at(&b, s) as usize;
    let mut p = s + 4;
    let mut regions = Vec::with_capacity(n);
    for _ in 0..n {
        let mi = u32_at(&b, p) as usize;
        p += 4;
        let mut rs = Vec::with_capacity(mi);
        for _ in 0..mi {
            rs.push(Ret {
                xmin: i32_at(&b, p),
                xmax: i32_at(&b, p + 4),
                zmin: i32_at(&b, p + 8),
                zmax: i32_at(&b, p + 12),
            });
            p += SUBREC_BYTES;
        }
        if n > 16 {
            p += 4;
        }
        regions.push(rs);
    }
    assert_eq!(regions.len(), c.n as usize, "the N of the pair and of the pass must match");

    let d = s + c.a_bytes + c.b_bytes + c.c_bytes + 4;
    let mut nodes = Vec::with_capacity(c.nodes as usize);
    for j in 0..c.nodes as usize {
        let o = d + j * NODE_REC_BYTES;
        nodes.push([i32_at(&b, o), i32_at(&b, o + 4), i32_at(&b, o + 8)]);
    }

    Some(Track {
        name: path.to_string_lossy().into_owned(),
        regions,
        nodes,
    })
}

fn all() -> Option<Vec<Track>> {
    let files = track_trk_files()?;
    let mut out = Vec::new();
    for f in &files {
        out.push(load(f).unwrap_or_else(|| panic!("could not close {}", f.display())));
    }
    (!out.is_empty()).then_some(out)
}


#[test]
fn the_33_regions_and_region_16() {
    let Some(ps) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(ps.len(), 14, "the 14 installed `.trk` files");
    for p in &ps {
        assert_eq!(p.regions.len(), REGIONS, "{}: N regions", p.name);
        assert!(
            !p.regions[PIT_REGION].is_empty(),
            "{}: region 16 has rectangles",
            p.name
        );
        for (i, rs) in p.regions.iter().enumerate() {
            for r in rs {
                assert!(
                    r.xmin <= r.xmax && r.zmin <= r.zmax,
                    "{}: region {i} — invalid rectangle {r:?}",
                    p.name
                );
            }
        }
        eprintln!(
            "NOTE {}: N={} nodes={} rectangles(r16)={}",
            p.name,
            p.regions.len(),
            p.nodes.len(),
            p.regions[PIT_REGION].len()
        );
    }
}

#[test]
fn region_16_and_pit_and_17_catches_nodes() {
    let Some(ps) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &ps {
        let no_pit = p.nodes.iter().filter(|n| p.fun_47c210(PIT_REGION, n[0], n[2])).count();
        assert_eq!(no_pit, 0, "{}: nodes inside region 16 (the pit)", p.name);
    }
    for name in ["track06.trk", "track16.trk"] {
        let p = ps.iter().find(|p| p.name.ends_with(name)).expect(name);
        let inside = p.nodes.iter().filter(|n| p.fun_47c210(17, n[0], n[2])).count();
        assert_eq!(
            inside,
            p.nodes.len(),
            "{}: all nodes inside region 17",
            p.name
        );
        let bit = p.car_region_flags(p.nodes[0][0], p.nodes[0][2]);
        assert_ne!(bit & region_bit(17), 0, "{}: bit of region 17", p.name);
    }
}

#[test]
fn region_bits_are_one_per_region() {
    assert_eq!(region_bit(13), 0x2000);
    assert_eq!(region_bit(14), 0x4000);
    assert_eq!(region_bit(15), 0x8000);
    assert_eq!(region_bit(16), 0x10000);
    assert_eq!(region_bit(17), 0x20000);
    assert_eq!(region_bit(18), 0x40000);
    assert_eq!(region_bit(14) | region_bit(15), MASK_OUTSIDE_TRACK);

    let Some(ps) = all() else {
        return;
    };
    let window = (MIN_REGION..MAX_REGION_EXCL).fold(0u32, |a, i| a | region_bit(i));
    for p in &ps {
        for n in &p.nodes {
            let bits = p.car_region_flags(n[0], n[2]);
            assert_eq!(bits & !window, 0, "{}: bits outside the window 13..18", p.name);
        }
    }
}

#[test]
fn region_test_is_one_box_test() {
    let Some(ps) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &ps {
        let r = p.regions[PIT_REGION][0];
        let cx = r.xmin + (r.xmax - r.xmin) / 2;
        let cz = r.zmin + (r.zmax - r.zmin) / 2;
        assert!(p.fun_47c210(PIT_REGION, cx, cz), "{}: centre inside", p.name);
        assert!(
            p.car_region_flags(cx, cz) & region_bit(PIT_REGION) != 0,
            "{}: bit 0x10000 at the centre",
            p.name
        );
        assert!(!p.fun_47c210(PIT_REGION, i32::MAX, i32::MAX), "{}", p.name);
    }
}

#[test]
fn step_addresses() {
    assert_eq!(RACE_SIMULATE_CARS, 0x0047_a5e0);
    assert_eq!(CAR_REGION_FLAGS, 0x0045_9a20);
    assert_eq!(FUN_0047C210, 0x0047_c210);
    assert_eq!(SITE_REGION_FLAGS, 0x0047_a6ed);
    assert_eq!(SITE_REGION16, 0x0047_a769);
    assert_eq!(SITE_REGION16_GATE, 0x0047_cd65);
    assert_eq!(REGION_TABLE, 0x006f_b784);
    assert_eq!(BIT_TABLE, 0x004a_7900);
    assert_eq!(OFF_BODY_REGION, 0xd8);
    assert_eq!(OFF_OFF_TRACK, 0x21c4);
}

#[test]
fn box_formula_and_from_47c210() {
    let r = Ret {
        xmin: 100,
        xmax: 200,
        zmin: -50,
        zmax: -10,
    };
    assert!(r.contain(100, -50), "corner");
    assert!(r.contain(200, -10), "corner");
    assert!(r.contain(150, -30), "centre");
    assert!(!r.contain(99, -30), "x below");
    assert!(!r.contain(201, -30), "x above");
    assert!(!r.contain(150, -51), "z below");
    assert!(!r.contain(150, -9), "z above");
}
