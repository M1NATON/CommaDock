//! Auto-update from the public GitHub release feed.
//!
//! The check is a plain HTTPS request to `api.github.com`; JSON and SHA-256 come
//! from crates already resolved in the lockfile, and HTTPS uses the Windows
//! WinHTTP API. Nothing is downloaded or run until the installer matches the
//! release's published size and SHA-256.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    path::{Path, PathBuf},
};

const REPO: &str = "M1NATON/CommaDock";
const LATEST: &str = "https://api.github.com/repos/M1NATON/CommaDock/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/M1NATON/CommaDock/releases/download/";
const MAX_ASSET_BYTES: u64 = 160 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);

impl Version {
    fn parse(s: &str) -> Option<Self> {
        let s = s.strip_prefix('v').unwrap_or(s);
        let mut parts = s.split('.');
        let version = Self(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        );
        parts.next().is_none().then_some(version)
    }
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("crate version is numeric")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    asset: String,
    size: u64,
    sha256: String,
    url: String,
}

impl Update {
    pub fn human_size(&self) -> String {
        format!("{:.1} МБ", self.size as f64 / (1024.0 * 1024.0))
    }
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn sums_url(version: &Version) -> String {
    format!("{DOWNLOAD_PREFIX}v{version}/SHA256SUMS.txt")
}

fn parse_sums(text: &str, asset: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        (name.trim_start() == asset && is_sha256_hex(hash)).then(|| hash.to_owned())
    })
}

/// Parse the release feed and pick the installer asset for the newest release.
/// `Ok(None)` means the published release is not newer than `current`.
/// When both the asset `digest` and the published `SHA256SUMS.txt` are present
/// they must agree; a mismatch is treated as tampering.
fn select_release(json: &str, current: Version, sums: Option<&str>) -> Result<Option<Update>> {
    let root: Value = serde_json::from_str(json).context("Некорректный ответ GitHub")?;
    ensure!(
        !root["draft"].as_bool().unwrap_or(false),
        "Релиз ещё черновик"
    );
    ensure!(
        !root["prerelease"].as_bool().unwrap_or(false),
        "Предрелизная версия пропущена"
    );
    let tag = root["tag_name"].as_str().context("В ответе нет tag_name")?;
    let version = Version::parse(tag).with_context(|| format!("Некорректный тег {tag}"))?;
    if version <= current {
        return Ok(None);
    }
    let name = format!("CommaDock-Setup-{version}-x64.exe");
    let asset = root["assets"]
        .as_array()
        .context("В ответе нет assets")?
        .iter()
        .find(|a| a["name"].as_str() == Some(name.as_str()))
        .with_context(|| format!("В релизе {tag} нет {name}"))?;
    let size = asset["size"].as_u64().context("Нет размера установщика")?;
    ensure!(
        size > 0 && size <= MAX_ASSET_BYTES,
        "Недопустимый размер установщика: {size}"
    );
    let from_digest = match asset["digest"].as_str() {
        Some(digest) => {
            let hash = digest
                .strip_prefix("sha256:")
                .context("Неподдерживаемый формат digest")?
                .to_ascii_lowercase();
            ensure!(is_sha256_hex(&hash), "Некорректный SHA-256 в метаданных");
            Some(hash)
        }
        None => None,
    };
    let from_sums = sums.and_then(|text| parse_sums(text, &name));
    let sha256 = match (from_digest, from_sums) {
        (Some(a), Some(b)) => {
            ensure!(a == b, "SHA-256 в метаданных и SHA256SUMS.txt не совпали");
            a
        }
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => bail!("В релизе нет SHA-256 (digest)"),
    };
    let url = asset["browser_download_url"]
        .as_str()
        .context("Нет ссылки на установщик")?;
    ensure!(
        url.starts_with(DOWNLOAD_PREFIX),
        "Недопустимый источник загрузки"
    );
    Ok(Some(Update {
        version,
        asset: name,
        size,
        sha256,
        url: url.to_owned(),
    }))
}

