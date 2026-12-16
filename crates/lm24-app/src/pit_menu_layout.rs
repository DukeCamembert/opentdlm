//! Pit menu: geometry and data of `FUN_0040ac00` and the `#`/`|` parser
//! (`FUN_0048ee70`/`0048edd0`). Pure functions; paging and closing (`FUN_004842c0`) are in
//! `branches.rs::menu_step`.

pub const LINE_HEIGHT: i32 = 0x1e;
pub const BLOCK_HEIGHT_4: i32 = 0x4b;

/// Background icon: `0x2a` if selected, else `0x29`.
pub fn sprite_line(i: usize, selected: usize) -> u32 {
    if i == selected {
        0x2a
    } else {
        0x29
    }
}

/// Position of the title text, (dx, dy) relative to (x, y): selected (-0x52,+7), others (-0x53,+6).
pub fn desloc_title(selected: bool) -> (i32, i32) {
    if selected {
        (-0x52, 7)
    } else {
        (-0x53, 6)
    }
}

/// Greyed pages: 4 if `0x6eae10 != 1`; 5 except when (`0x6ea98c==5 && 1eb8==0x3c && 1eb0==0`).
pub fn gray(
    page: usize,
    race_6eae10: i32,
    mode_6ea98c: i32,
    driver_1eb8: i32,
    time_1eb0: i32,
) -> bool {
    match page {
        4 => race_6eae10 != 1,
        5 => !(mode_6ea98c == 5 && driver_1eb8 == 0x3c && time_1eb0 == 0),
        _ => false,
    }
}

/// Value of lines 2 and 4 of the summary: `trunc(v / divider · 100.0)`.
pub fn percentage(v: i32, divider: f32) -> i32 {
    (v as f32 / divider * 100.0) as i32
}
/// Fuel (`car+0x2090`, scale 2^24).
pub fn pct_fuel(v: i32) -> i32 {
    percentage(v, 16777216.0)
}
/// Damage (`car+0x1ed0`, /300).
pub fn pct_damage(v: i32) -> i32 {
    percentage(v, 300.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_sprites() {
        assert_eq!(sprite_line(2, 2), 0x2a);
        assert_eq!(sprite_line(1, 2), 0x29);
    }

    #[test]
    fn gray_and_percentages() {
        assert!(gray(4, 0, 0, 0, 0));
        assert!(!gray(4, 1, 0, 0, 0));
        assert!(!gray(5, 1, 5, 0x3c, 0));
        assert!(gray(5, 1, 5, 0x3c, 1));
        assert!(!gray(0, 0, 0, 0, 0));
        assert_eq!(pct_fuel(0x100_0000), 100);
        assert_eq!(pct_fuel(0x80_0000), 50);
        assert_eq!(pct_damage(150), 50);
    }
}

/// Titles of the 7 pages, languages EN FR DE ES IT PT.
pub const TITLES: [[&str; 6]; 7] = [
    ["TYRES", "PNEUS", "REIFEN", "NEUM", "PNEUMATICI", "PNEUS"],
    [
        "STEERING",
        "DIRECTION",
        "LENKUNG",
        "DIRECCIÓN",
        "STERZO",
        "DIRECÇÃO",
    ],
    [
        "FUEL",
        "CARBURANT",
        "TREIBSTOFF",
        "COMBUST",
        "CARB",
        "COMBUST.",
    ],
    [
        "DOWNFORCE",
        "AERO.",
        "ANPRESSDRUCK ",
        "AERODINÁMICO",
        "AERODINAMICA",
        "AERODINÂMICA",
    ],
    ["DAMAGE", "DEGATS", "SCHADEN", "DAÑOS", "DANNI", "DANOS"],
    [
        "SAVE GAME",
        "ENREGISTRER",
        "SPIEL SPEICHERN",
        "GUARDAR JUEGO",
        "SALVA GIOCO",
        "GUARDAR JOGO",
    ],
    ["DONE", "TERMINE", "FERTIG", "HECHO", "FATTO", "ACABADO"],
];

/// Title of the page (0..6) in the language (0..5).
pub fn title(page: usize, language: u32) -> &'static str {
    TITLES[page.min(6)][(language as usize).min(5)]
}

/// The `f32` at `0x49a690` (`0x3ff33333` = 1.9 in single precision).
pub const TIME_FACTOR_IN_LE_MANS: f32 = f32::from_bits(0x3ff3_3333);

/// Time of the sub-list (`FUN_0040ac00`): `v` in 1/30 s; negative gives "-:--.--", else "SS.cc".
pub fn time_text(v: i32, k7: bool) -> String {
    if v < 0 {
        return "-:--.--".to_string();
    }
    let v = if k7 {
        crate::qualifying::floor_494cd0(f64::from(v) * f64::from(TIME_FACTOR_IN_LE_MANS))
            .unwrap_or(v)
    } else {
        v
    };
    let t = (v as i64 * 100 / 30) as i32;
    format!(
        "{}{}.{}{}",
        (t / 1000) % 6,
        (t / 100) % 10,
        (t / 10) % 10,
        t % 10
    )
}

#[cfg(test)]
mod tests_titles {
    use super::*;
    #[test]
    fn titles_is_sublist_time() {
        assert_eq!(title(0, 1), "PNEUS");
        assert_eq!(title(6, 0), "DONE");
        assert_eq!(time_text(-1, false), "-:--.--");
        assert_eq!(time_text(30, false), "01.00");
        assert_eq!(time_text(1800, false), "00.00");
        assert_eq!(time_text(180, true), "11.36");
        assert_eq!(time_text(1, true), "00.03");
    }
}
