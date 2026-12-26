//! Checking GitHub for a newer release, and fetching its installer. Nothing here runs until the
//! user asks for it on the About page.
//!
//! Each release carries `SHA256SUMS.txt`, whose lines name the installer with its version. That
//! one small file says whether there's something newer and what the installer must hash to.
#![allow(unsafe_code)]

use crate::loader::spawn;
use crate::wic::wide;
use rune::Waker;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc;

const HOST: &str = "github.com";
/// Far more than an installer needs; stops a download that never ends.
const MOST: usize = 200 << 20;

/// A release newer than this one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Release {
    pub version: String,
    sha256: String,
}

/// Where a check or an update stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Stage {
    #[default]
    Idle,
    Checking,
    Latest,
    Found(Release),
    /// Percent downloaded.
    Downloading(u8),
    /// The verified installer, about to run.
    Ready(PathBuf),
    CheckFailed,
    DownloadFailed(Release),
}

#[derive(Default)]
pub(crate) struct Updates {
    pub stage: Stage,
    rx: Option<mpsc::Receiver<Stage>>,
}

impl Updates {
    fn busy(&self) -> bool {
        matches!(self.stage, Stage::Checking | Stage::Downloading(_))
    }

    /// Runs `work` in the background, taking in each stage it reports.
    fn run(&mut self, waker: Option<Waker>, work: impl FnOnce(&dyn Fn(Stage)) + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        spawn("voidframe-update", move || {
            work(&|stage| {
                let _ = tx.send(stage);
                if let Some(wake) = &waker {
                    wake();
                }
            });
        });
    }

    /// Asks GitHub for the latest release.
    pub(crate) fn check(&mut self, waker: Option<Waker>) {
        if self.busy() {
            return;
        }
        self.stage = Stage::Checking;
        self.run(waker, |report| report(check()));
    }

    /// Downloads the found release's installer.
    pub(crate) fn download(&mut self, waker: Option<Waker>) {
        let (Stage::Found(release) | Stage::DownloadFailed(release)) = self.stage.clone() else {
            return;
        };
        self.stage = Stage::Downloading(0);
        self.run(waker, move |report| {
            let done = download(&release, &|percent| report(Stage::Downloading(percent)));
            report(done.map_or(Stage::DownloadFailed(release), Stage::Ready));
        });
    }

    /// Takes in what the background work reported. Returns whether there was anything.
    pub(crate) fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Some(stage) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.stage = stage;
            changed = true;
        }
        changed
    }
}

fn check() -> Stage {
    let path = format!("{}/releases/latest/download/SHA256SUMS.txt", repo());
    let newest =
        get(&path, 1 << 16, &|_| {}).and_then(|sums| newest(&String::from_utf8_lossy(&sums)));
    match newest {
        None => Stage::CheckFailed,
        Some(r) if number(&r.version) > number(env!("CARGO_PKG_VERSION")) => Stage::Found(r),
        Some(_) => Stage::Latest,
    }
}

/// Downloads and verifies an installer, and returns where it is.
fn download(release: &Release, progress: &dyn Fn(u8)) -> Option<PathBuf> {
    let v = &release.version;
    let name = installer(v);
    let bytes = get(
        &format!("{}/releases/download/v{v}/{name}", repo()),
        MOST,
        progress,
    )?;
    if sha256(&bytes)? != release.sha256 {
        return None;
    }
    let dir = folder();
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join(name);
    std::fs::write(&file, bytes).ok()?;
    Some(file)
}

fn installer(version: &str) -> String {
    format!("voidframe-{version}-setup.exe")
}

/// The path of voidframe's repository on `HOST`.
fn repo() -> &'static str {
    env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com")
}

/// Where downloaded installers go.
fn folder() -> PathBuf {
    std::env::temp_dir().join("voidframe-update")
}

/// Deletes the installer an earlier update left behind.
pub(crate) fn clean() {
    let _ = std::fs::remove_dir_all(folder());
}

/// Whether this is the installed copy, which can be updated in place; a portable one can't.
pub(crate) fn can_install() -> bool {
    let exe = std::env::current_exe().ok();
    crate::setup::installed()
        .zip(exe.as_deref().and_then(Path::parent))
        .is_some_and(|(root, dir)| rune_update::win_install::same_path(&root, dir))
}

/// Starts a downloaded installer, which closes voidframe, replaces it and opens it again.
pub(crate) fn install(setup: &Path) -> bool {
    std::process::Command::new(setup)
        .arg("--update")
        .spawn()
        .is_ok()
}

/// The release a `SHA256SUMS.txt` is for.
fn newest(sums: &str) -> Option<Release> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        let version = name
            .trim_start_matches([' ', '*'])
            .strip_prefix("voidframe-")?
            .strip_suffix("-setup.exe")?;
        number(version)?;
        (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Release {
            version: version.into(),
            sha256: hash.to_ascii_lowercase(),
        })
    })
}