/// Check the latest published release; `Ok(None)` when already up to date.
pub fn check(current: Version) -> Result<Option<Update>> {
    let body = http::get(LATEST, MAX_METADATA_BYTES)?;
    let text = String::from_utf8(body).context("Ответ не в UTF-8")?;
    // A newer release may omit the asset digest; its published checksum file is
    // then fetched as the fallback anchor. Existing digests are cross-checked.
    let newer = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|root| root["tag_name"].as_str().and_then(Version::parse))
        .filter(|v| *v > current);
    let sums = newer.and_then(|v| {
        http::get(&sums_url(&v), MAX_METADATA_BYTES)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    });
    select_release(&text, current, sums.as_deref())
}

pub fn updates_dir() -> PathBuf {
    crate::preferences::dir().join("updates")
}

const INSTALLER_PREFIX: &str = "CommaDock-Setup-";
const INSTALLER_SUFFIX: &str = "-x64.exe";

/// Strict release installer name (`CommaDock-Setup-X.Y.Z-x64.exe[.part]`) -> version.
fn installer_file_version(name: &str) -> Option<Version> {
    let name = name.strip_suffix(".part").unwrap_or(name);
    name.strip_prefix(INSTALLER_PREFIX)?
        .strip_suffix(INSTALLER_SUFFIX)
        .and_then(Version::parse)
}

/// Removes only old, strictly named CommaDock installers after an installed copy
/// was updated. When the running copy is portable or the directory is unreadable,
/// nothing is touched.
pub fn cleanup_old_installers() {
    if installed_dir().is_none() {
        return;
    }
    let _ = cleanup_in(&updates_dir(), Version::current(), true);
}

fn cleanup_in(dir: &Path, current: Version, installed: bool) -> Result<usize> {
    if !installed {
        return Ok(0);
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Some(version) = installer_file_version(&name) else {
            continue;
        };
        if version < current
            && entry.file_type().is_ok_and(|t| t.is_file())
            && std::fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Download the installer into the update directory, verify size and SHA-256,
/// and only then publish it under its final name.
pub fn download(update: &Update, dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).context("Не удалось создать папку обновлений")?;
    let target = dir.join(&update.asset);
    if target.is_file() {
        if std::fs::metadata(&target).is_ok_and(|m| m.len() == update.size)
            && sha256_file(&target).ok().as_deref() == Some(update.sha256.as_str())
        {
            return Ok(target);
        }
        let _ = std::fs::remove_file(&target);
    }
    let part = dir.join(format!("{}.part", update.asset));
    let _ = std::fs::remove_file(&part);
    let result = (|| -> Result<()> {
        use std::io::Write;
        let mut file = std::fs::File::create(&part).context("Не удалось создать файл")?;
        let mut hasher = Sha256::new();
        let mut written = 0u64;
        http::stream(&update.url, &mut |chunk| {
            written += chunk.len() as u64;
            ensure!(
                written <= update.size && written <= MAX_ASSET_BYTES,
                "Установщик больше заявленного размера"
            );
            hasher.update(chunk);
            file.write_all(chunk).context("Не удалось записать файл")
        })?;
        ensure!(
            written == update.size,
            "Размер загрузки не совпал: {written} вместо {}",
            update.size
        );
        let digest = hex(&hasher.finalize());
        ensure!(
            digest == update.sha256,
            "SHA-256 не совпал: {digest} вместо {}",
            update.sha256
        );
        file.sync_all()
            .context("Не удалось сбросить файл на диск")?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &target).context("Не удалось переименовать установщик")?;
    Ok(target)
}

pub fn sha256_file(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).context("Не удалось открыть файл")?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).context("Не удалось прочитать файл")?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(windows)]
mod http {
    use anyhow::{Context, Result, ensure};
    use windows::Win32::Networking::WinHttp::*;
    use windows::core::PCWSTR;

