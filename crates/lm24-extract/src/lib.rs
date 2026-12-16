//! Extracts the game files from the original disc. The user points once to the mounted disc (the
//! folder with `data1.hdr`/`data1.cab`) and the files go to a local folder, never into this
//! repository. The rewrite then runs with `LM24_GAME_DIR` pointing at that folder.
//!
//! The two files the installer creates are copied from the disc itself, as the installer does
//! ([`installer_files`]):
//! - `Data\install.dat` = `lang\install_min.dat` ("0") or `install_max.dat` ("1"). `FUN_100196a0`
//!   of `frontend.dll` reads it with `fscanf("%d")` into `DAT_10092ea8`, which nothing else reads;
//!   only its existence matters: it turns on *Force 2MB* (`DAT_1024f028 = DAT_101e28f8 == 0`)
//!   before `reload.dat`. `install_max.dat` is used here, because every file is extracted.
//! - `Data\Commentary\lang.dat` = `lang\lang_<language>.dat` (EN 0, FR 1, DE 2, ES 3, IT 4, PT 5),
//!   read into `+0x14` of the structure (the language of the `#...|...` texts). Only written when a
//!   language is given: without it the game opens screen 36, the flags, just as the original does
//!   without `lang.dat`.
//!
//! The source can be the folder of the mounted disc or the `.iso` image ([`Origin`]). All six
//! commentary folders are extracted: `sound.dll` (`FUN_10001c30`) picks the one that matches the
//! text language, while the installer only copied the chosen language.

pub mod is5;
pub mod iso9660;
pub use lm24_core::md5;

use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

/// Where the disc files come from: the folder of the mounted disc or the `.iso` image.
#[derive(Debug)]
pub enum Origin {
    Folder(PathBuf),
    Image(iso9660::Iso),
}

/// A reader of `data1.cab`, from either origin.
pub trait Reader: Read + Seek {}
impl<T: Read + Seek> Reader for T {}

impl Origin {
    /// A folder is the mounted disc; a file is an ISO 9660 image.
    pub fn from(path: &Path) -> Result<Self, String> {
        if path.is_dir() {
            Ok(Self::Folder(path.to_path_buf()))
        } else if path.is_file() {
            Ok(Self::Image(iso9660::Iso::open(path)?))
        } else {
            Err(format!("{}: neither a folder nor a file", path.display()))
        }
    }

    /// The bytes of `path` (with `\`, relative to the root of the disc).
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        match self {
            Self::Folder(p) => {
                let f = path.split('\\').fold(p.clone(), |a, s| a.join(s));
                std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))
            }
            Self::Image(iso) => iso.read(path),
        }
    }

    /// A reader of `path` that does not load it all into memory.
    pub fn open(&self, path: &str) -> Result<Box<dyn Reader>, String> {
        match self {
            Self::Folder(p) => {
                let f = path.split('\\').fold(p.clone(), |a, s| a.join(s));
                let h = std::fs::File::open(&f).map_err(|e| format!("{}: {e}", f.display()))?;
                Ok(Box::new(std::io::BufReader::new(h)))
            }
            Self::Image(iso) => Ok(Box::new(std::io::BufReader::new(iso.open_file(path)?))),
        }
    }
}

/// What the extraction did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub extracted: usize,
    pub invalid_skipped: usize,
    pub bytes: u64,
}

/// The path of `f` inside `destination`, with the disc folders (`\`) split.
#[must_use]
pub fn destination_of(destination: &Path, f: &is5::File) -> PathBuf {
    let mut p = destination.to_path_buf();
    for part in f.path().split('\\').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

/// The installer's languages: the name in `lang\lang_<name>.dat` on the disc.
pub const LANGUAGES: [&str; 6] = ["english", "french", "german", "spanish", "italian", "portuguese"];

/// Copies from the disc the files the installer creates: `install.dat` and, given a `language`,
/// `lang.dat`.
pub fn installer_files(
    origin: &mut Origin,
    destination: &Path,
    language: Option<&str>,
) -> Result<(), String> {
    let mut copy = |from: &str, to: PathBuf| -> Result<(), String> {
        let bytes = origin.read(from)?;
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&to, bytes).map_err(|e| format!("{}: {e}", to.display()))
    };
    // The language is checked before anything is written.
    let language = language.map(str::to_lowercase);
    if let Some(l) = &language {
        if !LANGUAGES.contains(&l.as_str()) {
            return Err(format!("unknown language {l:?} (one of {LANGUAGES:?})"));
        }
    }
    copy(r"lang\install_max.dat", destination.join("Data").join("install.dat"))?;
    if let Some(l) = language {
        copy(
            &format!(r"lang\lang_{l}.dat"),
            destination.join("Data").join("Commentary").join("lang.dat"),
        )?;
    }
    Ok(())
}

