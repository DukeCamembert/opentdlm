//! Tests of the fine layout of the `.trk` tail against the real files.
//!
//! Stand-alone file: it parses the two structures on its own (the ones read by `FUN_004248d0` and
//! the sample block) without using `src/trk.rs`. It asserts structure and counts, never content;
//! without the installation the tests pass with a note.

use std::path::PathBuf;

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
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

#[derive(Clone)]
struct Tail {
    n: u32,
    m: Vec<u32>,
    a_bytes: usize,
    b_bytes: usize,
    c_bytes: usize,
    nodes: i16,
    flag: i16,
    d_bytes: usize,
    trailing: usize,
}

impl Tail {
    fn total(&self) -> usize {
        self.a_bytes + self.b_bytes + self.c_bytes + 4 + self.d_bytes + self.trailing
    }
    fn sum_m(&self) -> usize {
        self.m.iter().map(|&x| x as usize).sum()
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
    let mut m = Vec::with_capacity(n as usize);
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
        m.push(mi);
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
        m,
        a_bytes,
        b_bytes,
        c_bytes,
        nodes,
        flag,
        d_bytes,
        trailing: 1,
    })
}

fn start_tail(b: &[u8], end: usize) -> Option<(usize, Tail)> {
    let lo = end.saturating_sub(SCAN_TAIL);
    let mut found: Option<(usize, Tail)> = None;
    for s in (lo..end).rev() {
        if let Some(c) = parse_tail(b, s, end) {
            assert!(
                found.is_none(),
                "more than one valid tail start closing at 0x{end:X}"
            );
            found = Some((s, c));
        }
    }
    found
}

struct Samples {
    start: usize,
    s: u32,
    trailing: usize,
}

fn candidate_samples(b: &[u8]) -> Vec<Samples> {
    let len = b.len();
    let mut found = Vec::new();
    for p in (len.saturating_sub(20_000)..len).rev() {
        if p + 8 > len {
            continue;
        }
        let s = u32_at(b, p);
        if s == 0 || s > MAX_SAMPLES {
            continue;
        }
        let body = 4 + 20 * s as usize;
        if p + body > len {
            continue;
        }
        let trailing = len - (p + body);
        if trailing == 0 || trailing > 2000 {
            continue;
        }
        if u32_at(b, p + 4) != 0 {
            continue;
        }
        found.push(Samples {
            start: p,
            s,
            trailing,
        });
    }
    found
}

struct Summary {
    name: String,
    len: usize,
    tail: Tail,
    start_tail: usize,
    samples: Samples,
    rectangles: Vec<[i32; 4]>,
    sample_block: Vec<u8>,
    rest: Vec<u8>,
}

fn rectangles(b: &[u8], s: usize) -> Vec<[i32; 4]> {
    let n = u32_at(b, s);
    let mut p = s + 4;
    let mut out = Vec::new();
    for _ in 0..n {
        let m = u32_at(b, p) as usize;
        p += 4;
        for _ in 0..m {
            let r = [0, 1, 2, 3].map(|k| {
                let o = p + 4 * k;
                i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
            });
            out.push(r);
            p += SUBREC_BYTES;
        }
        if n > 16 {
            p += 4;
        }
    }
    out
}

fn summary(p: &PathBuf) -> Option<Summary> {
    let b = std::fs::read(p).ok()?;
    let len = b.len();
    let mut chosen = None;
    for a in candidate_samples(&b) {
        if let Some((cs, c)) = start_tail(&b, a.start) {
            if chosen.is_some() {
                panic!("{}: more than one valid pair (tail, samples)", p.display());
            }
            chosen = Some((a, cs, c));
        }
    }
    let (a, cs, c) = chosen?;
    assert_eq!(
        cs + c.total(),
        a.start,
        "{}: the tail must end exactly where the samples begin",
        p.display()
    );
    let rects = rectangles(&b, cs);
    let end = a.start + 4 + 20 * a.s as usize;
    let sample_block = b[a.start..end].to_vec();
    let rest = b[end..].to_vec();
    Some(Summary {
        name: name(p),
        len,
        tail: c,
        start_tail: cs,
        samples: a,
        rectangles: rects,
        sample_block,
        rest,
    })
}

fn all() -> Option<Vec<Summary>> {
    let files = track_trk_files()?;
    let mut out = Vec::new();
    for p in &files {
        match summary(p) {
            Some(r) => out.push(r),
            None => panic!("could not close the tail of {}", p.display()),
        }
    }
    (!out.is_empty()).then_some(out)
}

