//! GitHub marketplace client and extension installer.
//!
//! Extension repositories are discovered through the GitHub search API using
//! the `kite-ext` topic. Installations download the zip asset attached to the
//! repository's latest release, extract it with the Windows built-in `tar`
//! and drop the contained DLL(s) into the per-user extensions folder
//! (`%APPDATA%\Kite\extensions`).
//!
//! HTTP is implemented on top of WinHTTP (shipped with Windows) so the
//! launcher does not need to pull in an extra TLS/HTTP stack.

use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarketSort {
    Stars,
    Updated,
}

impl MarketSort {
    pub fn label(self) -> &'static str {
        match self {
            MarketSort::Stars => "Star 最多",
            MarketSort::Updated => "最近更新",
        }
    }

    fn api_params(self) -> &'static str {
        match self {
            MarketSort::Stars => "sort=stars&order=desc",
            MarketSort::Updated => "sort=updated&order=desc",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Repo {
    pub full_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub stargazers_count: u64,
}

/// Number of repositories requested per GitHub search page.
pub const PAGE_SIZE: u32 = 30;

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    items: Vec<Repo>,
    #[serde(default)]
    total_count: u64,
}

/// One page of GitHub search results.
pub struct SearchPage {
    pub repos: Vec<Repo>,
    pub total_count: u64,
    pub has_more: bool,
}

#[derive(Deserialize)]
pub(crate) struct Release {
    #[serde(default)]
    pub(crate) tag_name: String,
    #[serde(default)]
    pub(crate) assets: Vec<Asset>,
}

#[derive(Deserialize, Clone)]
pub(crate) struct Asset {
    pub(crate) name: String,
    pub(crate) browser_download_url: String,
    #[serde(default)]
    pub(crate) size: u64,
}

#[derive(Debug)]
pub struct InstallOutcome {
    pub repo: String,
    pub tag: String,
    /// File names placed into the user extensions folder.
    pub installed_files: Vec<String>,
    /// `(new_path, destination)` pairs applied on the next launch because the
    /// destination DLL was still loaded by this process.
    pub deferred: Vec<(String, String)>,
}

/// The DLL file name a repository is expected to install, used to show
/// "已安装" in the marketplace list. `kite-ext-color` → `kite_ext_color.dll`.
pub fn expected_dll_name(repo: &Repo) -> String {
    let base = if repo.name.is_empty() {
        repo.full_name.rsplit('/').next().unwrap_or("").to_string()
    } else {
        repo.name.clone()
    };
    format!("{}.dll", base.replace('-', "_").to_ascii_lowercase())
}

pub fn search_repositories(
    sort: MarketSort,
    query: &str,
    page: u32,
) -> Result<SearchPage, String> {
    let page = page.max(1);
    let url = build_search_url(sort, query, page);
    let response = http_get(&url, API_HEADERS)?;
    if response.status != 200 {
        return Err(format_http_error(response.status, &response.body));
    }
    let parsed: SearchResponse = serde_json::from_slice(&response.body)
        .map_err(|err| format!("解析 GitHub 搜索结果失败：{err}"))?;
    let fetched = parsed.items.len() as u64;
    // GitHub's search API never returns more than 1000 results.
    let accessible_total = parsed.total_count.min(1000);
    let has_more = fetched == u64::from(PAGE_SIZE)
        && u64::from(page) * u64::from(PAGE_SIZE) < accessible_total;
    Ok(SearchPage {
        repos: parsed.items,
        total_count: parsed.total_count,
        has_more,
    })
}

