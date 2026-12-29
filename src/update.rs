//! Software update checker and in-place updater backed by GitHub Releases.

use crate::platform;
use std::{
    cmp::Ordering,
    env,
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const RELEASES_API: &str = "https://api.github.com/repos/Mars-Sea/PawCursor/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/Mars-Sea/PawCursor/releases/latest";
const AUTO_CHECK_DELAY: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub html_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub checksums_url: Option<String>,
}

/// UI update emitted whenever the tray menu label/tooltip should refresh, or when
/// the app should exit cleanly so a newly installed binary can take over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateEvent {
    Label { text: String, enabled: bool, tooltip: String },
    Restart,
}

#[derive(Clone, Debug)]
enum State {
    Idle,
    Checking { manual: bool },
    UpToDate,
    Available(ReleaseInfo),
    Installing(ReleaseInfo),
    OpenedDownload(ReleaseInfo),
    CheckFailed,
    InstallFailed(ReleaseInfo),
}

enum WorkerMessage {
    Checked { manual: bool, result: Result<Option<ReleaseInfo>, String> },
    Installed { release: ReleaseInfo, result: Result<InstallOutcome, String> },
}

enum InstallOutcome {
    Restarting,
    OpenedExternal,
}

pub struct Updater {
    state: State,
    started: Instant,
    auto_check_pending: bool,
    worker: Option<Receiver<WorkerMessage>>,
}

impl Updater {
    pub fn new(auto_check: bool) -> Self {
        Updater { state: State::Idle, started: Instant::now(), auto_check_pending: auto_check, worker: None }
    }

    pub fn initial_label() -> String {
        format!("检查更新（v{CURRENT_VERSION}）")
    }

    /// Handles a click on the tray's update menu item.
    pub fn on_click(&mut self) -> Option<UpdateEvent> {
        match self.state.clone() {
            State::Checking { .. } | State::Installing(_) => None,
            State::Idle | State::UpToDate | State::CheckFailed => {
                self.start_check(true);
                Some(self.label_event())
            }
            State::Available(release) => {
                self.start_install(release);
                Some(self.label_event())
            }
            State::OpenedDownload(release) | State::InstallFailed(release) => {
                platform::open_url(&release.html_url);
                self.state = State::OpenedDownload(release);
                Some(self.label_event())
            }
        }
    }

    /// Non-blocking poll invoked from the main event loop.
    pub fn poll(&mut self, now: Instant) -> Option<UpdateEvent> {
        if self.auto_check_pending && matches!(self.state, State::Idle) && now - self.started >= AUTO_CHECK_DELAY {
            self.auto_check_pending = false;
            self.start_check(false);
        }
        let message = match self.worker.as_ref().map(Receiver::try_recv) {
            Some(Ok(msg)) => {
                self.worker = None;
                msg
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.worker = None;
                match self.state.clone() {
                    State::Checking { manual } => {
                        self.state = if manual { State::CheckFailed } else { State::Idle };
                        return Some(self.label_event());
                    }
                    State::Installing(release) => {
                        self.state = State::InstallFailed(release);
                        return Some(self.label_event());
                    }
                    _ => return None,
                }
            }
            Some(Err(TryRecvError::Empty)) | None => return None,
        };

        match message {
            WorkerMessage::Checked { manual, result } => match result {
                Ok(Some(release)) => {
                    self.state = State::Available(release);
                    Some(self.label_event())
                }
                Ok(None) => {
                    self.state = if manual { State::UpToDate } else { State::Idle };
                    manual.then(|| self.label_event())
                }
                Err(_) => {
                    self.state = if manual { State::CheckFailed } else { State::Idle };
                    manual.then(|| self.label_event())
                }
            },
            WorkerMessage::Installed { release, result } => match result {
                Ok(InstallOutcome::Restarting) => Some(UpdateEvent::Restart),
                Ok(InstallOutcome::OpenedExternal) => {
                    self.state = State::OpenedDownload(release);
                    Some(self.label_event())
                }
                Err(_) => {
                    self.state = State::InstallFailed(release);
                    Some(self.label_event())
                }
            },
        }
    }

