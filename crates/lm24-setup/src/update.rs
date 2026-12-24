//! Checking for a newer Open TDLM, only when the installer or the launcher opens, or when *Check for
//! Updates* is pressed in the launcher. The check runs once on its own thread while the window is
//! open; nothing stays in the background and the game itself never goes online.
//!
//! 1. [`check`] asks GitHub for the latest published release of `DukeCamembert/opentdlm` (drafts and
//!    pre-releases are not returned) and compares its tag with this program's version.
//! 2. If it is newer, the wizard shows it and asks. [`download`] then fetches the release's
//!    `OpenTDLM-Setup.exe` and `SHA256SUMS` into `%TEMP%`, checks the SHA-256 and that the file
//!    carries the game ([`crate::payload`]), and the wizard starts it. The new setup installs over
//!    the old one, in the same folder.
//!
//! The requests carry only a generic `User-Agent` (`OpenTDLM-Setup/<version>`). They use WinHTTP,
//! so the proxy, TLS and certificates are those of Windows.
//!
//! For testing, [`URL_ENV`] replaces the address of the release: an `https://` address, or the path
//! of a local `.json` file. The addresses of its files may then also be local paths.

use std::path::{Path, PathBuf};

/// The latest published release of `DukeCamembert/opentdlm`, from the GitHub API.
const LATEST: &str = "https://api.github.com/repos/DukeCamembert/opentdlm/releases/latest";
/// Where the release files must come from (when [`URL_ENV`] is not set).
const DOWNLOADS: &str = "https://github.com/DukeCamembert/opentdlm/releases/download/";
/// Replaces [`LATEST`], for testing.
pub const URL_ENV: &str = "OPENTDLM_UPDATE_URL";
/// The installer file of a release.
pub const SETUP_ASSET: &str = "OpenTDLM-Setup.exe";
/// The checksums file of a release (`sha256  name` per line).
pub const SUMS_ASSET: &str = "SHA256SUMS";
/// The largest file accepted (the installer is about 100 MB).
const MAX_BYTES: usize = 512 * 1024 * 1024;

/// A release newer than this program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The version, without the leading `v` of the tag.
    pub version: String,
    /// The release notes, as written on GitHub.
    pub notes: String,
    /// The release page.
    pub page: String,
    pub setup_url: String,
    pub sums_url: String,
}

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Newer(Release),
    UpToDate,
}

/// Asks for the latest release and compares it with this program's version.
pub fn check() -> Result<Found, String> {
    let (url, testing) = match std::env::var(URL_ENV) {
        Ok(u) if !u.trim().is_empty() => (u.trim().to_string(), true),
        _ => (LATEST.to_string(), false),
    };
    let body = fetch(&url, &mut |_| {}).map_err(|e| format!("Could not check for updates: {e}"))?;
    let text = String::from_utf8(body).map_err(|_| "The update information is not text.".to_string())?;
    let release = parse_release(&text)?;
    if !testing {
        for u in [&release.setup_url, &release.sums_url] {
            if !u.starts_with(DOWNLOADS) {
                return Err(format!("Unexpected download address: {u}"));
            }
        }
    }
    Ok(if is_newer(env!("CARGO_PKG_VERSION"), &release.version) {
        Found::Newer(release)
    } else {
        Found::UpToDate
    })
}

/// Reads a GitHub release (`GET /repos/{owner}/{repo}/releases/latest`).
pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("The update information cannot be read: {e}"))?;
    let text = |k: &str| v.get(k).and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
    let tag = text("tag_name");
    if tag.is_empty() {
        return Err("The update information has no version.".into());
    }
    let asset = |name: &str| -> Result<String, String> {
        v.get("assets")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .find(|a| a.get("name").and_then(serde_json::Value::as_str) == Some(name))
            .and_then(|a| a.get("browser_download_url").and_then(serde_json::Value::as_str))
            .map(str::to_string)
            .ok_or_else(|| format!("The release {tag} has no {name}."))
    };
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: text("body").replace("\r\n", "\n"),
        page: text("html_url"),
        setup_url: asset(SETUP_ASSET)?,
        sums_url: asset(SUMS_ASSET)?,
    })
}