fn build_search_url(sort: MarketSort, query: &str, page: u32) -> String {
    let mut qualifiers = String::from("topic:kite-ext");
    let trimmed = query.trim();
    if !trimmed.is_empty() {
        qualifiers.push(' ');
        qualifiers.push_str(trimmed);
    }
    format!(
        "https://api.github.com/search/repositories?q={}&{}&per_page={}&page={}",
        percent_encode(&qualifiers),
        sort.api_params(),
        PAGE_SIZE,
        page.max(1)
    )
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn install_from_release(repo_full_name: &str) -> Result<InstallOutcome, String> {
    if repo_full_name.is_empty() || !repo_full_name.contains('/') {
        return Err("无效的仓库名称".into());
    }
    let release = latest_release(repo_full_name)?;
    let asset = pick_asset(&release.assets)
        .ok_or_else(|| "最新 Release 中没有可安装的 zip 资源".to_string())?;
    if asset.size > MAX_INSTALL_BYTES {
        return Err("Release 资源超过 128 MB，已取消下载".into());
    }
    let bytes = download(&asset.browser_download_url)?;
    install_zip_bytes(&bytes, repo_full_name, &release.tag_name)
}

const MAX_INSTALL_BYTES: u64 = 128 * 1024 * 1024;

/// Install an extension from a local `.zip` archive or `.dll` file (drag &
/// drop onto the launcher window). Local installs have no GitHub source, so
/// `repo` and `tag` are empty in the returned outcome.
pub fn install_local_file(path: &Path) -> Result<InstallOutcome, String> {
    let metadata = fs::metadata(path).map_err(|err| format!("无法读取文件：{err}"))?;
    if !metadata.is_file() {
        return Err("只能安装 .zip 或 .dll 文件".into());
    }
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension != "zip" && extension != "dll" {
        return Err("仅支持 .zip 或 .dll 文件".into());
    }
    if metadata.len() > MAX_INSTALL_BYTES {
        return Err("安装文件超过 128 MB，已取消安装".into());
    }
    match extension.as_str() {
        "zip" => {
            let bytes = fs::read(path).map_err(|err| format!("无法读取安装包：{err}"))?;
            install_zip_bytes(&bytes, "", "")
        }
        _ => {
            crate::plugins::validate_extension_dll(path).map_err(|err| {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("扩展");
                format!("{name} 不是有效的 Kite 扩展：{err}")
            })?;
            install_dll_files(&[path.to_path_buf()], "", "")
        }
    }
}

/// Fetch the latest release tag of a repo (e.g. `v0.1.2`).
pub fn latest_tag(repo_full_name: &str) -> Result<String, String> {
    let release = latest_release(repo_full_name)?;
    let tag = release.tag_name.trim();
    if tag.is_empty() {
        return Err("最新 Release 没有版本标签".into());
    }
    Ok(tag.to_string())
}

/// Fetch the latest published (non-draft, non-prerelease) release of a repo.
pub(crate) fn latest_release(repo_full_name: &str) -> Result<Release, String> {
    let release_url = format!("https://api.github.com/repos/{repo_full_name}/releases/latest");
    let response = http_get(&release_url, API_HEADERS)?;
    if response.status == 404 {
        return Err("该仓库还没有发布 Release".into());
    }
    if response.status != 200 {
        return Err(format_http_error(response.status, &response.body));
    }
    serde_json::from_slice(&response.body).map_err(|err| format!("解析 Release 失败：{err}"))
}

/// Download an asset URL into memory.
pub(crate) fn download(url: &str) -> Result<Vec<u8>, String> {
    let response = http_get(url, DOWNLOAD_HEADERS)?;
    if response.status != 200 {
        return Err(format!("下载失败（HTTP {}）", response.status));
    }
    if response.body.is_empty() {
        return Err("下载到的文件为空".into());
    }
    Ok(response.body)
}

fn pick_asset(assets: &[Asset]) -> Option<Asset> {
    let zips: Vec<&Asset> = assets
        .iter()
        .filter(|asset| asset.name.to_ascii_lowercase().ends_with(".zip"))
        .collect();
    zips.iter()
        .find(|asset| asset.name.to_ascii_lowercase().contains("windows"))
        .or_else(|| zips.first())
        .map(|asset| (*asset).clone())
}

fn install_zip_bytes(bytes: &[u8], repo: &str, tag: &str) -> Result<InstallOutcome, String> {
    let ext_dir = crate::plugins::user_extensions_dir();
    fs::create_dir_all(&ext_dir).map_err(|err| format!("无法创建扩展目录：{err}"))?;
    let stamp = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0)
    );
    let zip_path = ext_dir.join(format!(".install-{stamp}.zip"));
    fs::write(&zip_path, bytes).map_err(|err| format!("无法写入安装包：{err}"))?;
    let staging = ext_dir.join(format!(".staging-{stamp}"));
    fs::create_dir_all(&staging).map_err(|err| format!("无法创建解压目录：{err}"))?;

    let extracted = extract_zip(&zip_path, &staging);
    let _ = fs::remove_file(&zip_path);
    let dll_files = match extracted.and_then(|_| collect_dlls(&staging)) {
        Ok(files) => files,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(err);
        }
    };
    if dll_files.is_empty() {
        let _ = fs::remove_dir_all(&staging);
        return Err("压缩包中没有找到扩展 DLL".into());
    }
    // Refuse archives that contain no valid Kite extension at all (all DLLs
    // are still installed when at least one is valid, so helper DLLs shipped
    // alongside the extension keep working).
    if !dll_files
        .iter()
        .any(|path| crate::plugins::validate_extension_dll(path).is_ok())
    {
        let _ = fs::remove_dir_all(&staging);
        return Err("压缩包中没有找到有效的 Kite 扩展 DLL".into());
    }

    let result = install_dll_files(&dll_files, repo, tag);
    let _ = fs::remove_dir_all(&staging);
    result
}