/// `1.2.3` as numbers, so 0.10 comes after 0.9.
fn number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let number = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(number)
}

fn sha256(bytes: &[u8]) -> Option<String> {
    /// Windows' ready-made SHA-256 provider.
    const SHA256: *mut c_void = 0x41 as *mut c_void;
    let mut out = [0u8; 32];
    let len = u32::try_from(bytes.len()).ok()?;
    // SAFETY: `bytes` holds `len` bytes and `out` the 32 of a SHA-256.
    let status =
        unsafe { BCryptHash(SHA256, null(), 0, bytes.as_ptr(), len, out.as_mut_ptr(), 32) };
    (status == 0).then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptHash(
        algorithm: *mut c_void,
        secret: *const u8,
        secret_len: u32,
        data: *const u8,
        len: u32,
        out: *mut u8,
        out_len: u32,
    ) -> i32;
}

type Internet = *mut c_void;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Internet;
    fn WinHttpSetTimeouts(h: Internet, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpConnect(session: Internet, host: *const u16, port: u16, reserved: u32) -> Internet;
    fn WinHttpOpenRequest(
        connection: Internet,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> Internet;
    fn WinHttpSendRequest(
        request: Internet,
        headers: *const u16,
        headers_len: u32,
        body: *const c_void,
        body_len: u32,
        total: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: Internet, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: Internet,
        what: u32,
        name: *const u16,
        out: *mut c_void,
        len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(request: Internet, out: *mut c_void, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: Internet) -> i32;
}

/// A WinHTTP handle, closed when dropped.
struct Handle(Internet);

impl Handle {
    fn new(h: Internet) -> Option<Handle> {
        (!h.is_null()).then_some(Handle(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Fetches `path` from GitHub over HTTPS, following its redirects, up to `most` bytes. Reports
/// the percentage as it changes.
fn get(path: &str, most: usize, progress: &dyn Fn(u8)) -> Option<Vec<u8>> {
    const AUTOMATIC_PROXY: u32 = 4;
    const SECURE: u32 = 0x0080_0000;
    const STATUS: u32 = 19;
    const LENGTH: u32 = 5;
    const AS_NUMBER: u32 = 0x2000_0000;
    let (agent, host, verb, path) = (wide("voidframe"), wide(HOST), wide("GET"), wide(path));
    // SAFETY: every string ends in a zero and outlives the calls, the handles live until the end
    // of the function in the order WinHTTP wants them closed, and each buffer is as long as said.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            SECURE,
        ))?;
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return None;
        }
        let header = |what: u32| {
            let (mut value, mut len) = (0u32, 4u32);
            let got = WinHttpQueryHeaders(
                request.0,
                what | AS_NUMBER,
                null(),
                (&raw mut value).cast(),
                &raw mut len,
                null_mut(),
            );
            (got != 0).then_some(value as usize)
        };
        if header(STATUS) != Some(200) {
            return None;
        }
        let total = header(LENGTH);
        let mut body = Vec::with_capacity(total.unwrap_or(0).min(most));
        let mut part = vec![0u8; 1 << 16];
        let mut shown = 0;
        loop {
            let mut read = 0u32;
            if WinHttpReadData(
                request.0,
                part.as_mut_ptr().cast(),
                part.len() as u32,
                &raw mut read,
            ) == 0
            {
                return None;
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&part[..read as usize]);
            if body.len() > most {
                return None;
            }
            if let Some(total) = total.filter(|t| *t > 0) {
                let percent = (body.len() * 100 / total).min(100) as u8;
                if percent != shown {
                    shown = percent;
                    progress(percent);
                }
            }
        }
        // A connection that broke off early isn't a file.
        total.is_none_or(|t| t == body.len()).then_some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn reads_the_release_from_its_checksums() {
        let sums = format!(
            "{HASH}  voidframe-0.10.2-portable.zip\r\n{HASH}  voidframe-0.10.2-setup.exe\r\n"
        );
        let found = newest(&sums).unwrap();
        assert_eq!(found.version, "0.10.2");
        assert_eq!(found.sha256, HASH);
        assert_eq!(newest("<html>Not found</html>"), None);
        assert_eq!(newest("abc  voidframe-0.2.0-setup.exe"), None);
        assert_eq!(newest(&format!("{HASH}  voidframe-../x-setup.exe")), None);
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(number("0.10.0") > number("0.9.9"));
        assert!(number("1.0.0") > number("0.99.99"));
        assert_eq!(number("0.1"), None);
        assert_eq!(number("0.1.0.1"), None);
        assert_eq!(number("0.1.x"), None);
    }

    #[test]
    fn hashes_like_everyone_else() {
        assert_eq!(sha256(b"abc").as_deref(), Some(HASH));
    }

    #[test]
    fn knows_its_repository() {
        assert_eq!(repo(), "/y0u553fcsx/voidframe");
    }
}