/// Extracts every valid file of the disc at `origin` (the folder of the mounted disc or the `.iso`
/// image, [`Origin::from`]) into `destination`, then the installer files ([`installer_files`]).
pub fn extract_disc(origin: &Path, destination: &Path, language: Option<&str>) -> Result<Report, String> {
    extract_disc_with_progress(origin, destination, language, &mut |_, _| {})
}

/// [`extract_disc`], calling `progress(done, total)` after each entry of the disc index (used by
/// the installer's progress bar).
pub fn extract_disc_with_progress(
    origin: &Path,
    destination: &Path,
    language: Option<&str>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Report, String> {
    let mut origin = Origin::from(origin)?;
    let hdr = origin.read("data1.hdr")?;
    let index = is5::Index::read(&hdr)?;
    let mut cab = origin.open("data1.cab")?;
    let mut r = Report::default();
    let total = index.files.len();
    for (i, f) in index.files.iter().enumerate() {
        progress(i, total);
        if f.flags & is5::INVALID != 0 {
            r.invalid_skipped += 1;
            continue;
        }
        let bytes = is5::extract(&mut cab, f)?;
        let target = destination_of(destination, f);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&target, &bytes).map_err(|e| format!("{}: {e}", target.display()))?;
        r.extracted += 1;
        r.bytes += bytes.len() as u64;
    }
    installer_files(&mut origin, destination, language)?;
    progress(total, total);
    Ok(r)
}