fn install_dll_files(dll_files: &[PathBuf], repo: &str, tag: &str) -> Result<InstallOutcome, String> {
    let ext_dir = crate::plugins::user_extensions_dir();
    fs::create_dir_all(&ext_dir).map_err(|err| format!("无法创建扩展目录：{err}"))?;
    let mut installed_files = Vec::new();
    let mut deferred = Vec::new();
    for source in dll_files {
        let Some(file_name) = source.file_name().and_then(|name| name.to_str()).map(str::to_string) else {
            continue;
        };
        let destination = ext_dir.join(&file_name);
        // Dropping a DLL that already lives in the extensions directory is a
        // no-op reload; copying it onto itself would truncate the file.
        let same_file = fs::canonicalize(source)
            .ok()
            .zip(fs::canonicalize(&destination).ok())
            .is_some_and(|(source, destination)| source == destination);
        if same_file || fs::copy(source, &destination).is_ok() {
            installed_files.push(file_name);
        } else {
            // The destination DLL is probably mapped by this process; stage the
            // replacement beside it and let the next launch swap the files.
            let new_name = format!("{file_name}.new");
            let new_path = ext_dir.join(&new_name);
            fs::copy(source, &new_path)
                .map_err(|err| format!("无法写入扩展文件 {file_name}：{err}"))?;
            deferred.push((
                new_path.to_string_lossy().to_string(),
                destination.to_string_lossy().to_string(),
            ));
        }
    }
    Ok(InstallOutcome {
        repo: repo.to_string(),
        tag: tag.to_string(),
        installed_files,
        deferred,
    })
}

fn extract_zip(zip: &Path, dest: &Path) -> Result<(), String> {
    let system_tar = Path::new(r"C:\Windows\System32\tar.exe");
    let program = if system_tar.exists() {
        system_tar
    } else {
        Path::new("tar.exe")
    };
    let mut command = Command::new(program);
    command.arg("-xf").arg(zip).arg("-C").arg(dest);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command
        .output()
        .map_err(|err| format!("无法调用系统解压工具：{err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        return Err(if message.is_empty() {
            "解压安装包失败".to_string()
        } else {
            format!("解压安装包失败：{message}")
        });
    }
    Ok(())
}