    fn start_check(&mut self, manual: bool) {
        self.auto_check_pending = false;
        self.state = State::Checking { manual };
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        thread::spawn(move || {
            let result = check_latest_release();
            let _ = tx.send(WorkerMessage::Checked { manual, result });
        });
    }

    fn start_install(&mut self, release: ReleaseInfo) {
        self.state = State::Installing(release.clone());
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        thread::spawn(move || {
            let result = apply_release(&release);
            let _ = tx.send(WorkerMessage::Installed { release, result });
        });
    }

    fn label_event(&self) -> UpdateEvent {
        let mut tooltip = String::from("PawCursor");
        let (text, enabled) = match &self.state {
            State::Idle => (Self::initial_label(), true),
            State::Checking { manual: true } => ("正在检查更新…".into(), false),
            State::Checking { manual: false } => (Self::initial_label(), true),
            State::UpToDate => (format!("已是最新版本（v{CURRENT_VERSION}）"), true),
            State::Available(r) => {
                tooltip = format!("PawCursor（有新版本 v{}）", r.version);
                (format!("更新到 v{}（点击更新）", r.version), true)
            }
            State::Installing(r) => {
                tooltip = format!("PawCursor（正在更新 v{}…）", r.version);
                (format!("正在下载更新 v{}…", r.version), false)
            }
            State::OpenedDownload(r) => {
                tooltip = format!("PawCursor（有新版本 v{}）", r.version);
                (format!("已打开 v{} 下载页", r.version), true)
            }
            State::CheckFailed => ("检查更新失败（点击重试）".into(), true),
            State::InstallFailed(r) => {
                tooltip = format!("PawCursor（有新版本 v{}）", r.version);
                ("自动更新失败（点击打开下载页）".into(), true)
            }
        };
        UpdateEvent::Label { text, enabled, tooltip }
    }
}

/// Cleans up leftover `.old` executable from a previous Windows self-update.
pub fn cleanup_old_binary() {
    #[cfg(windows)]
    if let Ok(exe) = env::current_exe() {
        let mut old = exe.into_os_string();
        old.push(".old");
        let old = PathBuf::from(old);
        if old.exists() {
            thread::spawn(move || {
                for _ in 0..10 {
                    if fs::remove_file(&old).is_ok() || !old.exists() {
                        return;
                    }
                    thread::sleep(Duration::from_millis(300));
                }
            });
        }
    }
}

fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let body = fetch_text(RELEASES_API)?;
    let is_appimage = env::var_os("APPIMAGE").is_some_and(|v| !v.is_empty());
    let release = parse_release(&body, env::consts::OS, env::consts::ARCH, is_appimage)?;
    Ok(is_newer_version(&release.version, CURRENT_VERSION).then_some(release))
}

fn expected_asset_name(os: &str, arch: &str, is_appimage: bool) -> Option<&'static str> {
    match (os, arch, is_appimage) {
        ("macos", "aarch64", _) => Some("PawCursor-macos-arm64.dmg"),
        ("macos", "x86_64", _) => Some("PawCursor-macos-x86_64.dmg"),
        ("windows", "x86_64", _) => Some("PawCursor-windows-x86_64.exe"),
        ("windows", "aarch64", _) => Some("PawCursor-windows-arm64.exe"),
        ("linux", "x86_64", true) => Some("PawCursor-linux-x86_64.AppImage"),
        ("linux", "aarch64", true) => Some("PawCursor-linux-arm64.AppImage"),
        ("linux", "x86_64", false) => Some("PawCursor-linux-x86_64.deb"),
        ("linux", "aarch64", false) => Some("PawCursor-linux-arm64.deb"),
        _ => None,
    }
}

fn is_allowed_release_url(url: &str) -> bool {
    url.starts_with("https://github.com/Mars-Sea/PawCursor/")
}

