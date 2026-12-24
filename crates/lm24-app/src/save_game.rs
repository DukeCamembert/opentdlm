//! Saving the game: `WriteCareerSave` (`0x100445c0`) of screen 20, the 192,640 bytes of the `.sav`
//! ([`Championship::to_sav`]) in `<profile folder>/Save/<name>.sav`.
//!
//! The original writes to `Data\Save` of the installation; this rewrite never writes to the game
//! folder. The list of screen 20 joins both places ([`saved_games`]).

use std::path::{Path, PathBuf};

use lm24_core::game_dir;
use lm24_data::car_table::CarTable;
use lm24_engine::frontend::{self, Menus};

/// The saves folder of the rewrite: `Save/` next to the profile's `lemans.ini`.
pub fn save_folder(profile: Option<&crate::profile::PlayerProfile>) -> PathBuf {
    let ini = profile.map_or_else(
        || crate::profile::profile_path(std::env::var("LM24_INI").ok().as_deref()),
        |p| p.path.clone(),
    );
    ini.parent()
        .map_or_else(|| PathBuf::from("Save"), |p| p.join("Save"))
}

/// The saved games: those of the rewrite's folder and of `Data\Save` of the installation, without
/// repeats, in order.
pub fn saved_games(profile: Option<&crate::profile::PlayerProfile>) -> Vec<String> {
    let mut names = frontend::install_saved_games();
    if let Ok(e) = std::fs::read_dir(save_folder(profile)) {
        for p in e.filter_map(|e| e.ok().map(|e| e.path())) {
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sav")) {
                // The original cuts the name at the 1st `.` (`DrawSaveGameMenu`).
                if let Some(n) = p
                    .file_name()
                    .and_then(|s| s.to_string_lossy().split('.').next().map(str::to_string))
                    .filter(|n| !n.is_empty())
                {
                    if !names.iter().any(|j| j.eq_ignore_ascii_case(&n)) {
                        names.push(n);
                    }
                }
            }
        }
    }
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names.truncate(frontend::SAVE_MAXIMUM);
    names
}

/// The path of `<name>.sav`: that of the profile folder, else that of `Data\\Save` of the
/// installation.
fn sav_path(profile: Option<&crate::profile::PlayerProfile>, name: &str) -> PathBuf {
    let our = save_folder(profile).join(format!("{name}.sav"));
    if our.is_file() {
        our
    } else {
        game_dir::data_dir(&game_dir::root())
            .join("Save")
            .join(format!("{name}.sav"))
    }
}

/// The header (`Save: <ctime>`) of `<name>.sav` (`ReadSaveHeader`); `None` if unreadable.
pub fn game_header(profile: Option<&crate::profile::PlayerProfile>, name: &str) -> Option<String> {
    lm24_data::sav::SavFile::open(sav_path(profile, name))
        .ok()
        .map(|s| s.header_line())
}

/// Loads `<name>.sav` (`LoadCareerSave`): first from the profile folder, else from `Data\\Save` of
/// the installation.
pub fn load(
    profile: Option<&crate::profile::PlayerProfile>,
    name: &str,
) -> Result<frontend::Championship, String> {
    let our = save_folder(profile).join(format!("{name}.sav"));
    let path = if our.is_file() {
        our
    } else {
        game_dir::data_dir(&game_dir::root())
            .join("Save")
            .join(format!("{name}.sav"))
    };
    let sav = lm24_data::sav::SavFile::open(&path)
        .map_err(|e| format!("{}: {e:?}", path.display()))?;
    Ok(frontend::Championship::from_sav(&sav))
}