fn collect_dlls(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = fs::read_dir(&current).map_err(|err| format!("无法读取解压目录：{err}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

pub(crate) fn format_http_error(status: u32, body: &[u8]) -> String {
    let message = serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|value| value.get("message").and_then(|msg| msg.as_str()).map(str::to_string));
    match (status, message) {
        (403 | 429, Some(msg)) if msg.to_ascii_lowercase().contains("rate limit") => {
            "GitHub API 请求过于频繁（未登录时每分钟最多 10 次搜索），请稍后重试".to_string()
        }
        (403 | 429, _) => "GitHub API 请求受限，请稍后重试".to_string(),
        (422, Some(msg)) => format!("搜索条件无效：{msg}"),
        (404, _) => "未找到对应的 GitHub 仓库".to_string(),
        (_, Some(msg)) => format!("GitHub API 返回错误（HTTP {status}）：{msg}"),
        (_, None) => format!("GitHub API 返回错误（HTTP {status}）"),
    }
}

pub(crate) const API_HEADERS: &str =
    "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n";
pub(crate) const DOWNLOAD_HEADERS: &str = "Accept: */*\r\n";

pub(crate) struct HttpResponse {
    pub(crate) status: u32,
    pub(crate) body: Vec<u8>,
}

fn parse_url(url: &str) -> Result<(bool, String, u16, String), String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("无效的 URL：{url}"))?;
    let secure = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(format!("不支持的协议：{scheme}")),
    };
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|ch| ch.is_ascii_digit()) => {
            let port = port.parse::<u16>().map_err(|_| "无效的端口".to_string())?;
            (host.to_string(), port)
        }
        _ => (authority.to_string(), if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err("无效的主机名".into());
    }
    Ok((secure, host, port, path.to_string()))
}

#[cfg(windows)]
pub(crate) fn http_get(url: &str, headers: &str) -> Result<HttpResponse, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::*;

    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let (secure, host, port, path) = parse_url(url)?;
    let agent = wide(concat!("Kite-Launcher/", env!("CARGO_PKG_VERSION")));
    let host_w = wide(&host);
    let path_w = wide(&path);
    let verb_w = wide("GET");
    let headers_w = wide(headers);
    let headers_len = headers.encode_utf16().count() as u32;

    unsafe {
        let mut session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if session.is_null() {
            session = WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            );
        }
        let session = Handle(session);
        if session.0.is_null() {
            return Err(format!("无法初始化网络组件（错误 {}）", GetLastError()));
        }
        let _ = WinHttpSetTimeouts(session.0, 8000, 10000, 15000, 30000);

        let connect = Handle(WinHttpConnect(session.0, host_w.as_ptr(), port, 0));
        if connect.0.is_null() {
            return Err(format!("无法连接 {host}（错误 {}）", GetLastError()));
        }
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            flags,
        ));
        if request.0.is_null() {
            return Err(format!("无法创建网络请求（错误 {}）", GetLastError()));
        }
        if WinHttpSendRequest(
            request.0,
            headers_w.as_ptr(),
            headers_len,
            ptr::null(),
            0,
            0,
            0,
        ) == 0
        {
            return Err(format!("发送网络请求失败（错误 {}）", GetLastError()));
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err(format!("等待 {} 响应失败（错误 {}）", host, GetLastError()));
        }

        let mut status: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        let mut index: u32 = 0;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut status_len,
            &mut index,
        );

        let mut body = Vec::new();
        loop {
            let mut available: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut available) == 0 {
                return Err(format!("读取响应失败（错误 {}）", GetLastError()));
            }
            if available == 0 {
                break;
            }
            let mut chunk = vec![0u8; available as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), available, &mut read) == 0 {
                return Err(format!("读取响应数据失败（错误 {}）", GetLastError()));
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
        Ok(HttpResponse { status, body })
    }
}