/// `major.minor.patch` and whether there is a pre-release part (`1.2.0-rc1`).
fn version(v: &str) -> Option<([u64; 3], bool)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (main, pre) = match v.find(['-', '+']) {
        Some(i) => (&v[..i], v[i..].starts_with('-')),
        None => (v, false),
    };
    let mut parts = main.split('.').map(|p| p.parse::<u64>().ok());
    let n = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((n, pre))
}

/// `true` if `candidate` is a later version than `current`. A pre-release counts as older than its
/// release; anything that cannot be read is never newer.
#[must_use]
pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (version(current), version(candidate)) {
        (Some((a, a_pre)), Some((b, b_pre))) => b > a || (b == a && a_pre && !b_pre),
        _ => false,
    }
}

/// The SHA-256 (lowercase hex) given for `name` in a `SHA256SUMS` file.
#[must_use]
pub fn expected_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.trim().split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// Where the new installer is saved before it runs.
#[must_use]
pub fn download_path() -> PathBuf {
    std::env::temp_dir().join("OpenTDLM-Update").join(SETUP_ASSET)
}

/// Downloads the release's installer, checks it against its `SHA256SUMS` and that it carries the
/// game, and saves it to [`download_path`]. `report` gets the fraction done.
pub fn download(release: &Release, report: &mut dyn FnMut(f32)) -> Result<PathBuf, String> {
    let sums = fetch(&release.sums_url, &mut |_| {}).map_err(|e| format!("{SUMS_ASSET}: {e}"))?;
    let want = expected_hash(&String::from_utf8_lossy(&sums), SETUP_ASSET)
        .ok_or_else(|| format!("{SUMS_ASSET} has no line for {SETUP_ASSET}."))?;
    let setup = fetch(&release.setup_url, report).map_err(|e| format!("{SETUP_ASSET}: {e}"))?;
    let got = hex(&sha256(&setup)?);
    if got != want {
        return Err(format!("The downloaded {SETUP_ASSET} is damaged (its SHA-256 does not match). Try again later."));
    }
    if crate::payload::split(&setup).game().is_none() {
        return Err(format!("The downloaded {SETUP_ASSET} does not contain the game."));
    }
    let path = download_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&path, &setup).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes at `url`: `https://` with WinHTTP, or (only when [`URL_ENV`] is set) a local path.
fn fetch(url: &str, report: &mut dyn FnMut(f32)) -> Result<Vec<u8>, String> {
    if url.starts_with("https://") {
        return http::get(url, report);
    }
    if std::env::var_os(URL_ENV).is_some() && !url.contains("://") {
        return std::fs::read(Path::new(url)).map_err(|e| format!("{url}: {e}"));
    }
    Err(format!("Only https addresses are used: {url}"))
}

/// `https://host[:port]/path` → `(host, port, /path)`.
fn split_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (authority, 443),
    };
    (!host.is_empty() && !host.contains('@')).then(|| (host.to_string(), port, path.to_string()))
}

#[cfg(windows)]
fn sha256(data: &[u8]) -> Result<[u8; 32], String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    if status.is_ok() {
        Ok(out)
    } else {
        Err(format!("SHA-256 failed ({:#x})", status.0))
    }
}

#[cfg(not(windows))]
fn sha256(_: &[u8]) -> Result<[u8; 32], String> {
    Err("only available on Windows".into())
}

#[cfg(windows)]
mod http {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    /// A WinHTTP handle, closed when dropped.
    struct Handle(*mut core::ffi::c_void);

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn open(h: *mut core::ffi::c_void, what: &str) -> Result<Handle, String> {
        if h.is_null() {
            Err(format!("{what}: {}", windows::core::Error::from_thread()))
        } else {
            Ok(Handle(h))
        }
    }