/// The `<name>.lma` (`mode` 0) or `.lmp` (1) opened by *Load* on screen 28: from the profile
/// folder, else from the installation.
pub fn recorded_race(
    profile: Option<&crate::profile::PlayerProfile>,
    name: &str,
    mode: u32,
) -> Option<PathBuf> {
    let file = race_name(name, mode);
    [
        save_folder(profile).join(&file),
        game_dir::data_dir(&game_dir::root())
            .join("Save")
            .join(&file),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// `%s.lma` with `DAT_006eae10 == 0`, else `%s.lmp` (`FUN_0042cbb0`).
pub fn race_name(name: &str, mode: u32) -> String {
    format!("{name}.{}", if mode == 0 { "lma" } else { "lmp" })
}

/// Deletes `<name>` (`FUN_10044750`): the `.sav` (if that fails, nothing else is deleted) and then
/// the `.lma` and the `.lmp`.
pub fn erase(profile: Option<&crate::profile::PlayerProfile>, name: &str) -> Result<(), String> {
    let folder = save_folder(profile);
    let sav = folder.join(format!("{name}.sav"));
    std::fs::remove_file(&sav).map_err(|e| format!("{}: {e}", sav.display()))?;
    for ext in ["lma", "lmp"] {
        let _ = std::fs::remove_file(folder.join(format!("{name}.{ext}")));
    }
    Ok(())
}

/// Copies the snapshots `<origin>.lma`/`.lmp` to `<destination>.lma`/`.lmp`, as `DrawSaveGameMenu`
/// does.
pub fn copy_snapshots(
    profile: Option<&crate::profile::PlayerProfile>,
    origin: &str,
    destination: &str,
) -> usize {
    if origin.is_empty() || origin.eq_ignore_ascii_case(destination) {
        return 0;
    }
    let folder = save_folder(profile);
    let install = game_dir::data_dir(&game_dir::root()).join("Save");
    let mut copied = 0;
    for ext in ["lma", "lmp"] {
        let name = format!("{origin}.{ext}");
        let font = [folder.join(&name), install.join(&name)]
            .into_iter()
            .find(|p| p.is_file());
        if let Some(f) = font {
            if std::fs::create_dir_all(&folder).is_ok()
                && std::fs::copy(&f, folder.join(format!("{destination}.{ext}"))).is_ok()
            {
                copied += 1;
            }
        }
    }
    copied
}

/// What `DrawSaveGameMenu` (`0x10044c60`) does to the snapshots after saving.
pub fn update_snapshots(
    profile: Option<&crate::profile::PlayerProfile>,
    origin: &str,
    destination: &str,
) -> usize {
    if !origin.eq_ignore_ascii_case("default") {
        return copy_snapshots(profile, origin, destination);
    }
    if destination.eq_ignore_ascii_case("default") {
        return 0;
    }
    let folder = save_folder(profile);
    let _ = std::fs::remove_file(folder.join("default.sav"));
    let install = game_dir::data_dir(&game_dir::root()).join("Save");
    let mut n = 0;
    for ext in ["lma", "lmp"] {
        let target = folder.join(format!("{destination}.{ext}"));
        let _ = std::fs::remove_file(&target);
        let our = folder.join(format!("default.{ext}"));
        if our.is_file() {
            n += usize::from(std::fs::rename(&our, &target).is_ok());
        } else {
            let from_install = install.join(format!("default.{ext}"));
            if from_install.is_file() && std::fs::create_dir_all(&folder).is_ok() {
                n += usize::from(std::fs::copy(&from_install, &target).is_ok());
            }
        }
    }
    n
}

/// Saves the career of `menus` in `<name>.sav`; returns the path written.
pub fn save(
    profile: Option<&crate::profile::PlayerProfile>,
    menus: &Menus,
    name: &str,
) -> Result<PathBuf, String> {
    let folder = save_folder(profile);
    if folder
        .parent()
        .is_some_and(|p| p.join("lemans.exe").exists())
    {
        return Err(format!(
            "{}: this is the game folder, not written",
            folder.display()
        ));
    }
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let destination = folder.join(format!("{name}.sav"));
    let root = game_dir::root();
    // The bytes that the rewrite does not model come from the save with this name (ours or the
    // game's).
    let base = std::fs::read(&destination).ok().or_else(|| {
        std::fs::read(
            game_dir::data_dir(&root)
                .join("Save")
                .join(format!("{name}.sav")),
        )
        .ok()
    });
    let dll = std::fs::read(root.join("Bin").join("frontend.dll")).ok();
    let cards = dll.as_deref().and_then(crate::email::dll_cards);
    let table = CarTable::open(root.join("Bin").join("frontend.dll")).ok();
    let bytes = menus.campaign.to_sav(
        base.as_deref(),
        name,
        &header(std::time::SystemTime::now()),
        |e| {
            crate::email::email_body(
                e,
                cards.as_ref(),
                table.as_ref(),
                &menus.player_name,
                menus.options.language,
            )
        },
    );
    write(&destination, &bytes)?;
    Ok(destination)
}

/// The file that keeps the name of the save in use, next to the saves (autosave improvement; the
/// original has none of this and always starts on `"default"`).
pub const SAVE_IN_USE_FILE: &str = "save_in_use.txt";

/// The name kept in [`SAVE_IN_USE_FILE`] (the first line, up to 15 characters); `None` without the
/// file or when empty.
pub fn save_in_use(profile: Option<&crate::profile::PlayerProfile>) -> Option<String> {
    let t = std::fs::read_to_string(save_folder(profile).join(SAVE_IN_USE_FILE)).ok()?;
    save_in_use_name(&t)
}

/// The first line of the text of [`SAVE_IN_USE_FILE`], up to 15 characters.
pub fn save_in_use_name(text: &str) -> Option<String> {
    let n: String = text.lines().next()?.trim().chars().take(15).collect();
    (!n.is_empty()).then_some(n)
}

/// Keeps `name` as the save in use.
pub fn keep_save_in_use(profile: Option<&crate::profile::PlayerProfile>, name: &str) -> Result<(), String> {
    let folder = save_folder(profile);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    write(&folder.join(SAVE_IN_USE_FILE), format!("{name}\r\n").as_bytes())
}

/// **The career autosave**: saves the save in use (`Menus::current_save_name`) and keeps it as the
/// save in use.
pub fn autosave(profile: Option<&crate::profile::PlayerProfile>, menus: &Menus, why: &str) {
    let name = menus.current_save_name.clone();
    match save(profile, menus, &name) {
        Ok(c) => {
            let _ = keep_save_in_use(profile, &name);
            println!("autosave ({why}): {}", c.display());
        }
        Err(e) => println!("autosave ({why}): NOT saved ({name}) — {e}"),
    }
}

fn write(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(destination, bytes).map_err(|e| format!("{}: {e}", destination.display()))
}

/// The header of `BuildSaveHeader`: `"Save: <ctime>\n"` (e.g. `Save: Wed Oct 14 23:07:15 2026`), in
/// local time.
pub fn header(now: std::time::SystemTime) -> String {
    let s = now
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64
        + location_deviation();
    let (days, rest) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let (h, m, seg) = (rest / 3600, rest / 60 % 60, rest % 60);
    // Civil date from the days (Howard Hinnant).
    let z = days + 719_468;
    let was = z.div_euclid(146_097);
    let doe = z - was * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + was * 400 + i64::from(month <= 2);
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "Save: {} {} {d:2} {h:02}:{m:02}:{seg:02} {year}\n",
        DAYS[days.rem_euclid(7) as usize],
        MONTHS[(month - 1) as usize]
    )
}

/// The offset of the local time from UTC, in seconds (`GetTimeZoneInformation`).
fn location_deviation() -> i64 {
    #[cfg(all(windows, not(test)))]
    {
        #[repr(C)]
        struct Tzi {
            bias: i32,
            name: [u16; 32],
            data: [u16; 8],
            bias_std: i32,
            name_dl: [u16; 32],
            data_dl: [u16; 8],
            bias_dl: i32,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetTimeZoneInformation(t: *mut Tzi) -> u32;
        }
        // SAFETY: the struct has the layout of TIME_ZONE_INFORMATION and is only written by the
        // API.
        let mut t: Tzi = unsafe { std::mem::zeroed() };
        let r = unsafe { GetTimeZoneInformation(&mut t) };
        let extra = if r == 2 { t.bias_dl } else { t.bias_std };
        return -i64::from(t.bias + extra) * 60;
    }
    #[allow(unreachable_code)]
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::sav::SavFile;
    use lm24_engine::frontend::{Championship, Email};

    fn temporary_profile(tag: &str) -> (crate::profile::PlayerProfile, PathBuf) {
        let base = std::env::temp_dir().join(format!("lm24-fe20-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Save")).unwrap();
        (
            crate::profile::PlayerProfile {
                path: base.join("lemans.ini"),
                read: None,
                reason: None,
            },
            base.join("Save"),
        )
    }

    #[test]
    fn the_save_in_use_is_kept_and_read_next_to_the_saves() {
        let (p, save) = temporary_profile("in-use");
        assert_eq!(save_in_use(Some(&p)), None);
        keep_save_in_use(Some(&p), "DUKE").unwrap();
        assert!(save.join(SAVE_IN_USE_FILE).is_file());
        assert_eq!(save_in_use(Some(&p)).as_deref(), Some("DUKE"));
        assert_eq!(save_in_use_name("  \r\n"), None);
        assert_eq!(save_in_use_name("A-NAME-MUCH-TOO-LONG\r\n").as_deref(), Some("A-NAME-MUCH-TOO"));
    }

    #[test]
    fn copy_lma_is_lmp_to_new_name_only_in_profile() {
        let (p, save) = temporary_profile("copies");
        std::fs::write(save.join("ANTIGO.lma"), b"aa").unwrap();
        std::fs::write(save.join("ANTIGO.lmp"), b"pp").unwrap();
        assert_eq!(copy_snapshots(Some(&p), "ANTIGO", "NOVO"), 2);
        assert_eq!(std::fs::read(save.join("NOVO.lma")).unwrap(), b"aa");
        assert_eq!(std::fs::read(save.join("NOVO.lmp")).unwrap(), b"pp");
        assert!(save.join("ANTIGO.lma").is_file(), "the origin stays");
        assert_eq!(copy_snapshots(Some(&p), "NOVO", "novo"), 0);
        assert_eq!(copy_snapshots(Some(&p), "", "X"), 0);
        assert_eq!(copy_snapshots(Some(&p), "SEM-FICHEIROS-LM24", "Y"), 0);
        assert!(!save.join("Y.lma").exists());
        let _ = std::fs::remove_dir_all(save.parent().unwrap());
    }

    #[test]
    fn default_moves_snapshots_and_clears_default_sav() {
        let (p, save) = temporary_profile("default");
        std::fs::write(save.join("default.sav"), b"s").unwrap();
        std::fs::write(save.join("default.lma"), b"aa").unwrap();
        std::fs::write(save.join("default.lmp"), b"pp").unwrap();
        std::fs::write(save.join("NOVO.lma"), b"velho").unwrap();
        assert_eq!(update_snapshots(Some(&p), "default", "NOVO"), 2);
        assert!(!save.join("default.sav").exists());
        assert!(!save.join("default.lma").exists(), "rename, not copy");
        assert_eq!(std::fs::read(save.join("NOVO.lma")).unwrap(), b"aa");
        assert_eq!(std::fs::read(save.join("NOVO.lmp")).unwrap(), b"pp");
        std::fs::write(save.join("default.sav"), b"s").unwrap();
        assert_eq!(update_snapshots(Some(&p), "DEFAULT", "default"), 0);
        assert!(save.join("default.sav").is_file());
        assert_eq!(update_snapshots(Some(&p), "NOVO", "OUTRO"), 2);
        assert!(save.join("NOVO.lma").is_file());
        let _ = std::fs::remove_dir_all(save.parent().unwrap());
    }

    #[test]
    fn list_cuts_name_in_first_point() {
        let (p, save) = temporary_profile("dot");
        std::fs::write(save.join("a.b.sav"), b"x").unwrap();
        std::fs::write(save.join("zz-lm24.sav"), b"x").unwrap();
        std::fs::write(save.join("no.txt"), b"x").unwrap();
        let j = saved_games(Some(&p));
        assert!(
            j.contains(&"a".to_string()) && j.contains(&"zz-lm24".to_string()),
            "{j:?}"
        );
        assert!(!j.iter().any(|n| n.contains('.') || n == "no"), "{j:?}");
        let _ = std::fs::remove_dir_all(save.parent().unwrap());
    }

    #[test]
    fn game_header_reads_profile_folder_sav() {
        let (p, save) = temporary_profile("cab");
        let c = Championship::default();
        let b = c.to_sav(None, "UM", "Save: Thu Jan  1 00:00:00 1970\n", |_| {
            Vec::new()
        });
        std::fs::write(save.join("UM.sav"), b).unwrap();
        let h = game_header(Some(&p), "UM").expect("header");
        assert!(h.starts_with("Save: Thu Jan"), "{h:?}");
        assert_eq!(
            saved_games(Some(&p))
                .iter()
                .filter(|n| *n == "UM")
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(save.parent().unwrap());
    }

    #[test]
    fn header_has_ctime_format() {
        let t = std::time::UNIX_EPOCH;
        assert_eq!(header(t), "Save: Thu Jan  1 00:00:00 1970\n");
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        assert_eq!(header(t), "Save: Sun Sep  9 01:46:40 2001\n");
    }

    #[test]
    fn saved_sav_reads_if_equal() {
        let mut c = Championship {
            name: "DUKE".into(),
            region: 1,
            stage: 6,
            ..Championship::default()
        };
        c.careers[1].round = 3;
        c.careers[1].player_team = 7;
        c.careers[1].emails.push(Email {
            class: 6,
            team: 7,
            read: true,
            subject: "GT2 Offer".into(),
            body: vec!["Ola".into(), " mundo".into()],
            model: None,
        });
        for k in c.careers.iter_mut() {
            k.standings = vec![
                lm24_data::sav::Standing {
                    team_id: 0,
                    points: 0
                };
                16
            ];
        }
        c.careers[1].standings[0] = lm24_data::sav::Standing {
            team_id: 7,
            points: 12,
        };
        c.open_stages[2] = true;
        c.unlocked_cars[2][0] = 9;
        let b = c.to_sav(None, "TESTE", "Save: x\n", |_| Vec::new());
        let sav = SavFile::from_bytes(b).unwrap();
        assert_eq!(sav.name(), "TESTE");
        let mut read = Championship::from_sav(&sav);
        read.seasons = c.seasons;
        assert_eq!(read, c);
    }
}