/// The commentary folder of a disc file: `Some("French")` for `Data\Commentary\French\x.cav`;
/// `None` outside a subfolder of `Data\Commentary`.
#[must_use]
pub fn commentary_folder(f: &is5::File) -> Option<&str> {
    let mut parts = f.folder.split('\\');
    let (Some(a), Some(b), Some(c), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    (a.eq_ignore_ascii_case("Data") && b.eq_ignore_ascii_case("Commentary") && !c.is_empty()).then_some(c)
}

/// Improvement over the original: extracts only the commentary of the six languages
/// (`Data\Commentary\<language>\`) into `destination\<language>\`, the store that
/// `Commentary::open_in_language` uses when the install lacks the folder of that language.
pub fn extract_commentary(origin: &Path, destination: &Path) -> Result<Report, String> {
    let mut origin = Origin::from(origin)?;
    let index = is5::Index::read(&origin.read("data1.hdr")?)?;
    let mut cab = origin.open("data1.cab")?;
    let mut r = Report::default();
    for f in &index.files {
        let Some(language) = commentary_folder(f) else { continue };
        if f.flags & is5::INVALID != 0 {
            r.invalid_skipped += 1;
            continue;
        }
        let bytes = is5::extract(&mut cab, f)?;
        let folder = destination.join(language);
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let target = folder.join(&f.name);
        std::fs::write(&target, &bytes).map_err(|e| format!("{}: {e}", target.display()))?;
        r.extracted += 1;
        r.bytes += bytes.len() as u64;
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two installer files come from `lang\` on the disc; `lang.dat` only when a language is
    /// given.
    #[test]
    fn installer_files_copy_if_from_disc() {
        let base = std::env::temp_dir().join(format!("lm24-extract-{}", std::process::id()));
        let (origin, destination) = (base.join("disc"), base.join("game"));
        std::fs::create_dir_all(origin.join("lang")).unwrap();
        std::fs::write(origin.join("lang").join("install_max.dat"), "1").unwrap();
        std::fs::write(origin.join("lang").join("lang_portuguese.dat"), "5").unwrap();
        let mut o = Origin::from(&origin).unwrap();
        installer_files(&mut o, &destination, None).unwrap();
        assert_eq!(std::fs::read(destination.join("Data").join("install.dat")).unwrap(), b"1");
        let lang = destination.join("Data").join("Commentary").join("lang.dat");
        assert!(!lang.exists(), "without a language the game asks (screen 36)");
        installer_files(&mut o, &destination, Some("Portuguese")).unwrap();
        assert_eq!(std::fs::read(&lang).unwrap(), b"5");
        assert!(installer_files(&mut o, &destination, Some("klingon")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The disc mounted at `LM24_DISC` (default `G:\`) against the install.
    #[test]
    fn same_disc_that_install() {
        let disc = std::env::var_os("LM24_DISC").map_or_else(|| PathBuf::from("G:\\"), PathBuf::from);
        if !disc.join("data1.hdr").is_file() {
            eprintln!("no disc at {}: skipped", disc.display());
            return;
        }
        compare_with_install(Origin::from(&disc).unwrap());
    }

    /// The image in `LM24_ISO` (default `Downloads\Le Mans 24 Hours.iso`), read without mounting
    /// it, against the install.
    #[test]
    fn same_image_that_install() {
        let iso = std::env::var_os("LM24_ISO").map(PathBuf::from).or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|u| PathBuf::from(u).join("Downloads").join("Le Mans 24 Hours.iso"))
        });
        let Some(iso) = iso.filter(|p| p.is_file()) else {
            eprintln!("no image: skipped");
            return;
        };
        let mut o = Origin::from(&iso).unwrap();
        assert_eq!(o.read(r"lang\install_max.dat").unwrap(), b"1");
        assert_eq!(o.read(r"LANG\INSTALL_MIN.DAT").unwrap(), b"0");
        compare_with_install(o);
    }

    /// The commentary folders of the image: how many lines each language has.
    #[test]
    fn image_has_commentary_six_folders() {
        let Some(iso) = owner_image() else {
            eprintln!("no image: skipped");
            return;
        };
        let mut o = Origin::from(&iso).unwrap();
        let index = is5::Index::read(&o.read("data1.hdr").unwrap()).expect("index");
        let mut counts: Vec<(String, usize)> = Vec::new();
        for f in index.files.iter().filter(|f| f.flags & is5::INVALID == 0) {
            if let Some(l) = commentary_folder(f) {
                match counts.iter_mut().find(|(n, _)| n == l) {
                    Some((_, c)) => *c += 1,
                    None => counts.push((l.to_string(), 1)),
                }
            }
        }
        eprintln!("{counts:?}");
        assert_eq!(counts.len(), 6, "{counts:?}");
    }

    fn owner_image() -> Option<PathBuf> {
        std::env::var_os("LM24_ISO")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|u| PathBuf::from(u).join("Downloads").join("Le Mans 24 Hours.iso"))
            })
            .filter(|p| p.is_file())
    }

    /// Every disc file that the install also has comes out identical, byte for byte. Skipped
    /// without the install.
    fn compare_with_install(mut origin: Origin) {
        let install = PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours");
        if !install.join("Bin").join("lemans.exe").is_file() {
            eprintln!("no install: skipped");
            return;
        }
        let index = is5::Index::read(&origin.read("data1.hdr").unwrap()).expect("index");
        assert_eq!(index.files.len(), 988);
        let mut cab = origin.open("data1.cab").unwrap();
        let mut compared = 0;
        let mut changed_by_game = 0;
        for f in index.files.iter().filter(|f| f.flags & is5::INVALID == 0) {
            let bytes = is5::extract(&mut cab, f).expect("extract");
            if let Ok(installed) = std::fs::read(destination_of(&install, f)) {
                // The game rewrites records and saves: they are counted apart.
                let from_game = [r"Data\Records\", r"Data\Save\"]
                    .iter()
                    .any(|p| f.path().starts_with(p));
                if from_game {
                    if installed != bytes {
                        changed_by_game += 1;
                    }
                    continue;
                }
                assert!(installed == bytes, "{} differs from the install", f.path());
                compared += 1;
            }
        }
        eprintln!(
            "{compared} files identical to the install; {changed_by_game} records/saves \
             changed by the game"
        );
        assert!(compared > 600);
    }
}