fn parse_release(body: &str, os: &str, arch: &str, is_appimage: bool) -> Result<ReleaseInfo, String> {
    use serde_json::Value;

    let json: Value = serde_json::from_str(body).map_err(|_| "invalid release JSON")?;
    let tag = json.get("tag_name").and_then(Value::as_str).ok_or("missing tag_name")?.trim().to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if Version::parse(&version).is_none() {
        return Err(format!("unrecognized version tag: {tag}"));
    }
    let html_url = json
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|url| is_allowed_release_url(url))
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let wanted = expected_asset_name(os, arch, is_appimage);
    let mut asset_name = None;
    let mut asset_url = None;
    let mut checksums_url = None;
    if let Some(assets) = json.get("assets").and_then(Value::as_array) {
        for asset in assets {
            let Some(name) = asset.get("name").and_then(Value::as_str) else { continue };
            let Some(url) = asset.get("browser_download_url").and_then(Value::as_str) else { continue };
            if !is_allowed_release_url(url) {
                continue;
            }
            if wanted == Some(name) {
                asset_name = Some(name.to_string());
                asset_url = Some(url.to_string());
            } else if name == "SHA256SUMS.txt" {
                checksums_url = Some(url.to_string());
            }
        }
    }
    Ok(ReleaseInfo { tag, version, html_url, asset_name, asset_url, checksums_url })
}

fn apply_release(release: &ReleaseInfo) -> Result<InstallOutcome, String> {
    let (Some(asset_name), Some(asset_url)) = (release.asset_name.as_deref(), release.asset_url.as_deref()) else {
        platform::open_url(&release.html_url);
        return Ok(InstallOutcome::OpenedExternal);
    };

    #[cfg(target_os = "macos")]
    {
        let Some(target_app) = macos_writable_app_bundle() else {
            platform::open_url(&release.html_url);
            return Ok(InstallOutcome::OpenedExternal);
        };
        apply_macos_dmg(&target_app, asset_name, asset_url, release.checksums_url.as_deref())
    }

    #[cfg(windows)]
    {
        let Some(target_exe) = windows_writable_exe() else {
            platform::open_url(&release.html_url);
            return Ok(InstallOutcome::OpenedExternal);
        };
        apply_windows_exe(&target_exe, asset_name, asset_url, release.checksums_url.as_deref())
    }

    #[cfg(target_os = "linux")]
    {
        let Some(target_appimage) = linux_writable_appimage() else {
            platform::open_url(&release.html_url);
            return Ok(InstallOutcome::OpenedExternal);
        };
        apply_linux_appimage(&target_appimage, asset_name, asset_url, release.checksums_url.as_deref())
    }
}

fn verify_download(file: &Path, asset_name: &str, checksums_url: Option<&str>) -> Result<(), String> {
    let Some(url) = checksums_url else { return Ok(()) };
    let sums = fetch_text(url)?;
    let expected =
        parse_sha256sums(&sums, asset_name).ok_or_else(|| format!("checksum entry not found for {asset_name}"))?;
    let actual = sha256_file(file).map_err(|e| format!("failed to hash download: {e}"))?;
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(format!("checksum mismatch for {asset_name}"));
    }
    Ok(())
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".pawcursor-write-check-{}", std::process::id()));
    if File::create(&probe).is_ok() {
        let _ = fs::remove_file(probe);
        true
    } else {
        false
    }
}

#[cfg(target_os = "macos")]
fn macos_app_bundle_from_exe(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    let name = app_dir.file_name()?.to_str()?;
    name.ends_with(".app").then(|| app_dir.to_path_buf())
}

#[cfg(target_os = "macos")]
fn macos_writable_app_bundle() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let app = macos_app_bundle_from_exe(&exe)?;
    let parent = app.parent()?;
    (!app.to_string_lossy().starts_with("/Volumes/") && is_dir_writable(parent)).then_some(app)
}

