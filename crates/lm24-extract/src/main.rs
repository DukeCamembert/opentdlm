//! `lm24-extract <disc or .iso> [destination] [language]`: extracts the game files from the
//! original disc (the folder of the mounted disc, with `data1.hdr`, or the unmounted `.iso` image)
//! into `destination`, plus the installer's `install.dat` and, given a language, `lang.dat`.
//!
//! Without a destination they go to the folder the rewrite finds by itself
//! (`lm24_core::game_dir::extracted_root`, `%LOCALAPPDATA%\Le Mans 24 Hours\game`); any other
//! destination needs `LM24_GAME_DIR=<destination>`. A second argument that is the name of a
//! language is taken as the language.
//!
//! `lm24-extract <disc or .iso> --commentary [destination]` (improvement over the original)
//! extracts only the commentary of the six languages into the store
//! (`lm24_core::game_dir::commentary_store`, `%LOCALAPPDATA%\Le Mans 24 Hours\commentary`), where
//! the commentator looks when the install lacks the folder of the menu language.

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.get(1).map(String::as_str) == Some("--commentary") {
        commentary(&args[0], args.get(2));
        return;
    }
    let is_language = |s: &String| lm24_extract::LANGUAGES.contains(&s.to_lowercase().as_str());
    let (origin, destination, language) = match args.as_slice() {
        [o] => (o, None, None),
        [o, l] if is_language(l) => (o, None, Some(l.as_str())),
        [o, d] => (o, Some(d), None),
        [o, d, l] => (o, Some(d), Some(l.as_str())),
        _ => {
            eprintln!(
                "usage: lm24-extract <mounted disc (G:\\) or .iso image> [destination folder] \
                 [language: {}]\n     lm24-extract <disc or .iso> --commentary [destination folder]",
                lm24_extract::LANGUAGES.join("|")
            );
            std::process::exit(2);
        }
    };
    let own_destination = destination.is_some();
    let Some(destination) = destination.map(PathBuf::from).or_else(lm24_core::game_dir::extracted_root)
    else {
        eprintln!("error: LOCALAPPDATA is not set; give a destination folder");
        std::process::exit(2);
    };
    match lm24_extract::extract_disc(origin.as_ref(), &destination, language) {
        Ok(r) => {
            println!(
                "{} files extracted ({} MB), {} invalid entries skipped, to {}",
                r.extracted,
                r.bytes / (1024 * 1024),
                r.invalid_skipped,
                destination.display()
            );
            if language.is_none() {
                println!("No language given: the game asks for it on first start (the flags).");
            }
            match lm24_core::game_dir::exe_is_known(&destination) {
                Ok(true) => println!("lemans.exe is the version that was studied."),
                Ok(false) => println!(
                    "WARNING: lemans.exe is not the version that was studied (MD5 differs from {}): values \
                     read from it by address may be wrong.",
                    lm24_core::game_dir::LEMANS_EXE_MD5
                ),
                Err(e) => println!("WARNING: could not read the extracted lemans.exe: {e}"),
            }
            if own_destination {
                println!("To play with them, set LM24_GAME_DIR={}", destination.display());
            } else {
                println!("The game finds this folder by itself (no LM24_GAME_DIR needed).");
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

/// Only the commentary of the six languages, into the store (or `destination`).
fn commentary(origin: &str, destination: Option<&String>) {
    let store = lm24_core::game_dir::commentary_store();
    let Some(destination) = destination.map(PathBuf::from).or_else(|| store.clone()) else {
        eprintln!("error: LOCALAPPDATA is not set; give a destination folder");
        std::process::exit(2);
    };
    match lm24_extract::extract_commentary(origin.as_ref(), &destination) {
        Ok(r) => {
            println!(
                "{} commentary files extracted ({} MB), {} invalid entries skipped, to {}",
                r.extracted,
                r.bytes / (1024 * 1024),
                r.invalid_skipped,
                destination.display()
            );
            if store.as_ref() == Some(&destination) {
                println!("The game uses them by itself when the install lacks the menu language.");
            } else {
                println!("WARNING: the game only looks for commentary in {store:?}.");
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