#[test]
fn tail_closes_to_byte_in_14_trk() {
    let Some(rs) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(rs.len(), 14, "the 14 installed `.trk` files");
    for r in &rs {
        assert_eq!(
            r.start_tail + r.tail.total() + 4 + 20 * r.samples.s as usize + r.rest.len(),
            r.len,
            "{}: the sum of the tail must give the file size",
            r.name
        );
        assert_eq!(r.tail.trailing, 1, "{}: 1 B left after part D", r.name);
        assert_eq!(r.rest.len(), 353, "{}: the final 353 B", r.name);
        assert!(r.tail.n >= 3, "{}: N = {} nodes", r.name, r.tail.n);
        assert!(
            r.tail.nodes > 0,
            "{}: the node list has {} nodes",
            r.name,
            r.tail.nodes
        );
        eprintln!(
            "NOTE {}: file {} B; tail FUN_004248d0 = {} B (N={}, ΣM={}, S8={}, flag={}) @0x{:X}; samples S={} ({} B); 353 B unread.",
            r.name,
            r.len,
            r.tail.total(),
            r.tail.n,
            r.tail.sum_m(),
            r.tail.nodes,
            r.tail.flag,
            r.start_tail,
            r.samples.s,
            4 + 20 * r.samples.s as usize,
        );
    }
    let t2 = rs.iter().find(|r| r.name == "track02").expect("track02");
    assert_eq!(t2.len, 2_906_053);
    assert_eq!(t2.start_tail, 0x2B72C3);
    assert_eq!(t2.samples.start, 0x2C5200);
    assert_eq!(t2.tail.total(), 57_149, "o FUN_004248d0 do track02");
    assert_eq!(t2.samples.s, 56);
    assert_eq!(t2.tail.n, 33);
    assert_eq!(t2.tail.sum_m(), 692);
    assert_eq!(t2.tail.nodes, 341);
    assert_eq!(t2.tail.a_bytes, 11_340);
    assert_eq!(t2.tail.total(), 58_626 - (4 + 20 * 56) - 353);
}

#[test]
fn samples_are_u32_more_20_times_s() {
    let Some(rs) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for r in &rs {
        assert_eq!(r.samples.s, 56, "{}: the S of the samples", r.name);
        assert_eq!(
            r.len - r.samples.start,
            4 + 20 * r.samples.s as usize + 353,
            "{}: the sample block + the 353 B",
            r.name
        );
        assert_eq!(r.samples.trailing, r.rest.len());
        assert_eq!(r.samples.trailing, 353, "{}: the 353 B", r.name);
    }
    eprintln!("NOTE: S = 56 in the 14 tracks; sample block = 4 + 20×56 = 1124 B.");
}

#[test]
fn the_353_bytes_finals_and_trailer_32() {
    let Some(rs) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for r in &rs {
        assert_eq!(r.rest.len(), 353, "{}: the 353 B", r.name);
    }
    let t = &rs[0].rest[353 - 32..];
    for r in &rs {
        assert_eq!(
            &r.rest[353 - 32..],
            t,
            "{}: the 32 B trailer must be the same",
            r.name
        );
    }
    let base = &rs[0].rest;
    let mut vary: Vec<usize> = Vec::new();
    for i in 0..353 {
        if rs.iter().any(|r| r.rest[i] != base[i]) {
            vary.push(i);
        }
    }
    assert!(
        vary.is_empty(),
        "the 353 B block should be the same in the 14; {vary:?} vary"
    );
    let not_zero: Vec<usize> = (0..353).filter(|&i| base[i] != 0).collect();
    eprintln!(
        "NOTE: 353 B — {} non-zero positions; {} positions vary between tracks; the trailer = {:02x?} (32 B, the same in the 14).",
        not_zero.len(),
        vary.len(),
        t
    );
    eprintln!("NOTE: positions that vary (offset in the 353 block): {vary:?}");
}

#[test]
fn table_records_are_valid_rectangles() {
    let Some(rs) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total = 0usize;
    for r in &rs {
        for (i, &[xmin, xmax, zmin, zmax]) in r.rectangles.iter().enumerate() {
            assert!(
                xmin <= xmax,
                "{}: record {i} — xmin {xmin} > xmax {xmax}",
                r.name
            );
            assert!(
                zmin <= zmax,
                "{}: record {i} — zmin {zmin} > zmax {zmax}",
                r.name
            );
        }
        assert_eq!(
            r.rectangles.len(),
            r.tail.sum_m(),
            "{}: one rectangle per M_i",
            r.name
        );
        total += r.rectangles.len();
        eprintln!(
            "NOTE {}: {} rectangles in {} regions.",
            r.name,
            r.rectangles.len(),
            r.tail.n
        );
    }
    assert!(total >= 4_000, "rectangles in the 14 `.trk`: {total}");
    eprintln!("NOTE: {total} rectangles, all with xmin ≤ xmax and zmin ≤ zmax.");
}

#[test]
fn sample_block_is_equal_in_14() {
    let Some(rs) = all() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let base = &rs[0].sample_block;
    assert_eq!(base.len(), 4 + 20 * 56, "u32 S + S×20 B");
    for r in &rs {
        assert_eq!(
            &r.sample_block, base,
            "{}: the sample block must be the same as that of {}",
            r.name, rs[0].name
        );
    }
    assert_eq!(u32_at(base, 4), 0, "the offset of the 1st sample");
    let mut len_sum = 0u64;
    for i in 0..56usize {
        let r = 4 + 20 * i;
        assert!(u32_at(base, r + 16) > 0, "sample {i}: length > 0");
        len_sum += u32_at(base, r + 16) as u64;
    }
    eprintln!("NOTE: the same sample block in the 14; Σ(+0x10) = {len_sum} B.");
}