    /// `GET url`, following redirects; `report` gets the fraction done when the size is known.
    pub fn get(url: &str, report: &mut dyn FnMut(f32)) -> Result<Vec<u8>, String> {
        let (host, port, path) = super::split_url(url).ok_or_else(|| format!("bad address: {url}"))?;
        let agent = HSTRING::from(concat!("OpenTDLM-Setup/", env!("CARGO_PKG_VERSION")));
        let err = |e: windows::core::Error| e.to_string();
        unsafe {
            let session = open(
                WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0),
                "WinHttpOpen",
            )?;
            // Resolve, connect, send: 10 s each; each read: 30 s.
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 30_000).map_err(err)?;
            let connect = open(WinHttpConnect(session.0, &HSTRING::from(host.as_str()), port, 0), "connect")?;
            let request = open(
                WinHttpOpenRequest(
                    connect.0,
                    &HSTRING::from("GET"),
                    &HSTRING::from(path.as_str()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    WINHTTP_FLAG_SECURE,
                ),
                "request",
            )?;
            let headers: Vec<u16> = "Accept: application/vnd.github+json, application/octet-stream\r\n"
                .encode_utf16()
                .collect();
            WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0).map_err(err)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(err)?;
            let number = |info: u32| -> Option<u32> {
                let (mut value, mut size) = (0u32, 4u32);
                WinHttpQueryHeaders(
                    request.0,
                    info | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some((&raw mut value).cast()),
                    &mut size,
                    std::ptr::null_mut(),
                )
                .ok()
                .map(|()| value)
            };
            match number(WINHTTP_QUERY_STATUS_CODE) {
                Some(200) => {}
                Some(404) => return Err("not found (no release has been published yet?)".into()),
                Some(code) => return Err(format!("the server answered {code}")),
                None => return Err("no answer from the server".into()),
            }
            let total = number(WINHTTP_QUERY_CONTENT_LENGTH).map_or(0, |n| n as usize);
            if total > super::MAX_BYTES {
                return Err("the file is too large".into());
            }
            let mut body = Vec::with_capacity(total);
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let mut read = 0u32;
                WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read).map_err(err)?;
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&buf[..read as usize]);
                if body.len() > super::MAX_BYTES {
                    return Err("the file is too large".into());
                }
                if total > 0 {
                    report((body.len() as f32 / total as f32).min(1.0));
                }
            }
            if total > 0 && body.len() != total {
                return Err(format!("the download stopped at {} of {total} bytes", body.len()));
            }
            Ok(body)
        }
    }
}