#[cfg(target_os = "macos")]
fn apply_macos_dmg(
    target_app: &Path,
    asset_name: &str,
    asset_url: &str,
    checksums_url: Option<&str>,
) -> Result<InstallOutcome, String> {
    let pid = std::process::id();
    let work_dir = env::temp_dir().join(format!("pawcursor-update-{pid}"));
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;
    let dmg_path = work_dir.join(asset_name);
    let mount_dir = work_dir.join("mnt");
    fs::create_dir_all(&mount_dir).map_err(|e| e.to_string())?;

    let result = (|| -> Result<InstallOutcome, String> {
        download_file(asset_url, &dmg_path)?;
        verify_download(&dmg_path, asset_name, checksums_url)?;

        let attach = Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
            .arg(&mount_dir)
            .arg(&dmg_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        if !attach.success() {
            return Err("failed to mount DMG".into());
        }

        let copy_result = (|| -> Result<PathBuf, String> {
            let source_app = find_app_bundle(&mount_dir).ok_or("no .app bundle inside DMG")?;
            let parent = target_app.parent().ok_or("missing app parent directory")?;
            let staged_app = parent.join(format!(".PawCursor.app.update-{pid}"));
            let _ = fs::remove_dir_all(&staged_app);
            let ditto = Command::new("ditto")
                .arg(&source_app)
                .arg(&staged_app)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| e.to_string())?;
            if !ditto.success() {
                let _ = fs::remove_dir_all(&staged_app);
                return Err("failed to stage updated app bundle".into());
            }
            Ok(staged_app)
        })();

        let _ = Command::new("hdiutil")
            .args(["detach", "-quiet"])
            .arg(&mount_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        let staged_app = copy_result?;
        let script = r#"
pid="$1"
target="$2"
staged="$3"
backup="${target}.old-${pid}"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 150 ]; do
  sleep 0.1
  i=$((i + 1))
done
rm -rf "$backup"
if mv "$target" "$backup"; then
  if mv "$staged" "$target"; then
    rm -rf "$backup"
    open -n "$target"
    exit 0
  else
    mv "$backup" "$target" 2>/dev/null || true
  fi
fi
rm -rf "$staged"
exit 1
"#;
        Command::new("/bin/sh")
            .args(["-c", script, "_"])
            .arg(pid.to_string())
            .arg(target_app)
            .arg(&staged_app)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                let _ = fs::remove_dir_all(&staged_app);
                e.to_string()
            })?;
        Ok(InstallOutcome::Restarting)
    })();

    let _ = fs::remove_dir_all(&work_dir);
    result
}

#[cfg(target_os = "macos")]
fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    let preferred = dir.join("PawCursor.app");
    if preferred.is_dir() {
        return Some(preferred);
    }
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".app")))
}

#[cfg(windows)]
fn windows_writable_exe() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let lower = exe.to_string_lossy().to_ascii_lowercase();
    if lower.contains(r"\target\debug\") || lower.contains(r"\target\release\") {
        return None;
    }
    let parent = exe.parent()?;
    is_dir_writable(parent).then_some(exe)
}

#[cfg(windows)]
fn apply_windows_exe(
    target_exe: &Path,
    asset_name: &str,
    asset_url: &str,
    checksums_url: Option<&str>,
) -> Result<InstallOutcome, String> {
    let parent = target_exe.parent().ok_or("missing executable parent")?;
    let staged = parent.join(format!(".PawCursor.update-{}.exe", std::process::id()));
    let _ = fs::remove_file(&staged);
    if let Err(err) =
        download_file(asset_url, &staged).and_then(|()| verify_download(&staged, asset_name, checksums_url))
    {
        let _ = fs::remove_file(&staged);
        return Err(err);
    }
    let mut old_name = target_exe.as_os_str().to_os_string();
    old_name.push(".old");
    let old_exe = PathBuf::from(old_name);
    let _ = fs::remove_file(&old_exe);
    if let Err(err) = fs::rename(target_exe, &old_exe) {
        let _ = fs::remove_file(&staged);
        return Err(err.to_string());
    }
    if let Err(err) = fs::rename(&staged, target_exe) {
        let _ = fs::rename(&old_exe, target_exe);
        let _ = fs::remove_file(&staged);
        return Err(err.to_string());
    }
    Command::new(target_exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(InstallOutcome::Restarting)
}

#[cfg(target_os = "linux")]
fn linux_writable_appimage() -> Option<PathBuf> {
    let appimage = PathBuf::from(env::var_os("APPIMAGE").filter(|v| !v.is_empty())?);
    let parent = appimage.parent()?;
    (appimage.is_file() && is_dir_writable(parent)).then_some(appimage)
}

#[cfg(target_os = "linux")]
fn apply_linux_appimage(
    target_appimage: &Path,
    asset_name: &str,
    asset_url: &str,
    checksums_url: Option<&str>,
) -> Result<InstallOutcome, String> {
    use std::os::unix::fs::PermissionsExt;

    let parent = target_appimage.parent().ok_or("missing AppImage parent")?;
    let staged = parent.join(format!(".PawCursor.update-{}.AppImage", std::process::id()));
    let _ = fs::remove_file(&staged);
    if let Err(err) =
        download_file(asset_url, &staged).and_then(|()| verify_download(&staged, asset_name, checksums_url))
    {
        let _ = fs::remove_file(&staged);
        return Err(err);
    }
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).map_err(|e| {
        let _ = fs::remove_file(&staged);
        e.to_string()
    })?;
    fs::rename(&staged, target_appimage).map_err(|e| {
        let _ = fs::remove_file(&staged);
        e.to_string()
    })?;
    Command::new(target_appimage)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(InstallOutcome::Restarting)
}

