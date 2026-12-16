//! The wrong-way warning: the first part of `FUN_00474b90` (`0x474b90..0x474dc2`).
//!
//! The player's heading is compared with the angle of the nodes `+0x540 ± 2`: with more than 90° of
//! difference in both, the car is going backwards. The line `0x68` is only spoken when the flag
//! rises. The text «WRONG WAY!» belongs to [`crate::race_notices`].

use lm24_engine::track::NodeTrack;

/// The commentator's line (`g_dwComPlay(0x68)`).
pub const WRONG_WAY_LINE: u32 = 0x68;

/// Is the car facing the wrong way? `pos` in `raw`, `node_540` is the car's node. `None` without
/// nodes.
pub fn to_opposite(p: &NodeTrack, pos: [i32; 3], orient: &[i16; 9], node_540: i32) -> Option<bool> {
    let n = p.nodes.len() as i32;
    // `+0xa8` and `+0xb4`: the 3rd column, without `y`.
    let v = lm24_engine::car_shadow::normalize_i16([orient[2], 0, orient[8]]);
    let heading = crate::chase_camera::angle_4532b0(i32::from(v[0]), i32::from(v[2]));
    let (mut before, mut after) = (node_540 - 2, node_540 + 2);
    if before < 0 {
        before += n;
    }
    if after >= n {
        after -= n;
    }
    let (before, after) = (usize::try_from(before).ok()?, usize::try_from(after).ok()?);
    let mut angles = [*p.headings_4e.get(after)?, *p.headings_4e.get(before)?];
    let node = p.nodes.get(after)?;
    if node.pit_lane != 0 {
        let (mut to_center, mut to_middle) = (0i32, 0i32);
        for k in 0..3 {
            let d = (node.center[k] >> 6).wrapping_sub(pos[k] >> 6);
            let half = |q: usize| {
                i32::from(((node.odd_edges[q][k] >> 6) - (node.center[k] >> 6)) as i16) >> 1
            };
            to_center = to_center.wrapping_add(d.wrapping_abs());
            to_middle = to_middle
                .wrapping_add(d.wrapping_add(half(0)).wrapping_add(half(1)).wrapping_abs());
        }
        if to_center > to_middle {
            angles = [node.angles[1], p.nodes.get(before)?.angles[1]];
        }
    }
    Some(
        angles
            .iter()
            .all(|&a| (0x401..0xc00).contains(&(heading.wrapping_sub(i32::from(a)) & 0xfff))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track02_node_heading_separates_direction() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let trk = lm24_core::game_dir::data_dir(&root).join("track02").join("track02.trk");
        let trk = lm24_data::trk::TrkFile::open(trk).expect("o .trk");
        let t = lm24_data::trk_nodes::Table::from_trk(&trk).expect("the table");
        let p = NodeTrack::from_table(
            &t,
            lm24_engine::track::Alignment {
                translation: [0.0; 2],
                height: 0.0,
                rms: 0.0,
                maximum: 0.0,
            },
        );
        let n = p.nodes.len();
        let (mut right, mut wrong) = (0, 0);
        for i in 0..n {
            let (a, b) = (p.nodes[i].center, p.nodes[(i + 1) % n].center);
            let d = [0, 2].map(|k| f64::from(b[k] - a[k]));
            let l = d[0].hypot(d[1]).max(1.0);
            let f = d.map(|x| (x / l * 4096.0) as i16);
            let o = |s: i16| [f[1] * s, 0, f[0] * s, 0, 0x1000, 0, -f[0] * s, 0, f[1] * s];
            right += usize::from(to_opposite(&p, a, &o(1), i as i32) == Some(false));
            wrong += usize::from(to_opposite(&p, a, &o(-1), i as i32) == Some(true));
        }
        println!("{n} nodes: {right} right, {wrong} wrong way");
        assert_eq!((right, wrong), (n, n));
    }
}