    struct Handle(*mut std::ffi::c_void);
    /// Session and connect handles must outlive the request handle.
    struct Response {
        request: Handle,
        _connect: Handle,
        _session: Handle,
    }
    impl Handle {
        fn new(ptr: *mut std::ffi::c_void, what: &str) -> Result<Self> {
            ensure!(!ptr.is_null(), "{what}");
            Ok(Self(ptr))
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn split(url: &str) -> Result<(String, String)> {
        let rest = url
            .strip_prefix("https://")
            .context("Разрешён только https")?;
        let (host, path) = match rest.split_once('/') {
            Some((host, path)) => (host, format!("/{path}")),
            None => (rest, "/".to_owned()),
        };
        ensure!(
            !host.is_empty() && !host.contains('@') && !host.contains(' '),
            "Некорректный адрес"
        );
        ensure!(
            path.bytes().all(|b| b.is_ascii_graphic()),
            "Некорректный путь"
        );
        Ok((host.to_owned(), path))
    }

    /// Trusted hosts for metadata and release assets only.
    fn trusted_host(host: &str) -> bool {
        matches!(
            host,
            "api.github.com" | "github.com" | "objects.githubusercontent.com"
        ) || host.ends_with(".githubusercontent.com")
    }

    fn open(url: &str, accept: &str) -> Result<Response> {
        let (host, path) = split(url)?;
        ensure!(trusted_host(&host), "Недопустимый хост: {host}");
        let agent = wide(&format!("CommaDock/{}", env!("CARGO_PKG_VERSION")));
        let session = unsafe {
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
        let session = Handle::new(session, "Не удалось инициализировать WinHTTP")?;
        unsafe {
            let _ = WinHttpSetTimeouts(session.0, 10_000, 15_000, 15_000, 30_000);
        }
        let host_w = wide(&host);
        let connect = unsafe {
            WinHttpConnect(
                session.0,
                PCWSTR(host_w.as_ptr()),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            )
        };
        let connect = Handle::new(connect, "Нет соединения с GitHub")?;
        let verb = wide("GET");
        let path_w = wide(&path);
        let request = unsafe {
            WinHttpOpenRequest(
                connect.0,
                PCWSTR(verb.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        let request = Handle::new(request, "Не удалось создать запрос")?;
        let headers = wide(&format!(
            "Accept: {accept}\r\nUser-Agent: CommaDock/{}\r\n",
            env!("CARGO_PKG_VERSION")
        ));
        unsafe {
            WinHttpSendRequest(
                request.0,
                Some(&headers[..headers.len() - 1]),
                None,
                0,
                0,
                0,
            )
        }
        .context("Не удалось отправить запрос")?;
        unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
            .context("Нет ответа GitHub")?;
        let status = status_code(request.0)?;
        ensure!(
            status == 200,
            match status {
                403 | 429 => "GitHub ограничил частоту запросов, попробуйте позже".to_owned(),
                404 => "Релизы не опубликованы".to_owned(),
                other => format!("GitHub ответил кодом {other}"),
            }
        );
        let final_url = final_url(request.0)?;
        let (final_host, _) = split(&final_url)?;
        ensure!(trusted_host(&final_host), "Редирект на недопустимый хост");
        Ok(Response {
            request,
            _connect: connect,
            _session: session,
        })
    }

    fn status_code(request: *mut std::ffi::c_void) -> Result<u32> {
        let mut status = 0u32;
        let mut len = std::mem::size_of::<u32>() as u32;
        unsafe {
            WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut _ as *mut std::ffi::c_void),
                &mut len,
                std::ptr::null_mut(),
            )
        }
        .context("Не удалось прочитать код ответа")?;
        Ok(status)
    }

    fn final_url(request: *mut std::ffi::c_void) -> Result<String> {
        let mut buf = [0u16; 2048];
        let mut len = (buf.len() * 2) as u32;
        unsafe {
            WinHttpQueryOption(
                request,
                WINHTTP_OPTION_URL,
                Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
                &mut len,
            )
        }
        .context("Не удалось прочитать итоговый адрес")?;
        let units = (len as usize) / 2;
        let text = String::from_utf16_lossy(&buf[..units.min(buf.len())]);
        Ok(text.trim_end_matches('\0').to_owned())
    }

    fn read(
        request: *mut std::ffi::c_void,
        limit: u64,
        mut sink: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<u64> {
        let mut total = 0u64;
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            let mut available = 0u32;
            unsafe { WinHttpQueryDataAvailable(request, &mut available) }
                .context("Обрыв соединения")?;
            if available == 0 {
                break;
            }
            let want = (available as usize).min(buf.len());
            let mut read = 0u32;
            unsafe {
                WinHttpReadData(
                    request,
                    buf.as_mut_ptr() as *mut std::ffi::c_void,
                    want as u32,
                    &mut read,
                )
            }
            .context("Не удалось прочитать ответ")?;
            if read == 0 {
                break;
            }
            total += read as u64;
            ensure!(total <= limit, "Ответ превышает допустимый размер");
            sink(&buf[..read as usize])?;
        }
        Ok(total)
    }

    pub fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
        let response = open(url, "application/vnd.github+json")?;
        let mut body = Vec::new();
        read(response.request.0, limit, |chunk| {
            body.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(body)
    }

    pub fn stream(url: &str, sink: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<u64> {
        let response = open(url, "application/octet-stream")?;
        read(response.request.0, u64::MAX, sink)
    }
}

#[cfg(not(windows))]
mod http {
    use anyhow::{Result, bail};
    pub fn get(_: &str, _: u64) -> Result<Vec<u8>> {
        bail!("Обновления доступны только в Windows")
    }
    pub fn stream(_: &str, _: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<u64> {
        bail!("Обновления доступны только в Windows")
    }
}

/// The installer directory, when this copy was installed (not a portable build).
pub fn installed_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    dir.join("unins000.exe").is_file().then_some(dir)
}

fn notice(title: &str, text: &str) {
    crate::tray::queue_notice(title, text);
}

/// Manual check from the tray; always reports back through the tray balloon.
pub fn manual_check() {
    let current = Version::current();
    match check(current) {
        Ok(Some(u)) => notice(
            &format!("Доступно обновление {}", u.version),
            "Откройте Настройки → Обновления, чтобы скачать и установить.",
        ),
        Ok(None) => notice(
            "Обновлений нет",
            &format!("Установлена последняя версия {current}."),
        ),
        Err(e) => notice("Не удалось проверить обновления", &format!("{e:#}")),
    }
}

/// Startup check; silent on failure and when already up to date.
pub fn auto_check() {
    if !crate::preferences::Preferences::load().auto_check_updates {
        return;
    }
    if let Ok(Some(u)) = check(Version::current()) {
        notice(
            &format!("Доступно обновление {}", u.version),
            "Откройте Настройки → Обновления, чтобы скачать и установить.",
        );
    }
}

pub fn release_url(version: &Version) -> String {
    format!("https://github.com/{REPO}/releases/tag/v{version}")
}

#[cfg(windows)]
pub fn open_url(url: &str) -> Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(result.0 as isize > 32, "Не удалось открыть браузер");
    Ok(())
}

#[cfg(not(windows))]
pub fn open_url(_: &str) -> Result<()> {
    bail!("Обновления доступны только в Windows")
}

#[cfg(windows)]
fn installer_command(path: &Path, dir: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let mut command = std::process::Command::new(path);
    // Command quotes whole arguments when needed; embedded quotes reach Inno as data.
    let mut destination = std::ffi::OsString::from("/DIR=");
    destination.push(dir);
    let mut log = std::ffi::OsString::from("/LOG=");
    log.push(dir.join("update-install.log"));
    command
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/UPDATER=1",
        ])
        .arg(destination)
        .arg(log)
        .creation_flags(DETACHED_PROCESS);
    command
}

/// Re-checks the installer bytes and starts the silent setup detached. The
/// installer waits for this process's mutex, installs, and starts CommaDock
/// again; the caller must quit so the executable is free.
#[cfg(windows)]
pub fn launch_installer(path: &Path, update: &Update) -> Result<()> {
    let dir = installed_dir().context("Автоустановка доступна только для установленной копии")?;
    let expected = updates_dir().join(&update.asset);
    ensure!(
        path.file_name() == expected.file_name(),
        "Недопустимый путь установщика"
    );
    ensure!(
        std::fs::metadata(path).is_ok_and(|m| m.len() == update.size),
        "Размер установщика изменился"
    );
    ensure!(
        sha256_file(path)? == update.sha256,
        "SHA-256 установщика изменился перед запуском"
    );
    installer_command(path, &dir)
        .spawn()
        .context("Не удалось запустить установщик")?;
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_installer(_: &Path, _: &Update) -> Result<()> {
    bail!("Обновления доступны только в Windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "tag_name": "v0.3.0",
        "name": "CommaDock 0.3.0",
        "draft": false,
        "prerelease": false,
        "body": "notes \u00abquoted\u00bb",
        "assets": [
            {"name": "CommaDock-ThirdPartyNotices.zip", "size": 100, "digest": "sha256:aaaa"},
            {"name": "CommaDock-Setup-0.3.0-x64.exe", "size": 62738589,
             "digest": "sha256:8e657dbc28dea5421ac1546af22e6cb23797d3622fa5e6a5450c587e9960ca42",
             "browser_download_url": "https://github.com/M1NATON/CommaDock/releases/download/v0.3.0/CommaDock-Setup-0.3.0-x64.exe"}
        ]
    }"#;

    const SUMS: &str = "8e657dbc28dea5421ac1546af22e6cb23797d3622fa5e6a5450c587e9960ca42  CommaDock-Setup-0.3.0-x64.exe\n";

    #[cfg(windows)]
    #[test]
    fn installer_paths_are_single_arguments_without_literal_quotes() {
        let dir = Path::new(r"C:\Мои программы\CommaDock");
        let cmd = installer_command(Path::new("setup.exe"), dir);
        let args: Vec<_> = cmd.get_args().collect();
        assert!(
            args.iter()
                .any(|a| *a == r"/DIR=C:\Мои программы\CommaDock")
        );
        assert!(
            args.iter()
                .any(|a| *a == r"/LOG=C:\Мои программы\CommaDock\update-install.log")
        );
    }

    #[test]
    fn version_parse_and_order() {
        assert_eq!(Version::parse("v0.2.0"), Some(Version(0, 2, 0)));
        assert_eq!(Version::parse("0.10.3"), Some(Version(0, 10, 3)));
        assert_eq!(Version::parse("0.2.0-rc1"), None);
        assert_eq!(Version::parse("0.2"), None);
        assert!(Version(0, 10, 0) > Version(0, 9, 9));
    }

    #[test]
    fn selects_newer_installer_asset() {
        let update = select_release(SAMPLE, Version(0, 2, 0), None)
            .unwrap()
            .unwrap();
        assert_eq!(update.version, Version(0, 3, 0));
        assert_eq!(update.asset, "CommaDock-Setup-0.3.0-x64.exe");
        assert_eq!(update.size, 62738589);
        assert!(update.sha256.starts_with("8e657dbc"));
        assert!(
            select_release(SAMPLE, Version(0, 3, 0), None)
                .unwrap()
                .is_none()
        );
        assert!(
            select_release(SAMPLE, Version(0, 4, 0), None)
                .unwrap()
                .is_none()
        );
        assert!(
            select_release(SAMPLE, Version(0, 2, 0), Some(SUMS))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn refuses_release_without_digest_or_wrong_host() {
        let no_digest = SAMPLE.replace(
            "\"digest\": \"sha256:8e657dbc28dea5421ac1546af22e6cb23797d3622fa5e6a5450c587e9960ca42\",",
            "",
        );
        assert!(select_release(&no_digest, Version(0, 2, 0), None).is_err());
        // The published checksum file is an accepted fallback anchor...
        assert!(
            select_release(&no_digest, Version(0, 2, 0), Some(SUMS))
                .unwrap()
                .is_some()
        );
        // ...but a conflicting anchor is refused.
        let conflicting = SUMS.replace("8e657dbc", "00000000");
        assert!(select_release(SAMPLE, Version(0, 2, 0), Some(&conflicting)).is_err());
        let bad_host = SAMPLE.replace("https://github.com/M1NATON", "https://evil.example/M1NATON");
        assert!(select_release(&bad_host, Version(0, 2, 0), None).is_err());
        let draft = SAMPLE.replace("\"draft\": false", "\"draft\": true");
        assert!(select_release(&draft, Version(0, 2, 0), None).is_err());
        let pre = SAMPLE.replace("\"prerelease\": false", "\"prerelease\": true");
        assert!(select_release(&pre, Version(0, 2, 0), None).is_err());
    }

    #[test]
    fn parses_checksum_manifest() {
        let sums = "8e657dbc28dea5421ac1546af22e6cb23797d3622fa5e6a5450c587e9960ca42  CommaDock-Setup-0.3.0-x64.exe\nbe44  other.zip\n";
        assert_eq!(
            parse_sums(sums, "CommaDock-Setup-0.3.0-x64.exe").as_deref(),
            Some("8e657dbc28dea5421ac1546af22e6cb23797d3622fa5e6a5450c587e9960ca42")
        );
        assert_eq!(parse_sums(sums, "missing.exe"), None);
        assert_eq!(parse_sums("zz  x.exe", "x.exe"), None);
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// Network test: fetches the real published installer (about 62 MB), checks
    /// both digest anchors, streams it to disk and re-uses the verified file.
    #[test]
    #[ignore = "network: downloads the published installer"]
    fn downloads_and_verifies_published_installer() {
        let update = check(Version(0, 0, 1))
            .expect("release feed")
            .expect("a published release newer than 0.0.1");
        let dir =
            std::env::temp_dir().join(format!("commadock-update-test-{}", std::process::id()));
        let path = download(&update, &dir).expect("download");
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            update.size,
            "size mismatch"
        );
        assert_eq!(sha256_file(&path).unwrap(), update.sha256);
        // A previously verified file is reused instead of downloaded again.
        assert_eq!(download(&update, &dir).unwrap(), path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_removes_only_old_strictly_named_installers() {
        let dir =
            std::env::temp_dir().join(format!("commadock-cleanup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = [
            "CommaDock-Setup-0.2.0-x64.exe",
            "CommaDock-Setup-0.2.0-x64.exe.part",
            "CommaDock-Setup-0.3.0-x64.exe",
            "CommaDock-Setup-0.3.0-x64.exe.part",
            "CommaDock-Setup-9.9.9-x64.exe",
            "CommaDock-Setup-0.2.0-x64.exe.bak",
            "notes.txt",
        ];
        for name in files {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::fs::create_dir(dir.join("CommaDock-Setup-0.1.0-x64.exe")).unwrap();
        assert_eq!(cleanup_in(&dir, Version(0, 3, 0), false).unwrap(), 0);
        assert!(dir.join("CommaDock-Setup-0.2.0-x64.exe").exists());
        assert_eq!(cleanup_in(&dir, Version(0, 3, 0), true).unwrap(), 2);
        assert!(!dir.join("CommaDock-Setup-0.2.0-x64.exe").exists());
        assert!(!dir.join("CommaDock-Setup-0.2.0-x64.exe.part").exists());
        for kept in [
            "CommaDock-Setup-0.3.0-x64.exe",
            "CommaDock-Setup-0.3.0-x64.exe.part",
            "CommaDock-Setup-9.9.9-x64.exe",
            "CommaDock-Setup-0.2.0-x64.exe.bak",
            "notes.txt",
            "CommaDock-Setup-0.1.0-x64.exe",
        ] {
            assert!(dir.join(kept).exists(), "must keep {kept}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