fn configure_background(cmd: &mut Command) {
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

fn fetch_text(url: &str) -> Result<String, String> {
    let ua = format!("PawCursor/{CURRENT_VERSION}");
    let curl_bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    let mut cmd = Command::new(curl_bin);
    configure_background(&mut cmd);
    cmd.args(["-fsSL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", "-H"])
        .arg(format!("User-Agent: {ua}"))
        .arg(url);
    match cmd.output() {
        Ok(out) if out.status.success() => {
            return String::from_utf8(out.stdout).map_err(|e| e.to_string());
        }
        Ok(out) => {
            // Fall through to OS fallback only if curl itself wasn't found.
            if out.status.code().is_some() {
                return Err(format!("HTTP request failed ({})", out.status));
            }
        }
        Err(_) => {}
    }

    #[cfg(target_os = "linux")]
    {
        let mut cmd = Command::new("wget");
        configure_background(&mut cmd);
        cmd.args(["-qO-", "--timeout=15", "--header=Accept: application/vnd.github+json"])
            .arg(format!("--user-agent={ua}"))
            .arg(url);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if out.status.success() {
            String::from_utf8(out.stdout).map_err(|e| e.to_string())
        } else {
            Err(format!("wget failed ({})", out.status))
        }
    }

    #[cfg(windows)]
    {
        let mut cmd = Command::new("powershell");
        configure_background(&mut cmd);
        let script = format!(
            "(Invoke-WebRequest -UseBasicParsing -TimeoutSec 15 -Headers @{{'Accept'='application/vnd.github+json';'User-Agent'='{ua}'}} -Uri '{}').Content",
            url.replace('\'', "''")
        );
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if out.status.success() {
            String::from_utf8(out.stdout).map_err(|e| e.to_string())
        } else {
            Err(format!("powershell download failed ({})", out.status))
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    Err("curl unavailable".into())
}

fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    let ua = format!("PawCursor/{CURRENT_VERSION}");
    let curl_bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    let mut cmd = Command::new(curl_bin);
    configure_background(&mut cmd);
    cmd.args(["-fsSL", "--max-time", "120", "-H"])
        .arg(format!("User-Agent: {ua}"))
        .arg("-o")
        .arg(dest)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.status() {
        Ok(status) if status.success() => return Ok(()),
        Ok(status) => return Err(format!("download failed ({status})")),
        Err(_) => {}
    }

    #[cfg(target_os = "linux")]
    {
        let mut cmd = Command::new("wget");
        configure_background(&mut cmd);
        cmd.args(["-q", "--timeout=120", "-O"])
            .arg(dest)
            .arg(format!("--user-agent={ua}"))
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let status = cmd.status().map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err(format!("wget failed ({status})")) }
    }

    #[cfg(windows)]
    {
        let mut cmd = Command::new("powershell");
        configure_background(&mut cmd);
        let script = format!(
            "Invoke-WebRequest -UseBasicParsing -TimeoutSec 120 -Headers @{{'User-Agent'='{ua}'}} -Uri '{}' -OutFile '{}'",
            url.replace('\'', "''"),
            dest.to_string_lossy().replace('\'', "''")
        );
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]).stdout(Stdio::null()).stderr(Stdio::null());
        let status = cmd.status().map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err(format!("powershell failed ({status})")) }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    Err("curl unavailable".into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

impl Version {
    fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let without_build = trimmed.split('+').next()?;
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            Some(_) => return None,
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().map_or(Ok(0), str::parse).ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version { major, minor, patch, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)).then_with(|| {
            match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(xn), Ok(yn)) => xn.cmp(&yn),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (Version::parse(latest), Version::parse(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

fn parse_sha256sums(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let hash = parts.next()?.trim();
        let file = parts.next()?.trim().trim_start_matches('*');
        if file == asset_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish_hex())
}

/// Compact pure-Rust FIPS 180-4 SHA-256 implementation (zero external crate deps).
struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Sha256 {
    const H: [u32; 8] =
        [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];

    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Sha256 { state: Self::H, block: [0; 64], block_len: 0, total_bytes: 0 }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bytes += data.len() as u64;
        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let block = self.block;
                self.compress(&block);
                self.block_len = 0;
            }
        }
        while data.len() >= 64 {
            let block: [u8; 64] = data[..64].try_into().expect("slice length is 64");
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (slot, chunk) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (&k, &word) in Self::K.iter().zip(&w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(k).wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, delta) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    fn finish_hex(mut self) -> String {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            self.block[self.block_len..64].fill(0);
            let block = self.block;
            self.compress(&block);
            self.block_len = 0;
        }
        self.block[self.block_len..56].fill(0);
        self.block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.block;
        self.compress(&block);
        let mut out = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write;
            let _ = write!(out, "{word:08x}");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_correctly() {
        assert!(is_newer_version("0.2.3", "0.2.2"));
        assert!(is_newer_version("v0.3.0", "0.2.9"));
        assert!(is_newer_version("1.0.0", "0.99.99"));
        assert!(is_newer_version("0.3.0", "0.3.0-beta.1"));
        assert!(is_newer_version("0.3.0-beta.10", "0.3.0-beta.2"));
        assert!(!is_newer_version("0.2.2", "0.2.2"));
        assert!(!is_newer_version("0.2.1", "0.2.2"));
        assert!(!is_newer_version("0.3.0-rc.1", "0.3.0"));
        assert!(!is_newer_version("not-a-version", "0.2.2"));
    }

    #[test]
    fn parses_github_latest_release_payload() {
        let json = r#"{
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/Mars-Sea/PawCursor/releases/tag/v0.3.0",
            "draft": false,
            "id": 123456,
            "body": "Notes with \"quotes\" and \u4e2d\u6587",
            "assets": [
                {
                    "name": "PawCursor-macos-arm64.dmg",
                    "browser_download_url": "https://github.com/Mars-Sea/PawCursor/releases/download/v0.3.0/PawCursor-macos-arm64.dmg"
                },
                {
                    "name": "PawCursor-windows-x86_64.exe",
                    "browser_download_url": "https://github.com/Mars-Sea/PawCursor/releases/download/v0.3.0/PawCursor-windows-x86_64.exe"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/Mars-Sea/PawCursor/releases/download/v0.3.0/SHA256SUMS.txt"
                }
            ]
        }"#;

        let mac = parse_release(json, "macos", "aarch64", false).expect("mac release parsed");
        assert_eq!(mac.version, "0.3.0");
        assert_eq!(mac.asset_name.as_deref(), Some("PawCursor-macos-arm64.dmg"));
        assert!(mac.asset_url.as_deref().is_some_and(|u| u.ends_with("PawCursor-macos-arm64.dmg")));
        assert!(mac.checksums_url.as_deref().is_some_and(|u| u.ends_with("SHA256SUMS.txt")));

        let win = parse_release(json, "windows", "x86_64", false).expect("win release parsed");
        assert_eq!(win.asset_name.as_deref(), Some("PawCursor-windows-x86_64.exe"));
    }

    #[test]
    fn malformed_release_data_never_selects_an_installer() {
        for body in ["{", "{}", r#"{"tag_name":1}"#, r#"{"tag_name":"v1.2.3"} trailing"#] {
            assert!(parse_release(body, "windows", "x86_64", false).is_err());
        }
        let release = parse_release(
            r#"{"tag_name":"v0.4.0","html_url":null,"assets":[{},{"name":"other"}]}"#,
            "linux",
            "aarch64",
            true,
        )
        .unwrap();
        assert_eq!(release.html_url, RELEASES_PAGE);
        assert_eq!(release.asset_url, None);
    }

    #[test]
    fn release_assets_follow_platform_and_package_type() {
        let json = r#"{
          "tag_name": "v0.4.0",
          "body": "\ud83d\udc3e",
          "assets": [
            {"name":"PawCursor-linux-arm64.deb","browser_download_url":"https://github.com/Mars-Sea/PawCursor/releases/download/v0.4.0/arm.deb"},
            {"name":"PawCursor-linux-arm64.AppImage","browser_download_url":"https://github.com/Mars-Sea/PawCursor/releases/download/v0.4.0/arm.AppImage"},
            {"name":"PawCursor-linux-arm64.deb","browser_download_url":"https://example.org/other"}
          ]
        }"#;
        for (appimage, suffix) in [(false, "arm.deb"), (true, "arm.AppImage")] {
            let release = parse_release(json, "linux", "aarch64", appimage).unwrap();
            assert!(release.asset_url.unwrap().ends_with(suffix));
        }
        assert_eq!(parse_release(json, "linux", "x86_64", true).unwrap().asset_url, None);
    }

    #[test]
    fn verifies_sha256_against_fips_test_vectors_and_sums_file() {
        let hash = |bytes: &[u8]| {
            let mut h = Sha256::new();
            h.update(bytes);
            h.finish_hex()
        };
        assert_eq!(hash(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hash(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hash(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        let sums = "\
ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  PawCursor-macos-arm64.dmg
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 *PawCursor-windows-x86_64.exe
";
        assert_eq!(
            parse_sha256sums(sums, "PawCursor-macos-arm64.dmg").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            parse_sha256sums(sums, "PawCursor-windows-x86_64.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(parse_sha256sums(sums, "other.dmg"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn locates_macos_app_bundle_from_executable_path() {
        assert_eq!(
            macos_app_bundle_from_exe(Path::new("/Applications/PawCursor.app/Contents/MacOS/PawCursor")),
            Some(PathBuf::from("/Applications/PawCursor.app"))
        );
        assert_eq!(
            macos_app_bundle_from_exe(Path::new("/Applications/PawCursor.app/Contents/MacOS/cat-cursor")),
            Some(PathBuf::from("/Applications/PawCursor.app"))
        );
        assert_eq!(macos_app_bundle_from_exe(Path::new("/Users/dev/target/release/cat-cursor")), None);
    }

    #[test]
    fn updater_transitions_through_check_available_and_restart() {
        let mut updater = Updater::new(false);
        let (tx, rx) = mpsc::channel();
        updater.state = State::Checking { manual: true };
        updater.worker = Some(rx);
        let release = ReleaseInfo {
            tag: "v9.9.9".into(),
            version: "9.9.9".into(),
            html_url: "https://github.com/Mars-Sea/PawCursor/releases/tag/v9.9.9".into(),
            asset_name: Some("PawCursor-macos-arm64.dmg".into()),
            asset_url: Some(
                "https://github.com/Mars-Sea/PawCursor/releases/download/v9.9.9/PawCursor-macos-arm64.dmg".into(),
            ),
            checksums_url: None,
        };
        tx.send(WorkerMessage::Checked { manual: true, result: Ok(Some(release.clone())) }).unwrap();
        let ev = updater.poll(Instant::now());
        assert_eq!(
            ev,
            Some(UpdateEvent::Label {
                text: "更新到 v9.9.9（点击更新）".into(),
                enabled: true,
                tooltip: "PawCursor（有新版本 v9.9.9）".into(),
            })
        );

        let (tx, rx) = mpsc::channel();
        updater.state = State::Installing(release.clone());
        updater.worker = Some(rx);
        tx.send(WorkerMessage::Installed { release, result: Ok(InstallOutcome::Restarting) }).unwrap();
        assert_eq!(updater.poll(Instant::now()), Some(UpdateEvent::Restart));
    }
}
