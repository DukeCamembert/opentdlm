//! The rule from the texture id of the `.trk` to the position in the `.tex`, and a list of known
//! pairs seen in the game, used to check it.
//!
//! Field `+0x10` of each triangle of the `.trk` is the material id (0-based), and the `u16` at
//! `+0x08` of that record is the engine's texture id (`99 + .tex node index`). So face `i` uses
//! `materials[i] − 99`; see [`tex_rule_to_id`].

/// Known pairs of `track02`: `(.trk id, texture name in the .tex)`, seen on screen. This is a check
/// of the rule, not the rule itself.
pub const MAP_TRACK02: &[(i32, &str)] = &[
    // Id 0: the Michelin board
    (0, "MICH2"),
    // --- Surfaces and run-off areas
    (3, "X-GRASS1"),
    (4, "OHIL"),       // terrain around the track
    (5, "OTENT2"),
    (15, "OXROAD1"),   // track asphalt, including the pits
    (52, "OBROCK1"),   // strip of terrain with slopes
    (104, "SAND-1"),   // gravel of the run-off area
    (105, "X-GRASS2"),
    (107, "X-GRASS3"),
    // --- Trackside objects
    (20, "KXTREE-F"), // "wall of trees" (surrounding forest)
    (21, "KXTREE-G"), // same
    (22, "KXTREE-H"), // same
    (29, "AD-CHAM2"), // Champion board
    (33, "A_BARRE2"),
    (34, "AD-MODI1"),
    (41, "A_DOME"),
    (42, "A_BARRER"), // barrier: a thin strip (1.9 u² on the whole track); the rule gives index 92
    (69, "A_BAR1"),
    (93, "CROWD"),    // spectators
    (94, "CROWD2"),   // spectators (the 2nd crowd)
    // --- To be confirmed
    (116, "89"),      // blue/white grandstand roof (the owner gave index 89; the rule agrees)
];

/// The correction table of a track, by its name (e.g. `"TRACK02"`). Only `track02` has one; the
/// others return an empty list.
pub fn track_map(name: &str) -> &'static [(i32, &'static str)] {
    if name.eq_ignore_ascii_case("track02") {
        MAP_TRACK02
    } else {
        &[]
    }
}

/// The rule that links the face id to the texture.
///
/// `table` is what [`crate::trk::TrkFile::ids_texture`] returns: the engine's texture id of each
/// material record. The engine's list is built in `.tex` order (`LoadTrackTextures`, `0x100054d0`
/// of `d3ddll.dll`) and `FindTextureSource` (`0x10008880`) returns `index + 99`, so:
///
/// ```text
/// texture(face i) = table[i] - 99     (the face id is 0-based)
/// ```
///
/// Returns `None` if the id is negative, the record does not exist or the value gives no valid
/// index.
pub fn tex_rule_to_id(table: &[Option<i32>], id: i32) -> Option<usize> {
    if id < 0 {
        return None;
    }
    let c6 = (*table.get(id as usize)?)?;
    let tex = c6 - 99;
    (tex >= 0).then_some(tex as usize)
}