#[cfg(not(windows))]
pub(crate) fn http_get(_url: &str, _headers: &str) -> Result<HttpResponse, String> {
    Err("仅支持 Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_windows_zip_asset() {
        let assets = vec![
            Asset {
                name: "source.tar.gz".into(),
                browser_download_url: "x".into(),
                size: 1,
            },
            Asset {
                name: "ext-linux-x64.zip".into(),
                browser_download_url: "y".into(),
                size: 1,
            },
            Asset {
                name: "ext-windows-x64.zip".into(),
                browser_download_url: "z".into(),
                size: 1,
            },
        ];
        let picked = pick_asset(&assets).unwrap();
        assert_eq!(picked.name, "ext-windows-x64.zip");
    }

    #[test]
    fn parses_https_url() {
        let (secure, host, port, path) =
            parse_url("https://api.github.com/search/repositories?q=topic%3Akite-ext").unwrap();
        assert!(secure);
        assert_eq!(host, "api.github.com");
        assert_eq!(port, 443);
        assert_eq!(path, "/search/repositories?q=topic%3Akite-ext");
    }

    #[test]
    fn expected_dll_matches_repo_name() {
        let repo = Repo {
            full_name: "kite-official/kite-ext-color".into(),
            name: "kite-ext-color".into(),
            description: None,
            stargazers_count: 0,
        };
        assert_eq!(expected_dll_name(&repo), "kite_ext_color.dll");
    }

    #[test]
    fn builds_paginated_search_url() {
        let url = build_search_url(MarketSort::Stars, "  color tool ", 2);
        assert_eq!(
            url,
            "https://api.github.com/search/repositories?q=topic%3Akite-ext%20color%20tool&sort=stars&order=desc&per_page=30&page=2"
        );
        let url = build_search_url(MarketSort::Updated, "", 1);
        assert_eq!(
            url,
            "https://api.github.com/search/repositories?q=topic%3Akite-ext&sort=updated&order=desc&per_page=30&page=1"
        );
    }

    #[test]
    fn percent_encodes_unicode() {
        assert_eq!(percent_encode("配色"), "%E9%85%8D%E8%89%B2");
    }

    #[test]
    fn local_install_rejects_non_extension_files() {
        let dir = std::env::temp_dir().join(format!("kite-market-local-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let txt = dir.join("notes.txt");
        fs::write(&txt, b"hello").unwrap();
        let err = install_local_file(&txt).unwrap_err();
        assert!(err.contains(".zip 或 .dll"), "unexpected error: {err}");
        let missing = dir.join("missing.zip");
        let err = install_local_file(&missing).unwrap_err();
        assert!(err.contains("无法读取文件"), "unexpected error: {err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn dll_install_defers_locked_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("kite-market-dll-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let appdata = root.join("appdata");
        let source_dir = root.join("source");
        fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("kite_ext_demo.dll");
        fs::write(&source, b"v1").unwrap();
        let previous = std::env::var_os("APPDATA");
        // SAFETY: this is the only test in this binary that mutates APPDATA,
        // and no other test reads it.
        unsafe { std::env::set_var("APPDATA", &appdata) };
        let installed = appdata.join("Kite").join("extensions").join("kite_ext_demo.dll");
        let first = install_dll_files(std::slice::from_ref(&source), "", "").unwrap();
        assert_eq!(first.installed_files, vec!["kite_ext_demo.dll".to_string()]);
        assert!(first.deferred.is_empty());
        assert_eq!(fs::read(&installed).unwrap(), b"v1");

        fs::write(&source, b"v2").unwrap();
        // Hold the installed DLL open without sharing so fs::copy fails just
        // like a DLL already mapped by the running launcher.
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&installed).unwrap();
        let second = install_dll_files(std::slice::from_ref(&source), "", "").unwrap();
        assert!(second.installed_files.is_empty());
        assert_eq!(second.deferred.len(), 1);
        let staged = appdata.join("Kite").join("extensions").join("kite_ext_demo.dll.new");
        assert_eq!(fs::read(&staged).unwrap(), b"v2");
        drop(lock);
        // SAFETY: see above.
        unsafe {
            match previous {
                Some(value) => std::env::set_var("APPDATA", value),
                None => std::env::remove_var("APPDATA"),
            }
        }
        let _ = fs::remove_dir_all(&root);
    }
}