#[cfg(not(windows))]
mod http {
    pub fn get(_: &str, _: &mut dyn FnMut(f32)) -> Result<Vec<u8>, String> {
        Err("only available on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"{
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/DukeCamembert/opentdlm/releases/tag/v0.2.0",
        "body": "Faster track collision.\r\nNew display modes.",
        "assets": [
            {"name": "OpenTDLM-v0.2.0-win-x64.zip", "browser_download_url": "https://github.com/DukeCamembert/opentdlm/releases/download/v0.2.0/OpenTDLM-v0.2.0-win-x64.zip"},
            {"name": "OpenTDLM-Setup.exe", "browser_download_url": "https://github.com/DukeCamembert/opentdlm/releases/download/v0.2.0/OpenTDLM-Setup.exe"},
            {"name": "SHA256SUMS", "browser_download_url": "https://github.com/DukeCamembert/opentdlm/releases/download/v0.2.0/SHA256SUMS"}
        ]
    }"#;

    #[test]
    fn a_github_release_is_read() {
        let r = parse_release(RELEASE).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.notes, "Faster track collision.\nNew display modes.");
        assert!(r.setup_url.starts_with(DOWNLOADS) && r.setup_url.ends_with("/OpenTDLM-Setup.exe"));
        assert!(r.sums_url.ends_with("/SHA256SUMS"));
    }

    #[test]
    fn a_release_without_the_installer_is_refused() {
        let json = r#"{"tag_name": "v0.2.0", "assets": [{"name": "SHA256SUMS", "browser_download_url": "x"}]}"#;
        assert!(parse_release(json).unwrap_err().contains("OpenTDLM-Setup.exe"));
        assert!(parse_release("not json").is_err());
        assert!(parse_release(r#"{"assets": []}"#).is_err());
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.9.0", "0.10.0"), "by number, not as text");
        assert!(is_newer("1.0.0-rc1", "1.0.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("1.0.0", "1.0.0-rc1"));
        assert!(!is_newer("0.1.0", "latest"));
        assert!(!is_newer("0.1.0", "1.2"));
    }

    #[test]
    fn the_checksum_of_the_installer_is_found() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!("{a}  OpenTDLM-v0.2.0-win-x64.zip\r\n{b}  OpenTDLM-Setup.exe\r\n");
        assert_eq!(expected_hash(&sums, SETUP_ASSET), Some("b".repeat(64)));
        assert_eq!(expected_hash(&format!("{a} *OpenTDLM-Setup.exe"), SETUP_ASSET), Some(a.clone()));
        assert_eq!(expected_hash("abc  OpenTDLM-Setup.exe", SETUP_ASSET), None);
        assert_eq!(expected_hash(&format!("{a}  other.exe"), SETUP_ASSET), None);
    }

    #[test]
    fn only_https_addresses_are_split() {
        assert_eq!(
            split_url("https://api.github.com/repos/x/y"),
            Some(("api.github.com".into(), 443, "/repos/x/y".into()))
        );
        assert_eq!(split_url("https://localhost:8443"), Some(("localhost".into(), 8443, "/".into())));
        assert_eq!(split_url("http://api.github.com/"), None);
        assert_eq!(split_url("https://user@evil/"), None);
    }

    /// The whole path with a local release ([`URL_ENV`]): found as newer, downloaded, checked; a
    /// damaged file is refused. (The only test that sets [`URL_ENV`].)
    #[cfg(windows)]
    #[test]
    fn a_local_release_is_found_downloaded_and_checked() {
        let dir = std::env::temp_dir().join(format!("lm24-setup-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let setup = crate::payload::pack(b"MZ setup", b"MZ game", &[]).unwrap();
        let setup_path = dir.join(SETUP_ASSET);
        std::fs::write(&setup_path, &setup).unwrap();
        let sums_path = dir.join(SUMS_ASSET);
        let release = |sums: &str| {
            std::fs::write(&sums_path, sums).unwrap();
            let json = serde_json::json!({
                "tag_name": "v99.0.0",
                "body": "notes",
                "assets": [
                    {"name": SETUP_ASSET, "browser_download_url": setup_path.display().to_string()},
                    {"name": SUMS_ASSET, "browser_download_url": sums_path.display().to_string()},
                ]
            });
            std::fs::write(dir.join("release.json"), json.to_string()).unwrap();
        };
        std::env::set_var(URL_ENV, dir.join("release.json"));

        release(&format!("{}  {SETUP_ASSET}\n", hex(&sha256(&setup).unwrap())));
        let Ok(Found::Newer(r)) = check() else { panic!("not found as newer") };
        assert_eq!(r.version, "99.0.0");
        let saved = download(&r, &mut |_| {}).unwrap();
        assert_eq!(std::fs::read(&saved).unwrap(), setup);
        let _ = std::fs::remove_file(&saved);

        release(&format!("{}  {SETUP_ASSET}\n", "0".repeat(64)));
        let Ok(Found::Newer(r)) = check() else { panic!("not found as newer") };
        assert!(download(&r, &mut |_| {}).unwrap_err().contains("damaged"));

        std::env::remove_var(URL_ENV);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn sha256_matches_the_standard_vector() {
        assert_eq!(
            hex(&sha256(b"abc").unwrap()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
