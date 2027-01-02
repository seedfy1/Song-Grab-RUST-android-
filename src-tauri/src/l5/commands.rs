//! L5 命令层：#[tauri::command] 薄封装——参数校验 → 经 State 取生产实现 → 调 L4 → L0 DTO 返回。
//!
//! 允许依赖 L0 / L4（经 State 拿 L2 trait 实例）；不放业务逻辑、不放重试、不直接调 L1、
//! 不透传 serde_json::Value。需要 dialog / shell / 窗口 / 凭证或任务队列的命令仍返回
//! info-insufficient，不伪造成功。

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::AppState;
use crate::l0::config::{app_root, read_text_file};
use crate::l0::dto::{DownloadItemDto, DownloadResultDto, SongDto, TrialItemDto, TrialResultDto};
use crate::l0::error::{AppError, ErrorCode};
use crate::l0::source_catalog::{is_qr_source, is_known, label, QR_SOURCES, SOURCES};
use crate::l2::dto::SongQuery;
use crate::l2::traits::{SourceResolver, Store};
use crate::l3::naming::render as render_name;
use crate::l1::music_dl_sidecar::{source_cookie_path, write_source_cookie, MusicDlSidecar};
use crate::l1::process_runner::StdCommandRunner;
use crate::l3::state::GrabState;
use crate::l3::text::split_author_choices;
use crate::l4::grab::{need_author_tsv, pick_display, select_song, GrabOutcome, GrabRequest, SelectVia};
use crate::l5::outcome::CommandOutcome;
use crate::l5::validate::{normalize_cookie_text, normalize_netease_cookie_text, sanitize_songs, sanitize_words, valid_bili_preview_url, valid_theme, valid_update_url};

const MAX_WORDS: usize = 100;
const WORD_CHARS: usize = 40;
const MAX_SONGS: usize = 1000;
const SONG_CHARS: usize = 120;

fn insufficient(command: &'static str, why: &str) -> CommandOutcome {
    CommandOutcome::insufficient(command, format!("{why}（链外，需点名；未执行、未伪造）"))
}

/// 进程内下载控制：按首级暂停/取消，并收集失败项与故障事件。
#[derive(Debug, Default)]
pub struct DownloadControl {
    cancel: std::sync::atomic::AtomicBool,
    pause: std::sync::atomic::AtomicBool,
    wake: std::sync::Mutex<()>,
    cv: std::sync::Condvar,
    faults: std::sync::Mutex<Vec<String>>,
    failed: std::sync::Mutex<Vec<String>>,
}

impl DownloadControl {
    fn flag(&self, paused: bool) -> bool {
        use std::sync::atomic::Ordering;
        self.cancel.load(Ordering::SeqCst) || (paused && self.pause.load(Ordering::SeqCst))
    }

    pub fn reset(&self) {
        use std::sync::atomic::Ordering;
        self.cancel.store(false, Ordering::SeqCst);
        self.pause.store(false, Ordering::SeqCst);
        self.notify();
    }

    fn notify(&self) {
        let guard = self.wake.lock().unwrap_or_else(|e| e.into_inner());
        self.cv.notify_all();
        drop(guard);
    }

    pub fn cancel(&self) {
        use std::sync::atomic::Ordering;
        self.cancel.store(true, Ordering::SeqCst);
        self.pause.store(false, Ordering::SeqCst);
        self.notify();
    }

    pub fn pause(&self) {
        use std::sync::atomic::Ordering;
        self.pause.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        use std::sync::atomic::Ordering;
        self.pause.store(false, Ordering::SeqCst);
        self.notify();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag(false)
    }

    pub fn is_paused(&self) -> bool {
        use std::sync::atomic::Ordering;
        self.pause.load(Ordering::SeqCst)
    }

    /// 暂停时阻塞等待恢复或取消；返回是否继续执行后续曲目。
    pub fn wait_if_paused(&self) -> bool {
        let guard = self.wake.lock().unwrap_or_else(|e| e.into_inner());
        let guard = self
            .cv
            .wait_while(guard, |_| self.is_paused() && !self.is_cancelled())
            .unwrap_or_else(|e| e.into_inner());
        drop(guard);
        !self.is_cancelled()
    }

    pub fn record_fault(&self, input: &str, reason: &str) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let clean = |s: &str| {
            s.replace(['\t', '\r', '\n'], " ")
        };
        let line = format!("{}\t{}\t{}", secs, clean(input), clean(reason));
        if let Ok(mut list) = self.faults.lock() {
            list.push(line);
        }
    }

    pub fn record_failed(&self, input: &str) {
        if let Ok(mut list) = self.failed.lock() {
            if !list.iter().any(|x| x == input) {
                list.push(input.to_owned());
            }
        }
    }

    pub fn take_failed(&self) -> Vec<String> {
        self.failed
            .lock()
            .map(|mut list| std::mem::take(&mut *list))
            .unwrap_or_default()
    }

    pub fn fault_tsv(&self) -> String {
        let mut out = String::from("unix_seconds\tinput\treason\n");
        if let Ok(list) = self.faults.lock() {
            for line in list.iter() {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }

    pub fn fault_count(&self) -> usize {
        self.faults.lock().map(|list| list.len()).unwrap_or(0)
    }
}

/// 目录选择结果（对话框已接线后返回，前端按 ok/path 消费）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct PathOutcome {
    pub ok: bool,
    pub path: String,
    pub message: String,
}

/// 歌单文本导入结果（对话框 + 读文件已接线后返回，前端按 ok/text 消费）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SongListOutcome {
    pub ok: bool,
    pub path: String,
    pub text: String,
    pub message: String,
}

// ---------------------------------------------------------------- 版本 / 桥（已有）

#[tauri::command]
pub fn songgrab_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[tauri::command]
pub fn ping() -> String {
    "pong".to_owned()
}

// ---------------------------------------------------------------- 设置：纯校验即可完成

#[tauri::command]
pub fn set_theme(theme: String) -> Result<CommandOutcome, String> {
    if !valid_theme(&theme) {
        return Err("主题只接受 light / dark / system".to_owned());
    }
    Ok(CommandOutcome::ok(
        "set_theme",
        "主题参数已校验；界面切换由前端即时生效，持久化属链外",
    ))
}

#[tauri::command]
pub fn set_words(words: Vec<String>) -> CommandOutcome {
    let clean = sanitize_words(&words, MAX_WORDS, WORD_CHARS);
    CommandOutcome::ok(
        "set_words",
        format!("词条参数已校验：{} 条有效（去空/去重/限长）", clean.len()),
    )
}

#[tauri::command]
pub fn set_cookie_enabled(enabled: bool) -> CommandOutcome {
    CommandOutcome::ok(
        "set_cookie_enabled",
        format!("登录态开关参数已校验：{}", if enabled { "启用" } else { "停用" }),
    )
}

#[tauri::command]
pub fn set_update_url(url: String) -> Result<CommandOutcome, String> {
    if !valid_update_url(&url) {
        return Err("更新源必须是 http(s) 绝对地址".to_owned());
    }
    Ok(CommandOutcome::ok("set_update_url", "更新源参数已校验"))
}

// ---------------------------------------------------------------- 说明（文件读取，已接线）

#[tauri::command]
pub fn read_manual(_state: State<'_, AppState>) -> Result<String, String> {
    read_manual_inner()
}

fn read_manual_inner() -> Result<String, String> {
    let root = app_root().map_err(|e| e.to_string())?;
    read_text_file(&root.join("使用说明.md")).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- Cookie / 扫码（凭证、网络）

#[tauri::command]
pub async fn import_cookie_file(app: AppHandle) -> CommandOutcome {
    let picked = app
        .dialog()
        .file()
        .add_filter("Cookie 文件", &["txt"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return CommandOutcome::failed("import_cookie_file", "未选择 Cookie 文件，未导入");
    };
    let path = match file.into_path() {
        Ok(p) => p,
        Err(err) => {
            return CommandOutcome::failed("import_cookie_file", format!("无法取得所选文件路径：{err}"))
        }
    };
    let text = match read_text_file(&path) {
        Ok(t) => t,
        Err(err) => {
            return CommandOutcome::failed("import_cookie_file", format!("读取 Cookie 文件失败：{err}"))
        }
    };
    let (count, has_sessdata, normalized) = normalize_cookie_text(&text);
    if count == 0 {
        return CommandOutcome::failed(
            "import_cookie_file",
            "没有从文件里解析到任何 Cookie，请确认导出的是 Netscape 格式的 cookies.txt",
        );
    }
    let root = match app_root() {
        Ok(r) => r,
        Err(err) => {
            return CommandOutcome::failed("import_cookie_file", format!("无法定位程序目录：{err}"))
        }
    };
    let dest = root.join("cookies.txt");
    if let Err(err) = fs::write(&dest, normalized.as_bytes()) {
        return CommandOutcome::failed("import_cookie_file", format!("写入 Cookie 文件失败：{err}"));
    }
    CommandOutcome::ok(
        "import_cookie_file",
        format!(
            "已导入 Cookie：{count} 条{}，写入程序目录 cookies.txt",
            if has_sessdata { "（含 SESSDATA）" } else { "（不含 SESSDATA）" }
        ),
    )
}

/// 纯逻辑内层：把粘贴的 Cookie 文本规范化后写入指定程序目录的 cookies.txt。
/// 只返回条数与是否含 SESSDATA，绝不回显值、不打印值。
fn import_cookie_text_into(root: &std::path::Path, text: &str) -> CommandOutcome {
    let (count, has_sessdata, normalized) = normalize_cookie_text(text);
    if count == 0 {
        return CommandOutcome::failed(
            "import_cookie_text",
            "没有解析到任何 B站 Cookie，请粘贴浏览器复制的 Cookie 文本",
        );
    }
    let dest = root.join("cookies.txt");
    if let Err(err) = fs::write(&dest, normalized.as_bytes()) {
        return CommandOutcome::failed("import_cookie_text", format!("写入 Cookie 文件失败：{err}"));
    }
    CommandOutcome::ok(
        "import_cookie_text",
        format!(
            "已导入 Cookie：{count} 条{}，写入程序目录 cookies.txt",
            if has_sessdata { "（含 SESSDATA）" } else { "（不含 SESSDATA）" }
        ),
    )
}

/// 粘贴即导入 B站 Cookie：文本从界面输入框传入，写程序目录 cookies.txt（与 netease_cookie.txt 独立）。
#[tauri::command]
pub fn import_cookie_text(text: String) -> CommandOutcome {
    let root = match app_root() {
        Ok(r) => r,
        Err(err) => {
            return CommandOutcome::failed("import_cookie_text", format!("无法定位程序目录：{err}"))
        }
    };
    import_cookie_text_into(&root, &text)
}

/// 粘贴即导入网易云 Cookie：与 B站 cookies.txt 分开写 netease_cookie.txt，不回显 Cookie 值。
#[tauri::command]
pub fn import_netease_cookie_text(text: String) -> CommandOutcome {
    let (count, has_music_u, normalized) = normalize_netease_cookie_text(&text);
    if count == 0 {
        return CommandOutcome::failed(
            "import_netease_cookie_text",
            "没有解析到任何网易云 Cookie，请粘贴浏览器复制的 Cookie 文本",
        );
    }
    let root = match app_root() {
        Ok(r) => r,
        Err(err) => {
            return CommandOutcome::failed("import_netease_cookie_text", format!("无法定位程序目录：{err}"))
        }
    };
    if let Err(err) = fs::write(root.join("netease_cookie.txt"), normalized.as_bytes()) {
        return CommandOutcome::failed("import_netease_cookie_text", format!("写入网易云 Cookie 文件失败：{err}"));
    }
    CommandOutcome::ok(
        "import_netease_cookie_text",
        format!(
            "已导入网易云 Cookie：{count} 条{}，写入程序目录 netease_cookie.txt",
            if has_music_u { "（含 MUSIC_U）" } else { "（不含 MUSIC_U）" }
        ),
    )
}

const ACCOUNT_COOKIE_FILES: [&str; 3] = ["cookies.txt", "netease_cookie.txt", "source_cookies.json"];

/// 只删除程序目录下白名单内的Cookie文件，绝不触碰用户其它文件。
fn clear_cookie_files(root: &std::path::Path) -> (usize, Vec<String>) {
    let mut removed = 0usize;
    let mut errors = Vec::new();
    for name in ACCOUNT_COOKIE_FILES {
        let path = root.join(name);
        if !path.is_file() {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => removed += 1,
            Err(err) => errors.push(format!("{name}：{err}")),
        }
    }
    (removed, errors)
}

/// 清空账号登录态：清 WebView2 浏览数据（含内存 Cookie）、删程序目录三个 Cookie 文件、重载页面。
/// 必须是 async 命令：WebView2 在同步命令里调用会死锁（wry#583）。
#[tauri::command]
pub async fn clear_account_cache(app: AppHandle) -> CommandOutcome {
    let Some(win) = app.get_webview_window("main") else {
        return CommandOutcome::failed("clear_account_cache", "未找到主窗口，未清缓存");
    };
    if let Err(err) = win.clear_all_browsing_data() {
        return CommandOutcome::failed("clear_account_cache", format!("清空 WebView 浏览数据失败：{err}"));
    }
    let root = match app_root() {
        Ok(r) => r,
        Err(err) => return CommandOutcome::failed("clear_account_cache", format!("无法定位程序目录：{err}")),
    };
    let (removed, errors) = clear_cookie_files(&root);
    if let Err(err) = win.reload() {
        return CommandOutcome::failed("clear_account_cache", format!("已清数据但页面重载失败：{err}"));
    }
    let mut message = format!("已清空 WebView 浏览数据、删除 {removed} 个 Cookie 文件并重新加载页面");
    if !errors.is_empty() {
        message.push_str(&format!("；未删除：{}", errors.join("、")));
    }
    CommandOutcome::ok("clear_account_cache", message)
}

/// B站 Cookie 状态：有无磁盘 Cookie 文件、是否登录有效、是否有效大会员、登录用户名。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiliCookieStateOutcome {
    pub has_cookie: bool,
    pub probe_ok: bool,
    pub is_login: bool,
    pub is_vip: bool,
    pub uname: String,
}

/// 只读检测 B站 Cookie 状态：读程序目录 cookies.txt 并调 nav 读取登录态/大会员/用户名。
/// 网络失败时仍如实返回 has_cookie，is_login/is_vip 归 false、uname 为空，不伪造。
#[tauri::command]
pub async fn bili_cookie_state() -> BiliCookieStateOutcome {
    let has_file = crate::l1::tools::default_cookie_file().is_some();
    match crate::l1::bili_link::bili_cookie_state(None) {
        Ok(st) => BiliCookieStateOutcome {
            has_cookie: st.has_cookie,
            probe_ok: true,
            is_login: st.is_login,
            is_vip: st.is_vip,
            uname: st.uname,
        },
        Err(_) => BiliCookieStateOutcome {
            has_cookie: has_file,
            probe_ok: false,
            is_login: false,
            is_vip: false,
            uname: String::new(),
        },
    }
}

/// 导入网易云 Cookie：选 txt → 规范化 → 写程序目录 netease_cookie.txt。
/// 与 B站 cookies.txt 完全分开；消息只报条数与是否含 MUSIC_U，不打印 Cookie 值。
#[tauri::command]
pub async fn import_netease_cookie_file(app: AppHandle) -> CommandOutcome {
    let picked = app
        .dialog()
        .file()
        .add_filter("Cookie 文件", &["txt"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return CommandOutcome::failed("import_netease_cookie_file", "未选择 Cookie 文件，未导入");
    };
    let path = match file.into_path() {
        Ok(p) => p,
        Err(err) => {
            return CommandOutcome::failed(
                "import_netease_cookie_file",
                format!("无法取得所选文件路径：{err}"),
            )
        }
    };
    let text = match read_text_file(&path) {
        Ok(t) => t,
        Err(err) => {
            return CommandOutcome::failed(
                "import_netease_cookie_file",
                format!("读取 Cookie 文件失败：{err}"),
            )
        }
    };
    let (count, has_music_u, normalized) = normalize_netease_cookie_text(&text);
    if count == 0 {
        return CommandOutcome::failed(
            "import_netease_cookie_file",
            "没有从文件里解析到任何网易云 Cookie，请确认文件内容是 Cookie 文本或 Netscape 格式",
        );
    }
    let root = match app_root() {
        Ok(r) => r,
        Err(err) => {
            return CommandOutcome::failed(
                "import_netease_cookie_file",
                format!("无法定位程序目录：{err}"),
            )
        }
    };
    let dest = root.join("netease_cookie.txt");
    if let Err(err) = fs::write(&dest, normalized.as_bytes()) {
        return CommandOutcome::failed(
            "import_netease_cookie_file",
            format!("写入网易云 Cookie 文件失败：{err}"),
        );
    }
    CommandOutcome::ok(
        "import_netease_cookie_file",
        format!(
            "已导入网易云 Cookie：{count} 条{}，写入程序目录 netease_cookie.txt",
            if has_music_u { "（含 MUSIC_U）" } else { "（不含 MUSIC_U）" }
        ),
    )
}

#[tauri::command]
pub fn start_qr_login(state: State<'_, AppState>) -> Result<String, String> {
    let start = crate::l1::bili::qr_start_request().map_err(|e| e.message().to_owned())?;
    let uri = crate::l1::bili::qr_png_data_uri(&start.url).map_err(|e| e.message().to_owned())?;
    state.remember_qr_key(Some(start.key));
    Ok(uri)
}

#[tauri::command]
pub fn poll_qr_login(state: State<'_, AppState>) -> Result<String, String> {
    poll_qr_login_inner(state.qr_key().as_deref())
}

/// 纯逻辑内层：返回人话状态；成功时把白名单 Cookie 写进程序目录 cookies.txt。
/// 凭据 key 与 Cookie 值都不进 message、不进日志。
fn poll_qr_login_inner(key: Option<&str>) -> Result<String, String> {
    let key = key.ok_or_else(|| "尚无扫码会话，请先获取二维码".to_owned())?;
    let poll = crate::l1::bili::qr_poll_request(key).map_err(|e| e.message().to_owned())?;
    let text = crate::l1::bili::qr_status_text(poll.code).to_owned();
    if poll.code != 0 {
        return Ok(text);
    }
    let pairs = poll.cookies.iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
    let (count, has_sessdata, netscape) = normalize_cookie_text(&pairs);
    if count == 0 {
        return Err("扫码成功但未拿到白名单 Cookie，请重试".to_owned());
    }
    let root = app_root().map_err(|e| format!("无法定位程序目录：{e}"))?;
    fs::write(root.join("cookies.txt"), netscape.as_bytes())
        .map_err(|e| format!("写入 Cookie 文件失败：{e}"))?;
    Ok(format!(
        "{text}：已写入 {count} 条 Cookie{}，写入程序目录 cookies.txt",
        if has_sessdata { "（含 SESSDATA）" } else { "（不含 SESSDATA）" }
    ))
}

#[tauri::command]
pub fn cancel_qr_login(state: State<'_, AppState>) -> CommandOutcome {
    state.remember_qr_key(None);
    CommandOutcome::ok("cancel_qr_login", "已关闭扫码窗口，扫码会话已取消")
}

// ---------------------------------------------------------------- 多源：目录 / Cookie / 扫码

/// 给界面渲染 7 个音源开关、Cookie 入口与 5 个扫码入口；
/// `stub_risk` 明确区分「接口有」与「真能搜到」，不把列得出名字当能力。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SourceCatalogItem {
    pub key: &'static str,
    pub label: &'static str,
    pub builtin: bool,
    pub qr_login: bool,
    pub cookie_entry: bool,
    pub stub_risk: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SourceCatalogOutcome {
    pub sources: Vec<SourceCatalogItem>,
    pub qr_sources: Vec<&'static str>,
    pub note: String,
}

#[tauri::command]
pub fn source_catalog() -> SourceCatalogOutcome {
    use crate::l0::source_catalog::Capability;
    SourceCatalogOutcome {
        sources: SOURCES.iter().map(|info| SourceCatalogItem {
            key: info.key,
            label: info.label,
            builtin: info.capability == Capability::Builtin,
            qr_login: info.qr_login,
            cookie_entry: info.cookie_entry,
            stub_risk: info.capability == Capability::SidecarStubRisk,
        }).collect(),
        qr_sources: QR_SOURCES.to_vec(),
        note: "标注「接口有，数据可能为空壳」的音源只保证方法存在，不保证能搜到真实数据；详见 docs/CAPABILITY.md".to_owned(),
    }
}

/// 多源音质档位（码率区第三组）：从已装配 sidecar 端口的 `qualities` 查表结果归一，
/// 不联网（只有 `--available` 才探测账号权益）、不伪造档位键；某源读取失败时如实给空列表。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SidecarQualityOption {
    pub value: String,
    pub label: String,
    pub format: Option<String>,
    pub bitrate: Option<u64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SidecarQualityGroup {
    pub source: String,
    pub label: String,
    pub options: Vec<SidecarQualityOption>,
}

/// 只从 music-lib 实际返回的 AudioQualityOption 字段取值；取不到的字段跳过，不猜测结构。
fn sidecar_quality_option(v: &serde_json::Value) -> Option<SidecarQualityOption> {
    let obj = v.as_object()?;
    let value = ["value", "Value", "quality", "name"]
        .iter()
        .find_map(|k| obj.get(*k))
        .and_then(|x| x.as_str())?
        .trim()
        .to_owned();
    if value.is_empty() {
        return None;
    }
    let label = ["label", "Label", "title", "desc", "description", "name"]
        .iter()
        .find_map(|k| obj.get(*k))
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| value.clone());
    let format = ["format", "Format"]
        .iter()
        .find_map(|k| obj.get(*k))
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let bitrate = ["bitrate", "Bitrate"]
        .iter()
        .find_map(|k| obj.get(*k))
        .and_then(|x| x.as_u64())
        .filter(|n| *n > 0);
    Some(SidecarQualityOption { value, label, format, bitrate })
}

#[tauri::command]
pub fn sidecar_qualities(state: State<'_, AppState>) -> Vec<SidecarQualityGroup> {
    crate::l0::source_catalog::SIDECAR_SEARCH_SOURCES
        .iter()
        .map(|key| {
            // 经 State 取已装配的多源端口，只读取查表档位，不发起下载/取链。
            let options = state
                .linker
                .extra
                .get(*key)
                .and_then(|adapter| adapter.qualities().ok())
                .map(|values| values.iter().filter_map(sidecar_quality_option).collect())
                .unwrap_or_default();
            SidecarQualityGroup {
                source: (*key).to_owned(),
                label: crate::l0::source_catalog::label(key).to_owned(),
                options,
            }
        })
        .collect()
}

/// 多源 Cookie 导入：写入程序目录 source_cookies.json，不与 B站 cookies.txt / 网易 netease_cookie.txt 混用。
/// 返回文案只含源名，不回显 Cookie 值。
#[tauri::command]
pub fn import_source_cookie(source: String, text: String) -> CommandOutcome {
    let key = source.trim().to_owned();
    if !is_known(&key) || !crate::l0::source_catalog::SIDECAR_SEARCH_SOURCES.contains(&key.as_str()) {
        return CommandOutcome::failed("import_source_cookie", "未知音源或该音源走独立 Cookie 文件");
    }
    if text.trim().is_empty() {
        return CommandOutcome::failed("import_source_cookie", "Cookie 内容为空");
    }
    let Some(path) = source_cookie_path() else {
        return CommandOutcome::failed("import_source_cookie", "无法定位程序目录");
    };
    match write_source_cookie(&key, &text, &path) {
        Ok(()) => CommandOutcome::ok(
            "import_source_cookie",
            format!("已导入{} Cookie（写入 source_cookies.json）", label(&key)),
        ),
        Err(err) => CommandOutcome::failed(
            "import_source_cookie",
            format!("导入失败：{}", err.code().label()),
        ),
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct QrMultiStart {
    pub source: String,
    pub key: String,
    pub image: String,
    pub message: String,
}

fn multi_adapter(source: &str, _state: &AppState) -> MusicDlSidecar<StdCommandRunner> {
    crate::android_log::bridge(&format!("multi_adapter source={}", source));
    MusicDlSidecar::for_source(
        StdCommandRunner::default(),
        crate::l1::embedded_sidecar::ensure_program(),
        source_cookie_path(),
        source,
    )
}

/// 5 个扫码源（netease / qq / qq_wx / kugou / bilibili）的会话创建；
/// 二维码仍是后端本地生成的 data URI，不把网页地址直接塞进 img。
#[tauri::command]
pub fn qr_start_multi(source: String, state: State<'_, AppState>) -> Result<QrMultiStart, String> {
    let key = source.trim().to_owned();
    if !is_qr_source(&key) {
        return Err("该音源不支持扫码登录".to_owned());
    }
    let session = multi_adapter(&key, &state).qr_create().map_err(|e| e.message().to_owned())?;
    let image = crate::l1::bili::qr_png_data_uri(&session.url)
        .map_err(|e| e.message().to_owned())?;
    Ok(QrMultiStart { source: key, key: session.key, image, message: "等待扫码…".to_owned() })
}

/// 多源扫码轮询：文案口径对齐前端（「登录成功」/「二维码已过期」开头）。
/// 成功时只把 Cookie 写进 source_cookies.json，凭据值不进 message、不进日志。
#[tauri::command]
pub fn qr_poll_multi(source: String, key: String, state: State<'_, AppState>) -> Result<String, String> {
    let src = source.trim().to_owned();
    if !is_qr_source(&src) {
        return Err("该音源不支持扫码登录".to_owned());
    }
    let result = multi_adapter(&src, &state).qr_check(key.trim()).map_err(|e| e.message().to_owned())?;
    match result.status.as_str() {
        "success" => {
            if result.cookie.trim().is_empty() {
                return Err("扫码成功但未拿到 Cookie，请重试".to_owned());
            }
            let Some(path) = source_cookie_path() else {
                return Err("无法定位程序目录".to_owned());
            };
            // Cookie 落到它自己的音源键下；qq_wx 是 qq 的微信登录分支，写 qq。
            let cookie_source = if src == "qq_wx" { "qq" } else { src.as_str() };
            write_source_cookie(cookie_source, &result.cookie, &path)
                .map_err(|e| e.code().label().to_owned())?;
            Ok(format!("登录成功：已写入{} Cookie", label(cookie_source)))
        }
        "waiting" => Ok("等待扫码".to_owned()),
        "scanned" => Ok("已扫码，请在手机上确认".to_owned()),
        "expired" => Ok("二维码已过期，请重新获取".to_owned()),
        "failed" => Ok("扫码失败，请重新获取二维码".to_owned()),
        other => Ok(format!("扫码状态：{other}")),
    }
}

// ---------------------------------------------------------------- 诊断 / 导出 / 恢复

#[tauri::command]
pub fn diag(state: State<'_, AppState>) -> CommandOutcome {
    CommandOutcome::ok("diag", state.diag_text())
}

#[tauri::command]
pub fn export_need(state: State<'_, AppState>, out_dir: Option<String>) -> CommandOutcome {
    export_need_inner(state.last_trial_result().as_ref(), out_dir.as_deref())
}

/// 把最近一次试搜里「无作者 / 待确认 / 失败」的项写成待补作者 TSV。
fn export_need_inner(last: Option<&TrialResultDto>, out_dir: Option<&str>) -> CommandOutcome {
    let Some(result) = last else {
        return CommandOutcome::failed("export_need", "尚无试搜结果，请先试搜再导出（未执行）");
    };
    let (count, tsv) = need_author_tsv(result);
    if count == 0 {
        return CommandOutcome::failed("export_need", "没有待补项可导出（未执行）");
    }
    let dir = out_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| app_root().ok());
    let Some(dir) = dir else {
        return CommandOutcome::failed("export_need", "无法确定导出目录（未执行）");
    };
    if let Err(err) = fs::create_dir_all(&dir) {
        return CommandOutcome::failed("export_need", format!("导出目录创建失败：{err}"));
    }
    let path = dir.join("待补作者清单.tsv");
    match fs::write(&path, tsv.as_bytes()) {
        Ok(()) => CommandOutcome::ok(
            "export_need",
            format!("已导出 {count} 条待补项到 {}", path.display()),
        ),
        Err(err) => CommandOutcome::failed("export_need", format!("写入待补清单失败：{err}")),
    }
}

#[tauri::command]
pub fn export_metrics(state: State<'_, AppState>, out_dir: Option<String>) -> CommandOutcome {
    export_metrics_inner(&state.control, out_dir.as_deref())
}

/// 故障统计导出：把进程内故障队列写成 TSV，默认落在程序目录。
fn export_metrics_inner(control: &DownloadControl, out_dir: Option<&str>) -> CommandOutcome {
    let count = control.fault_count();
    if count == 0 {
        return CommandOutcome::failed("export_metrics", "尚无故障记录可导出（未执行）");
    }
    let dir = out_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| app_root().ok());
    let Some(dir) = dir else {
        return CommandOutcome::failed("export_metrics", "无法确定导出目录（未执行）");
    };
    if let Err(err) = fs::create_dir_all(&dir) {
        return CommandOutcome::failed("export_metrics", format!("导出目录创建失败：{err}"));
    }
    let path = dir.join("故障统计.tsv");
    match fs::write(&path, control.fault_tsv().as_bytes()) {
        Ok(()) => CommandOutcome::ok(
            "export_metrics",
            format!("已导出 {count} 条故障记录到 {}", path.display()),
        ),
        Err(err) => CommandOutcome::failed("export_metrics", format!("写入故障统计失败：{err}")),
    }
}

#[tauri::command]
pub fn restore_core(_state: State<'_, AppState>) -> CommandOutcome {
    restore_core_inner()
}

/// 纯逻辑内层：单一可执行架构不再有 Python 核心备份可回滚，此项不适用。
fn restore_core_inner() -> CommandOutcome {
    insufficient("restore_core", "单一可执行架构不再有 songgrab_core.py 备份可回滚，此项不适用")
}

#[tauri::command]
pub async fn open_error_log(app: AppHandle) -> CommandOutcome {
    let log = app_root().ok().map(|root| root.join("debug.log"));
    let target = log
        .clone()
        .filter(|path| path.is_file())
        .or_else(|| app_root().ok());
    let Some(target) = target else {
        return CommandOutcome::failed("open_error_log", "无法定位程序目录（未执行）");
    };
    let exists = target.is_file();
    let target_str = target.to_string_lossy().into_owned();
    match app.opener().open_path(target_str.clone(), None::<&str>) {
        Ok(()) => CommandOutcome::ok(
            "open_error_log",
            if exists {
                format!("已打开报错日志：{target_str}")
            } else {
                format!("日志文件不存在，已打开程序目录：{target_str}")
            },
        ),
        Err(err) => CommandOutcome::failed("open_error_log", format!("打开失败：{err}")),
    }
}

/// 仅把已校验的 B站普通视频页交给系统浏览器试听；不在内嵌窗口或额外进程里播放。
#[tauri::command]
pub async fn open_bili_preview(app: AppHandle, url: String) -> CommandOutcome {
    if !valid_bili_preview_url(&url) {
        return CommandOutcome::failed("open_bili_preview", "仅支持打开 B站视频页（未执行）");
    }
    let target = url.trim().to_owned();
    match app.opener().open_url(target.clone(), None::<&str>) {
        Ok(()) => CommandOutcome::ok("open_bili_preview", "已在浏览器中打开此版本"),
        Err(err) => CommandOutcome::failed("open_bili_preview", format!("浏览器打开失败：{err}")),
    }
}

// ---------------------------------------------------------------- 目录 / 歌单（dialog）

#[tauri::command]
pub async fn choose_out_dir(app: AppHandle) -> PathOutcome {
    // blocking_pick_folder 在 Android 目标下的 FileDialogBuilder 不存在（工单 S1-v3 17 个错之一）。
    // mobile 走明确不可用，不伪造目录；desktop 保持原阻塞选目录实现。
    #[cfg(mobile)]
    {
        let _ = app;
        return PathOutcome {
            ok: false,
            path: String::new(),
            message: "Android 端暂不支持目录选择（info-insufficient）".to_owned(),
        };
    }
    #[cfg(desktop)]
    {
    match app.dialog().file().blocking_pick_folder() {
        Some(folder) => match folder.into_path() {
            Ok(path) => PathOutcome {
                ok: true,
                path: path.to_string_lossy().into_owned(),
                message: "已选择保存目录".to_owned(),
            },
            Err(err) => PathOutcome {
                ok: false,
                path: String::new(),
                message: format!("无法取得所选目录路径：{err}"),
            },
        },
        None => PathOutcome {
            ok: false,
            path: String::new(),
            message: "未选择保存目录".to_owned(),
        },
    }
    }
}

/// 启动惰性对账：把保存目录里旧版每曲同名 `.json` 合并进《歌曲元数据记录.json》后清理。
#[tauri::command]
pub fn reconcile_metadata_record(
    state: State<'_, AppState>,
    out_dir: Option<String>,
) -> CommandOutcome {
    let Some(dir) = out_dir
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    else {
        return CommandOutcome::insufficient(
            "reconcile_metadata_record",
            "尚未选择保存目录，未对账",
        );
    };
    let path = PathBuf::from(&dir);
    if !path.is_dir() {
        return CommandOutcome::failed(
            "reconcile_metadata_record",
            format!("保存目录不存在：{dir}"),
        );
    }
    match state.store.reconcile_records(&path) {
        Ok((0, 0)) => CommandOutcome::ok("reconcile_metadata_record", "无需整理旧版歌曲记录"),
        Ok((merged, removed)) => CommandOutcome::ok(
            "reconcile_metadata_record",
            format!("已整理旧版歌曲记录：合并 {merged} 条，清理 {removed} 个旧文件"),
        ),
        Err(err) => CommandOutcome::failed(
            "reconcile_metadata_record",
            format!("整理旧版歌曲记录失败：{err}"),
        ),
    }
}

#[tauri::command]
pub async fn open_out_dir(app: AppHandle, out_dir: Option<String>) -> CommandOutcome {
    let Some(dir) = out_dir.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) else {
        return CommandOutcome::failed("open_out_dir", "尚未选择保存目录，未打开");
    };
    let path = PathBuf::from(&dir);
    if !path.is_dir() {
        return CommandOutcome::failed("open_out_dir", format!("保存目录不存在：{dir}"));
    }
    match app.opener().open_path(dir.clone(), None::<&str>) {
        Ok(()) => CommandOutcome::ok("open_out_dir", format!("已打开保存目录：{dir}")),
        Err(err) => CommandOutcome::failed("open_out_dir", format!("打开保存目录失败：{err}")),
    }
}

#[tauri::command]
pub async fn import_song_list(app: AppHandle) -> SongListOutcome {
    let picked = app
        .dialog()
        .file()
        .add_filter("歌单文本", &["txt", "list", "m3u", "m3u8"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return SongListOutcome {
            ok: false,
            path: String::new(),
            text: String::new(),
            message: "未选择歌单文件".to_owned(),
        };
    };
    let path = match file.into_path() {
        Ok(p) => p,
        Err(err) => {
            return SongListOutcome {
                ok: false,
                path: String::new(),
                text: String::new(),
                message: format!("无法取得文件路径：{err}"),
            }
        }
    };
    let path_str = path.to_string_lossy().into_owned();
    match read_text_file(&path) {
        Ok(text) => SongListOutcome {
            ok: true,
            path: path_str,
            text,
            message: "已导入歌单".to_owned(),
        },
        Err(err) => SongListOutcome {
            ok: false,
            path: path_str,
            text: String::new(),
            message: format!("读取歌单失败：{err}"),
        },
    }
}

// ---------------------------------------------------------------- 下载控制（进程内按首级）

#[tauri::command]
pub async fn retry_failed(
    state: State<'_, AppState>,
    out_dir: Option<String>,
    options: Option<DownloadOptions>,
) -> Result<DownloadResultDto, String> {
    let songs = state.control.take_failed();
    if songs.is_empty() {
        return Err("暂无失败项可重试".to_owned());
    }
    download_with_options(&state, songs, out_dir, options, Vec::new()).await
}

#[tauri::command]
pub fn stop_download(state: State<'_, AppState>) -> CommandOutcome {
    stop_download_inner(&state.control)
}

fn stop_download_inner(control: &DownloadControl) -> CommandOutcome {
    control.cancel();
    control.record_fault("", "用户停止下载");
    CommandOutcome::ok("stop_download", "已请求停止：当前曲目完成后不再下载后续曲目")
}

#[tauri::command]
pub fn pause_download(state: State<'_, AppState>) -> CommandOutcome {
    pause_download_inner(&state.control)
}

fn pause_download_inner(control: &DownloadControl) -> CommandOutcome {
    if control.is_paused() {
        control.resume();
        CommandOutcome::ok("pause_download", "已继续下载")
    } else {
        control.pause();
        control.record_fault("", "用户暂停下载");
        CommandOutcome::ok("pause_download", "已请求暂停：当前曲目完成后暂停，再点继续")
    }
}

// ---------------------------------------------------------------- 试搜 / 下载（经 State 接 L4 / L2）

/// 把一行「歌名+作者」解析成查询：优先取拆分出的带作者那一项，否则整行当歌名。
pub(crate) fn parse_song_line(line: &str) -> (String, Option<String>) {
    let choices = split_author_choices(line);
    if let Some((song, artist)) = choices
        .iter()
        .find(|(s, a)| !s.trim().is_empty() && !a.trim().is_empty())
    {
        return (song.trim().to_owned(), Some(artist.trim().to_owned()));
    }
    (line.trim().to_owned(), None)
}

/// 试搜纯逻辑：用给定 SourceResolver 逐首搜索并走 L3 选歌，不伪造成功。
pub(crate) fn trial_with<R: SourceResolver>(resolver: &R, raw_songs: Vec<String>) -> TrialResultDto {
    let clean = sanitize_songs(&raw_songs, MAX_SONGS, SONG_CHARS);
    let total = clean.len();
    let mut items: Vec<TrialItemDto> = Vec::with_capacity(total);
    let mut success = 0usize;
    let mut pending = 0usize;
    let mut failed = 0usize;
    for input in &clean {
        let (name, artist) = parse_song_line(input);
        let query = SongQuery::new(&name, artist.as_deref());
        match resolver.resolve(&query) {
            Ok(candidates) => {
                let count = candidates.len();
                match select_song(&candidates, &name, artist.as_deref(), None, None) {
                    Some((chosen, via)) => {
                        let chosen = chosen.clone();
                        let (state, note) = match via {
                            SelectVia::Pick => (
                                "success",
                                format!("候选 {count} 个，经 L3 判据选中"),
                            ),
                            SelectVia::HandwrittenArtist => (
                                "success",
                                format!("候选 {count} 个，按手写作者命中"),
                            ),
                            SelectVia::Fallback => (
                                "pending",
                                format!("候选 {count} 个，判据未选出，按首候选兜底待确认"),
                            ),
                        };
                        if state == "success" {
                            success += 1;
                        } else {
                            pending += 1;
                        }
                        items.push(TrialItemDto {
                            input: input.clone(),
                            candidates,
                            chosen: Some(chosen),
                            via_pick: via == SelectVia::Pick,
                            state: state.to_owned(),
                            note,
                        });
                    }
                    None => {
                        failed += 1;
                        items.push(TrialItemDto {
                            input: input.clone(),
                            candidates,
                            chosen: None,
                            via_pick: false,
                            state: "failed".to_owned(),
                            note: "无可用候选".to_owned(),
                        });
                    }
                }
            }
            Err(err) => {
                failed += 1;
                items.push(TrialItemDto {
                    input: input.clone(),
                    candidates: Vec::new(),
                    chosen: None,
                    via_pick: false,
                    state: "failed".to_owned(),
                    note: format!("搜索失败：{}", err.code().label()),
                });
            }
        }
    }
    TrialResultDto {
        ok: total > 0 && failed == 0,
        total,
        success,
        pending,
        failed,
        items,
        message: format!("试搜完成：共 {total} 首，成功 {success}，待确认 {pending}，失败 {failed}"),
    }
}

#[tauri::command]
pub fn trial(state: State<'_, AppState>, songs: Vec<String>) -> TrialResultDto {
    let out = trial_with(&state.resolver, songs);
    state.remember_trial(&out);
    out
}

/// 音源勾选：默认 B站 / 网易都开，其余 5 源默认关；camelCase 对齐前端 options。
/// `extra` 用 flatten 接收前端平铺的 `<音源键>: bool`（如 qq / kugou），
/// 不认识的键不参与 `enabled()`，不伪造能力。
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SourceOptions {
    pub bili: bool,
    pub netease: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, bool>,
}

impl Default for SourceOptions {
    fn default() -> Self {
        Self { bili: true, netease: true, extra: BTreeMap::new() }
    }
}

impl SourceOptions {
    /// 按 L0 目录固定顺序返回勾选的音源键。
    pub fn enabled(&self) -> Vec<&'static str> {
        crate::l0::source_catalog::SOURCES
            .iter()
            .map(|info| info.key)
            .filter(|key| self.is_enabled(key))
            .collect()
    }

    pub fn is_enabled(&self, key: &str) -> bool {
        match key {
            "bilibili" => self.bili,
            "netease" => self.netease,
            other if crate::l0::source_catalog::SIDECAR_SEARCH_SOURCES.contains(&other) => {
                *self.extra.get(other).unwrap_or(&false)
            }
            _ => false,
        }
    }
}

/// 多源并列试搜纯逻辑：B站经 L3 判据排序取前 4，其余音源直接前 4（不经判据）。
/// `sources` 按 L0 目录顺序传入；未勾任何源时每首 failed「未勾选任何音源」，不伪造成功。
/// 单个音源失败只记 note，不影响其他音源候选。
pub(crate) fn trial_multi_with(
    sources: &[(&'static str, &dyn SourceResolver)],
    raw_songs: Vec<String>,
) -> TrialResultDto {
    let clean = sanitize_songs(&raw_songs, MAX_SONGS, SONG_CHARS);
    let total = clean.len();
    let mut items: Vec<TrialItemDto> = Vec::with_capacity(total);
    let mut success = 0usize;
    let mut pending = 0usize;
    let mut failed = 0usize;
    for input in &clean {
        let (name, artist) = parse_song_line(input);
        let query = SongQuery::new(&name, artist.as_deref());

        let mut candidates: Vec<SongDto> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let mut bili_chosen: Option<SongDto> = None;
        let mut bili_via_pick = false;
        let mut bili_state: Option<&'static str> = None;
        let mut first_other: Option<SongDto> = None;

        for (key, resolver) in sources {
            let display = crate::l0::source_catalog::label(key);
            match resolver.resolve(&query) {
                Ok(cands) => {
                    let count = cands.len();
                    if *key == "bilibili" {
                        match select_song(&cands, &name, artist.as_deref(), None, None) {
                            Some((chosen, via)) => {
                                let chosen = chosen.clone();
                                let (state, note) = match via {
                                    SelectVia::Pick => ("success", format!("候选 {count} 个，经 L3 判据选中")),
                                    SelectVia::HandwrittenArtist => ("success", format!("候选 {count} 个，按手写作者命中")),
                                    SelectVia::Fallback => ("pending", format!("候选 {count} 个，判据未选出，按首候选兜底待确认")),
                                };
                                candidates.extend(pick_display(&cands, Some(&chosen), &name, artist.as_deref(), 4));
                                bili_via_pick = via == SelectVia::Pick;
                                bili_state = Some(state);
                                bili_chosen = Some(chosen);
                                notes.push(note);
                            }
                            None => notes.push("B站无可用候选".to_owned()),
                        }
                    } else {
                        let take4: Vec<SongDto> = cands.into_iter().take(4).collect();
                        if first_other.is_none() {
                            first_other = take4.first().cloned();
                        }
                        notes.push(format!("{display}候选 {count} 个"));
                        candidates.extend(take4);
                    }
                }
                Err(err) => notes.push(format!("{display}搜索失败：{}", err.code().label())),
            }
        }

        // chosen 优先 B站经 L3 判据选中项；否则按音源顺序取第一个非空候选的首项，
        // 状态一律 pending（未经 L3 判据），不把「列得出名字」当成「已选中」。
        let (chosen, via_pick, state, note) = if let Some(chosen) = bili_chosen {
            let state = bili_state.unwrap_or("pending").to_owned();
            (Some(chosen), bili_via_pick, state, notes.join("；"))
        } else if let Some(chosen) = first_other {
            notes.push("按首个非空音源的首项待确认".to_owned());
            (Some(chosen), false, "pending".to_owned(), notes.join("；"))
        } else {
            let note = if sources.is_empty() || notes.is_empty() {
                "未勾选任何音源".to_owned()
            } else {
                notes.join("；")
            };
            (None, false, "failed".to_owned(), note)
        };

        match state.as_str() {
            "success" => success += 1,
            "pending" => pending += 1,
            _ => failed += 1,
        }
        items.push(TrialItemDto {
            input: input.clone(),
            candidates,
            chosen,
            via_pick,
            state,
            note,
        });
    }
    TrialResultDto {
        ok: total > 0 && failed == 0,
        total,
        success,
        pending,
        failed,
        items,
        message: format!("试搜完成：共 {total} 首，成功 {success}，待确认 {pending}，失败 {failed}"),
    }
}

/// 兼容包装：旧双源测试保持原签名，内部委托多源纯逻辑。
#[cfg(test)]
pub(crate) fn trial_dual_with(
    bili: Option<&dyn SourceResolver>,
    netease: Option<&dyn SourceResolver>,
    raw_songs: Vec<String>,
) -> TrialResultDto {
    let mut sources: Vec<(&'static str, &dyn SourceResolver)> = Vec::new();
    if let Some(r) = bili { sources.push(("bilibili", r)); }
    if let Some(r) = netease { sources.push(("netease", r)); }
    trial_multi_with(&sources, raw_songs)
}

/// 多源试搜命令：按音源勾选从 L4 SourceRouter 取对应 resolver 注进纯逻辑，
/// 不喂错 cookie；未装配/未知源跳过，不伪造候选。
#[tauri::command]
pub fn trial_dual(
    state: State<'_, AppState>,
    songs: Vec<String>,
    options: Option<SourceOptions>,
) -> TrialResultDto {
    let opts = options.unwrap_or_default();
    let sources: Vec<(&'static str, &dyn SourceResolver)> = opts
        .enabled()
        .iter()
        .filter_map(|key| state.resolver_for(key).map(|r| (*key, r)))
        .collect();
    let out = trial_multi_with(&sources, songs);
    state.remember_trial(&out);
    out
}

/// 下载选项：来自设置区控件；None 时保持既有默认口径。
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DownloadOptions {
    #[serde(rename = "fmt")]
    pub format: Option<String>,
    pub kbps: Option<String>,
    /// B站音质档位（前端码率区），透传给 B站直链解析层按音轨 id 挑流。
    pub bili_quality: Option<String>,
    /// 网易云音质档位，透传给纯 Rust 网易取链的 quality 参数。
    pub netease_quality: Option<String>,
    /// 其余 5 个 sidecar 音源的请求档位（空为 auto，由 sidecar 阶梯回退）。
    pub sidecar_quality: Option<String>,
    #[serde(rename = "durMin")]
    pub min_duration: Option<f64>,
    #[serde(rename = "durMax")]
    pub max_duration: Option<f64>,
    pub bili_music: bool,
    /// 音源勾选：默认两个都开；未勾选的音源不参与自动搜索。
    pub sources: SourceOptions,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            format: None,
            kbps: None,
            bili_quality: None,
            netease_quality: None,
            sidecar_quality: None,
            min_duration: None,
            max_duration: None,
            bili_music: true,
            sources: SourceOptions::default(),
        }
    }
}

impl DownloadOptions {
    /// 下载前目标文件名用的预判扩展名：按所选音源的音质键预判，不读展示串。
    /// 口径收口：最终扩展名唯一由 UreqDownloader::finalize 嗅探实际落盘内容决定
    /// （fMP4 含 dfLa 提取为 flac，其余按文件头校正）；本函数只作下载前临时名预判，
    /// 预判与嗅探不一致时以 finalize 为准，不回改已落盘文件。
    pub(crate) fn format_ext(&self) -> String {
        if self.sources.bili {
            return match self.bili_quality.as_deref() {
                Some("hires") => "flac",
                _ => "m4a",
            }
            .to_owned();
        }
        if self.sources.netease {
            return match self.netease_quality.as_deref() {
                Some("master") => "wav",
                Some("spatial" | "atmos" | "hires" | "lossless") => "flac",
                _ => "mp3",
            }
            .to_owned();
        }
        // 其余 sidecar 源：档位表是查表推导值，预判统一 m4a，最终扩展名仍由
        // UreqDownloader::finalize 按实际落盘内容嗅探决定，不在此伪造。
        "m4a".to_owned()
    }

    /// 时长下限：0 或 None 表示不限（沿用默认 50 秒）。
    pub(crate) fn duration_min(&self) -> Option<f64> {
        self.min_duration.filter(|v| *v > 0.0)
    }

    /// 时长上限：0 或 None 表示不限（沿用默认 720 秒）。
    pub(crate) fn duration_max(&self) -> Option<f64> {
        self.max_duration.filter(|v| *v > 0.0)
    }
}

/// 用户在候选里点选的指定下载项：input 对齐原始行，song 为点选的确切候选。
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PickedSong {
    pub input: String,
    pub song: SongDto,
}

/// 下载纯逻辑：逐首走 GrabFlow（L4），把结果/错误映射成 L0 DTO；不吞错误、不伪造成功。
pub(crate) fn download_songs_with<F>(
    run_one: F,
    raw_songs: Vec<String>,
    out_dir: Option<String>,
) -> DownloadResultDto
where
    F: FnMut(&SongQuery, &PathBuf, &DownloadOptions) -> Result<GrabOutcome, AppError>,
{
    download_songs_with_options(run_one, raw_songs, out_dir, &DownloadOptions::default())
}

/// 带设置选项的下载纯逻辑；保存目录为空时直接判失败，不落进程当前目录。
pub(crate) fn download_songs_with_options<F>(
    mut run_one: F,
    raw_songs: Vec<String>,
    out_dir: Option<String>,
    opts: &DownloadOptions,
) -> DownloadResultDto
where
    F: FnMut(&SongQuery, &PathBuf, &DownloadOptions) -> Result<GrabOutcome, AppError>,
{
    download_songs_with_picks(|q, d, o, _p| run_one(q, d, o), raw_songs, out_dir, opts, &[])
}

/// 带点选候选的下载纯逻辑：run_one 第 4 参为该行点选的确切候选（未点选为 None）。
pub(crate) fn download_songs_with_picks<F>(
    run_one: F,
    raw_songs: Vec<String>,
    out_dir: Option<String>,
    opts: &DownloadOptions,
    picks: &[PickedSong],
) -> DownloadResultDto
where
    F: FnMut(&SongQuery, &PathBuf, &DownloadOptions, Option<&SongDto>) -> Result<GrabOutcome, AppError>,
{
    download_songs_with_control(run_one, raw_songs, out_dir, opts, picks, None)
}

/// 带进程内暂停/取消与故障记录的下载纯逻辑。
pub(crate) fn download_songs_with_control<F>(
    mut run_one: F,
    raw_songs: Vec<String>,
    out_dir: Option<String>,
    opts: &DownloadOptions,
    picks: &[PickedSong],
    control: Option<&DownloadControl>,
) -> DownloadResultDto
where
    F: FnMut(&SongQuery, &PathBuf, &DownloadOptions, Option<&SongDto>) -> Result<GrabOutcome, AppError>,
{
    let clean = sanitize_songs(&raw_songs, MAX_SONGS, SONG_CHARS);
    let total = clean.len();
    let dir_input = out_dir
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let mut items: Vec<DownloadItemDto> = Vec::with_capacity(total);
    if dir_input.is_none() {
        for input in &clean {
            items.push(DownloadItemDto {
                input: input.clone(),
                ok: false,
                song: None,
                path: String::new(),
                state: "failed".to_owned(),
                notes: Vec::new(),
                error: "保存目录为空，未执行".to_owned(),
            });
        }
        return DownloadResultDto {
            ok: false,
            total,
            success: 0,
            failed: total,
            items,
            message: "保存目录为空，未执行".to_owned(),
        };
    }
    let dir = PathBuf::from(dir_input.unwrap_or_default());
    let dir_ready = std::fs::create_dir_all(&dir);
    let mut success = 0usize;
    let mut failed = 0usize;
    let ext = opts.format_ext();
    for input in &clean {
        if let Some(ctl) = control {
            if !ctl.wait_if_paused() {
                ctl.record_fault(input, "用户停止下载，未开始");
                break;
            }
        }
        if let Err(err) = &dir_ready {
            failed += 1;
            items.push(DownloadItemDto {
                input: input.clone(),
                ok: false,
                song: None,
                path: String::new(),
                state: "failed".to_owned(),
                notes: Vec::new(),
                error: format!("保存目录创建失败：{err}"),
            });
            continue;
        }
        let (name, artist) = parse_song_line(input);
        let query = SongQuery::new(&name, artist.as_deref());
        let fname = format!("{}.{}", render_name(&name, artist.as_deref()), ext);
        let dest = dir.join(fname);
        let picked = picks.iter().find(|p| p.input == *input).map(|p| &p.song);
        match run_one(&query, &dest, opts, picked) {
            Ok(outcome) => {
                let state = format!("{:?}", outcome.state);
                let ok = outcome.state == GrabState::Idle;
                if ok {
                    success += 1;
                } else {
                    failed += 1;
                }
                let error_text = if ok {
                    String::new()
                } else if outcome.notes.is_empty() {
                    format!("未完成：{state}")
                } else {
                    outcome.notes.join("；")
                };
                if !ok {
                    if let Some(ctl) = control {
                        ctl.record_fault(input, &error_text);
                        ctl.record_failed(input);
                    }
                }
                items.push(DownloadItemDto {
                    input: input.clone(),
                    ok,
                    song: Some(outcome.song),
                    path: outcome.path.to_string_lossy().into_owned(),
                    state,
                    notes: outcome.notes,
                    error: error_text,
                });
            }
            Err(err) => {
                failed += 1;
                if let Some(ctl) = control {
                    let reason = err.to_string();
                    ctl.record_fault(input, &reason);
                    ctl.record_failed(input);
                }
                items.push(DownloadItemDto {
                    input: input.clone(),
                    ok: false,
                    song: None,
                    path: String::new(),
                    state: "failed".to_owned(),
                    notes: Vec::new(),
                    error: err.to_string(),
                });
            }
        }
    }
    let mut message = format!("下载完成：共 {total} 首，成功 {success}，失败 {failed}");
    if let Some(kbps) = opts.kbps.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != "0") {
        message.push_str(&format!("；码率设置 {kbps}k 仅接收，边车档位映射未接线"));
    }
    if !opts.bili_music {
        message.push_str("；曲库作者优先=关：作者来源切换未接线");
    }
    DownloadResultDto {
        ok: total > 0 && failed == 0,
        total,
        success,
        failed,
        items,
        message,
    }
}

#[tauri::command]
pub async fn start_download(
    state: State<'_, AppState>,
    songs: Vec<String>,
    out_dir: Option<String>,
    options: Option<DownloadOptions>,
    picks: Option<Vec<PickedSong>>,
) -> Result<DownloadResultDto, String> {
    download_with_options(&state, songs, out_dir, options, picks.unwrap_or_default()).await
}

async fn download_with_options(
    state: &AppState,
    songs: Vec<String>,
    out_dir: Option<String>,
    options: Option<DownloadOptions>,
    picks: Vec<PickedSong>,
) -> Result<DownloadResultDto, String> {
    let opts = options.unwrap_or_default();
    let sources = opts.sources.enabled();
    let flow = state.grab_flow();
    let control = state.control.clone();
    control.reset();
    Ok(download_songs_with_control(
        |query, dest, opt, picked| {
            let make_req = |quality: Option<String>| GrabRequest {
                query: query.clone(),
                dest: dest.clone(),
                quality,
                min_duration: opt.duration_min(),
                max_duration: opt.duration_max(),
            };
            // 用户在候选里点选了确切项：按 id 命名空间反解音源，选对应档位后直接下那首。
            if let Some(song) = picked {
                let quality = match crate::l0::source_catalog::route_of(&song.id) {
                    "netease" => opt.netease_quality.clone(),
                    "bilibili" => opt.bili_quality.clone(),
                    _ => opt.sidecar_quality.clone(),
                };
                return flow.run_with_song(song.clone(), &make_req(quality));
            }
            // 未点选：按 L0 目录顺序逐个音源尝试，成功即返回，失败继续下一源兜底。
            if sources.is_empty() {
                return Err(AppError::new(ErrorCode::NotFound, "未勾选任何音源".to_owned()));
            }
            let mut last_err: Option<AppError> = None;
            for key in &sources {
                let out = if *key == "bilibili" {
                    flow.run(&make_req(opt.bili_quality.clone()))
                } else {
                    let quality = if *key == "netease" {
                        opt.netease_quality.clone()
                    } else {
                        opt.sidecar_quality.clone()
                    };
                    let Some(resolver) = state.resolver_for(key) else {
                        last_err = Some(AppError::new(
                            ErrorCode::NotFound,
                            format!("{}未装配", crate::l0::source_catalog::label(key)),
                        ));
                        continue;
                    };
                    match resolver.resolve(query) {
                        Ok(cands) => match cands.into_iter().next() {
                            Some(song) => flow.run_with_song(song, &make_req(quality)),
                            None => Err(AppError::new(
                                ErrorCode::NotFound,
                                format!("{}无可用候选", crate::l0::source_catalog::label(key)),
                            )),
                        },
                        Err(err) => Err(err),
                    }
                };
                match out {
                    Ok(outcome) if outcome.state == GrabState::Idle => return Ok(outcome),
                    Ok(outcome) => {
                        last_err = Some(AppError::new(
                            ErrorCode::Other,
                            format!("{}下载未完成：{:?}", crate::l0::source_catalog::label(key), outcome.state),
                        ));
                    }
                    Err(err) => last_err = Some(err),
                }
            }
            Err(last_err.unwrap_or_else(|| {
                AppError::new(ErrorCode::NotFound, "所有勾选音源均无可用结果".to_owned())
            }))
        },
        songs,
        out_dir,
        &opts,
        &picks,
        Some(&control),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::dto::SongDto;
    use crate::l2::traits::SourceResolver;

    struct FakeResolver {
        result: Result<Vec<SongDto>, AppError>,
    }

    impl SourceResolver for FakeResolver {
        fn resolve(&self, _q: &SongQuery) -> Result<Vec<SongDto>, AppError> {
            self.result.clone()
        }
    }

    fn song(name: &str, artist: &str, id: &str) -> SongDto {
        SongDto {
            id: id.to_owned(),
            name: name.to_owned(),
            artist: artist.to_owned(),
            ..Default::default()
        }
    }

    fn song_on(name: &str, artist: &str, id: &str, platform: &str) -> SongDto {
        let mut s = song(name, artist, id);
        s.source = Some(crate::l0::dto::SourceDto {
            platform: platform.to_owned(),
            canonical_url: String::new(),
            source_id: id.to_owned(),
            fetched_at: String::new(),
        });
        s
    }

    #[test]
    fn version_and_ping_are_stable() {
        assert_eq!(songgrab_version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(ping(), "pong");
    }

    #[test]
    fn theme_rejects_bad_value() {
        assert!(set_theme("light".to_owned()).is_ok());
        assert!(set_theme("blue".to_owned()).is_err());
    }

    #[test]
    fn update_url_rejects_bad_value() {
        assert!(set_update_url("https://x/y".to_owned()).is_ok());
        assert!(set_update_url("x/y".to_owned()).is_err());
    }

    #[test]
    fn set_words_reports_clean_count() {
        let out = set_words(vec!["原唱".to_owned(), " 原唱 ".to_owned(), "".to_owned(), "官方".to_owned()]);
        assert!(out.ok);
        assert_eq!(out.message, "词条参数已校验：2 条有效（去空/去重/限长）");
        assert!(set_words(Vec::new()).ok, "允许无预设词条");
    }

    #[test]
    fn sidecar_quality_option_keeps_format_and_bitrate() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"value":"high","label":"高品质 320k","format":"MP3","bitrate":320}"#,
        )
        .expect("json");
        let opt = sidecar_quality_option(&v).expect("option");
        assert_eq!(opt.value, "high");
        assert_eq!(opt.label, "高品质 320k");
        assert_eq!(opt.format.as_deref(), Some("mp3"));
        assert_eq!(opt.bitrate, Some(320));

        let no_bitrate: serde_json::Value =
            serde_json::from_str(r#"{"value":"lossless","label":"无损音质","format":"flac"}"#)
                .expect("json");
        let opt = sidecar_quality_option(&no_bitrate).expect("option");
        assert_eq!(opt.format.as_deref(), Some("flac"));
        assert_eq!(opt.bitrate, None);
    }

    #[test]
    fn set_cookie_enabled_reports_both_branches() {
        assert!(set_cookie_enabled(true).message.contains("启用"));
        assert!(set_cookie_enabled(false).message.contains("停用"));
    }

    #[test]
    fn import_cookie_text_writes_bili_cookie_without_leaking_value() {
        let dir = std::env::temp_dir().join(format!("sg_cookie_text_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let out = import_cookie_text_into(&dir, "SESSDATA=secret123\nbili_jct=csrf456\n");
        assert!(out.ok);
        assert!(out.message.contains("2 条"));
        assert!(out.message.contains("含 SESSDATA"));
        assert!(!out.message.contains("secret123") && !out.message.contains("csrf456"), "返回值不得回显凭据值");
        let saved = std::fs::read_to_string(dir.join("cookies.txt")).expect("cookies.txt");
        assert!(saved.contains("SESSDATA\tsecret123"));
        assert!(!dir.join("netease_cookie.txt").exists(), "不得混写网易 Cookie");
        let bad = import_cookie_text_into(&dir, "   ");
        assert!(!bad.ok);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_cookie_files_removes_only_whitelisted_account_files() {
        let dir = std::env::temp_dir().join(format!("sg_clear_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("cookies.txt"), b"SESSDATA=secret").expect("cookies");
        std::fs::write(dir.join("netease_cookie.txt"), b"MUSIC_U=secret").expect("netease");
        std::fs::write(dir.join("source_cookies.json"), b"{}").expect("source");
        std::fs::write(dir.join("音乐库.json"), b"{}").expect("library");
        let (removed, errors) = clear_cookie_files(&dir);
        assert_eq!(removed, 3);
        assert!(errors.is_empty());
        assert!(!dir.join("cookies.txt").exists());
        assert!(!dir.join("netease_cookie.txt").exists());
        assert!(!dir.join("source_cookies.json").exists());
        assert!(dir.join("音乐库.json").exists(), "不得删除用户音乐库等非账号文件");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_song_line_uses_explicit_artist_choice() {
        assert_eq!(
            parse_song_line("星河万里+ROM邢锐"),
            ("星河万里".to_owned(), Some("ROM邢锐".to_owned()))
        );
        assert_eq!(parse_song_line("星河万里"), ("星河万里".to_owned(), None));
    }

    #[test]
    fn trial_wires_resolver_and_reports_real_counts() {
        let resolver = FakeResolver {
            result: Ok(vec![
                song("星河万里", "初漫时光", "1"),
                song("星河万里 ROM邢锐 官方完整版", "ROM邢锐", "2"),
            ]),
        };
        let out = trial_with(&resolver, vec!["星河万里+ROM邢锐".to_owned()]);
        assert_eq!(out.total, 1);
        assert_eq!(out.success, 1);
        assert_eq!(out.pending, 0);
        assert_eq!(out.failed, 0);
        assert_eq!(out.items[0].chosen.as_ref().map(|s| s.id.as_str()), Some("2"));
        assert!(out.ok);
    }

    #[test]
    fn trial_records_resolver_error_without_faking_success() {
        let resolver = FakeResolver {
            result: Err(AppError::sidecar(3, "network")),
        };
        let out = trial_with(&resolver, vec!["星河万里".to_owned()]);
        assert!(!out.ok);
        assert_eq!(out.failed, 1);
        assert!(out.items[0].note.contains("搜索失败"));
        assert!(out.items[0].chosen.is_none());
    }

    #[test]
    fn download_maps_flow_error_to_item() {
        let out_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        let out = download_songs_with(
            |_q, _dest, _opt| Err(AppError::process(7, "download fail")),
            vec!["星河万里".to_owned()],
            out_dir,
        );
        assert!(!out.ok);
        assert_eq!(out.failed, 1);
        assert!(out.items[0].error.contains("exit 7"));
    }

    #[test]
    fn download_success_maps_outcome() {
        let out_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        let out = download_songs_with(
            |_q, dest, _opt| {
                Ok(GrabOutcome {
                    song: song("星河万里", "ROM邢锐", "2"),
                    path: dest.clone(),
                    metadata: None,
                    state: GrabState::Idle,
                    notes: vec!["note".to_owned()],
                })
            },
            vec!["星河万里+ROM邢锐".to_owned()],
            out_dir,
        );
        assert!(out.ok);
        assert_eq!(out.success, 1);
        assert!(out.items[0].path.ends_with(".m4a"));
    }

    #[test]
    fn trial_empty_input_is_not_ok() {
        let resolver = FakeResolver { result: Ok(vec![]) };
        let out = trial_with(&resolver, vec![]);
        assert!(!out.ok, "空输入不应判成功");
        assert_eq!(out.total, 0);
    }

    #[test]
    fn trial_dual_merges_bili_and_netease_with_source_tag() {
        let bili = FakeResolver {
            result: Ok(vec![song_on("星河万里", "ROM邢锐", "BV1", "bilibili")]),
        };
        let netease = FakeResolver {
            result: Ok(vec![song_on("星河万里", "初漫时光", "99", "netease")]),
        };
        let out = trial_dual_with(Some(&bili), Some(&netease), vec!["星河万里".to_owned()]);
        assert_eq!(out.items[0].candidates.len(), 2, "两源结果应并列合并");
        let platforms: Vec<&str> = out.items[0]
            .candidates
            .iter()
            .map(|s| s.source.as_ref().map(|x| x.platform.as_str()).unwrap_or("?"))
            .collect();
        assert!(platforms.contains(&"bilibili"), "应有 B站候选");
        assert!(platforms.contains(&"netease"), "应有网易候选");
    }

    #[test]
    fn trial_dual_disabled_source_is_not_queried() {
        let netease = FakeResolver {
            result: Ok(vec![song_on("星河万里", "初漫时光", "99", "netease")]),
        };
        // 只开网易：B站传 None，不应凭空造出 B站候选。
        let out = trial_dual_with(None, Some(&netease), vec!["星河万里".to_owned()]);
        assert_eq!(out.items[0].candidates.len(), 1);
        assert_eq!(
            out.items[0].candidates[0].source.as_ref().map(|x| x.platform.as_str()),
            Some("netease")
        );
    }

    #[test]
    fn trial_dual_no_source_selected_is_failed() {
        let out = trial_dual_with(None, None, vec!["星河万里".to_owned()]);
        assert!(!out.ok);
        assert_eq!(out.failed, 1);
        assert!(out.items[0].note.contains("未勾选任何音源"));
    }

    #[test]
    fn download_picks_override_auto_search() {
        let out_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        let picked = PickedSong {
            input: "星河万里".to_owned(),
            song: song("星河万里", "ROM邢锐", "BV1"),
        };
        let out = download_songs_with_picks(
            |_q, dest, _opt, picked| {
                assert!(picked.is_some(), "点选行应把确切候选传给 run_one");
                assert_eq!(picked.unwrap().id, "BV1");
                Ok(GrabOutcome {
                    song: song("星河万里", "ROM邢锐", "BV1"),
                    path: dest.clone(),
                    metadata: None,
                    state: GrabState::Idle,
                    notes: Vec::new(),
                })
            },
            vec!["星河万里".to_owned()],
            out_dir,
            &DownloadOptions::default(),
            &[picked],
        );
        assert!(out.ok);
        assert_eq!(out.success, 1);
        assert_eq!(out.items[0].song.as_ref().map(|s| s.id.as_str()), Some("BV1"));
    }

    #[test]
    fn download_picks_absent_leaves_auto_path() {
        let out_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        let out = download_songs_with_picks(
            |_q, dest, _opt, picked| {
                assert!(picked.is_none(), "未点选行应走自动路径");
                Ok(GrabOutcome {
                    song: song("星河万里", "ROM邢锐", "2"),
                    path: dest.clone(),
                    metadata: None,
                    state: GrabState::Idle,
                    notes: Vec::new(),
                })
            },
            vec!["星河万里".to_owned()],
            out_dir,
            &DownloadOptions::default(),
            &[],
        );
        assert!(out.ok);
    }

    #[test]
    fn download_empty_out_dir_is_blocked_without_running() {
        let out = download_songs_with(
            |_q, _d, _o| panic!("保存目录为空时不应调用下载"),
            vec!["星河万里".to_owned()],
            None,
        );
        assert!(!out.ok);
        assert_eq!(out.failed, 1);
        assert!(out.items[0].error.contains("保存目录为空"));
        assert!(!out.items[0].error.is_empty());
    }

    #[test]
    fn download_settings_reach_flow_and_dest_extension() {
        let out_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        let opts = DownloadOptions {
            format: Some("mp3".to_owned()),
            kbps: Some("128".to_owned()),
            bili_quality: Some("high".to_owned()),
            netease_quality: Some("lossless".to_owned()),
            min_duration: Some(100.0),
            max_duration: Some(600.0),
            bili_music: false,
            sources: SourceOptions::default(),
            sidecar_quality: None,
        };
        let out = download_songs_with_options(
            |_q, dest, o| {
                assert!(dest.to_string_lossy().ends_with(".m4a"), "去 ffmpeg 后 mp3 降级为 m4a 直出");
                assert_eq!(o.duration_min(), Some(100.0));
                assert_eq!(o.duration_max(), Some(600.0));
                assert_eq!(o.bili_quality.as_deref(), Some("high"));
                assert_eq!(o.netease_quality.as_deref(), Some("lossless"));
                Ok(GrabOutcome {
                    song: song("星河万里", "ROM邢锐", "2"),
                    path: dest.clone(),
                    metadata: None,
                    state: GrabState::Idle,
                    notes: Vec::new(),
                })
            },
            vec!["星河万里+ROM邢锐".to_owned()],
            out_dir,
            &opts,
        );
        assert!(out.ok);
        assert!(out.items[0].path.ends_with(".m4a"), "去 ffmpeg 后 mp3 降级为 m4a 直出");
        assert!(out.message.contains("码率设置 128k"));
        assert!(out.message.contains("曲库作者优先=关"));
    }

    #[test]
    fn download_options_deserialize_frontend_payload() {
        let opts: DownloadOptions = serde_json::from_str(
            r#"{"biliQuality":"hires","neteaseQuality":"lossless","durMin":100,"durMax":600,"biliMusic":false}"#,
        )
        .expect("前端载荷应可反序列化");
        assert_eq!(opts.format_ext(), "flac", "B站 hi-res 预判 flac");
        assert_eq!(opts.bili_quality.as_deref(), Some("hires"));
        assert_eq!(opts.netease_quality.as_deref(), Some("lossless"));
        assert_eq!(opts.duration_min(), Some(100.0));
        assert_eq!(opts.duration_max(), Some(600.0));
        assert!(!opts.bili_music);
    }

    #[test]
    fn download_options_keep_legacy_fmt_kbps_payload() {
        let opts: DownloadOptions = serde_json::from_str(
            r#"{"fmt":"mp3","kbps":"128","durMin":100,"durMax":600,"biliMusic":false}"#,
        )
        .expect("旧载荷仍应可反序列化");
        assert_eq!(opts.format_ext(), "m4a", "旧载荷仅 fmt/kbps：默认源按 m4a 预判");
        assert_eq!(opts.kbps.as_deref(), Some("128"));
        assert_eq!(opts.bili_quality, None);
        assert_eq!(opts.netease_quality, None);
    }

    #[test]
    fn format_ext_prejudges_by_source_quality_keys() {
        let only = |bili: bool, netease: bool, bq: Option<&str>, nq: Option<&str>| DownloadOptions {
            bili_quality: bq.map(str::to_owned),
            netease_quality: nq.map(str::to_owned),
            sources: SourceOptions { bili, netease, ..Default::default() },
            ..Default::default()
        };
        assert_eq!(only(true, false, Some("hires"), None).format_ext(), "flac");
        assert_eq!(only(true, false, Some("high"), None).format_ext(), "m4a");
        assert_eq!(only(false, true, None, Some("master")).format_ext(), "wav");
        assert_eq!(only(false, true, None, Some("lossless")).format_ext(), "flac");
        assert_eq!(only(false, true, None, Some("high")).format_ext(), "mp3");
        assert_eq!(only(false, false, None, None).format_ext(), "m4a");
    }

    #[test]
    fn download_non_idle_outcome_fills_error_from_notes() {
        let out_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        let out = download_songs_with(
            |_q, dest, _opt| {
                Ok(GrabOutcome {
                    song: song("星河万里", "ROM邢锐", "2"),
                    path: dest.clone(),
                    metadata: None,
                    state: GrabState::Downloading,
                    notes: vec!["信息不足：取链返回空 URL，未执行，未重试".to_owned()],
                })
            },
            vec!["星河万里".to_owned()],
            out_dir,
        );
        assert!(!out.ok);
        assert_eq!(out.failed, 1);
        assert!(out.items[0].error.contains("信息不足"));
    }

    #[test]
    fn trial_handwritten_artist_match_is_success_not_pick() {
        let resolver = FakeResolver {
            result: Ok(vec![song("星河万里", "ROM邢锐", "2")]),
        };
        let out = trial_with(&resolver, vec!["星河万里+ROM邢锐".to_owned()]);
        assert!(out.ok);
        assert_eq!(out.success, 1);
        assert_eq!(out.pending, 0);
        assert!(!out.items[0].via_pick);
        assert!(out.items[0].note.contains("按手写作者命中"));
    }

    #[test]
    fn trial_handwritten_artist_mismatch_is_fallback_pending() {
        let mut candidate = song("星河万里", "初漫时光", "1");
        candidate.duration = 10.0;
        let resolver = FakeResolver {
            result: Ok(vec![candidate]),
        };
        let out = trial_with(&resolver, vec!["星河万里+ROM邢锐".to_owned()]);
        assert_eq!(out.success, 0);
        assert_eq!(out.pending, 1);
        assert!(!out.items[0].via_pick);
        assert!(out.items[0].note.contains("首候选兜底"));
    }

    #[test]
    fn remaining_external_commands_register_info_insufficient() {
        let out = restore_core_inner();
        assert!(!out.ok, "{} 不应伪造成功", out.command);
        assert_eq!(out.status, crate::l5::outcome::CommandStatus::InfoInsufficient);
        assert!(out.message.contains("链外"));
        assert!(out.message.contains("未执行"));
    }

    #[test]
    fn download_control_pause_cancel_and_faults() {
        let ctl = DownloadControl::default();
        assert!(ctl.wait_if_paused());
        ctl.pause();
        assert!(ctl.is_paused());
        ctl.cancel();
        assert!(!ctl.wait_if_paused());
        assert!(ctl.is_cancelled());
        ctl.reset();
        assert!(!ctl.is_cancelled());
        assert!(ctl.wait_if_paused());
        ctl.record_fault("歌名", "失败原因\t带制表符");
        ctl.record_failed("歌名");
        ctl.record_failed("歌名");
        assert_eq!(ctl.fault_count(), 1);
        assert!(ctl.fault_tsv().contains("失败原因 带制表符"));
        assert_eq!(ctl.take_failed(), vec!["歌名".to_owned()]);
        assert!(ctl.take_failed().is_empty());
        let stopped = stop_download_inner(&ctl);
        assert!(stopped.ok);
        assert_eq!(stopped.command, "stop_download");
        assert!(ctl.is_cancelled());
        ctl.reset();
        let paused = pause_download_inner(&ctl);
        assert!(paused.ok);
        assert!(ctl.is_paused());
        let resumed = pause_download_inner(&ctl);
        assert!(resumed.ok);
        assert!(!ctl.is_paused());
    }

    #[test]
    fn command_names_are_unique_in_outcomes() {
        let names: Vec<&str> = vec![
            set_words(vec![]).command,
            set_cookie_enabled(true).command,
            restore_core_inner().command,
        ];
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }

    #[test]
    fn poll_qr_login_without_session_is_honest() {
        assert!(poll_qr_login_inner(None).is_err());
        assert_eq!(crate::l1::bili::qr_status_text(86101), "等待扫码");
    }

    #[test]
    fn export_need_writes_tsv_from_last_trial_and_rejects_empty() {
        let none = export_need_inner(None, None);
        assert!(!none.ok);
        assert_eq!(none.status, crate::l5::outcome::CommandStatus::Failed);

        let dir = std::env::temp_dir().join(format!("sg_export_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let result = TrialResultDto {
            ok: true,
            total: 1,
            success: 0,
            pending: 1,
            failed: 0,
            items: vec![TrialItemDto {
                input: "星河万里+ROM邢锐".to_owned(),
                candidates: Vec::new(),
                chosen: Some(song("星河万里", "初漫时光", "1")),
                via_pick: false,
                state: "pending".to_owned(),
                note: "首候选兜底待确认".to_owned(),
            }],
            message: "试搜完成".to_owned(),
        };
        let out = export_need_inner(Some(&result), Some(dir.to_string_lossy().as_ref()));
        assert!(out.ok, "{}", out.message);
        let text = std::fs::read_to_string(dir.join("待补作者清单.tsv")).expect("tsv 应已写出");
        assert!(text.contains("星河万里+ROM邢锐"));
        assert!(text.contains("初漫时光"));

        let ok_only = TrialResultDto {
            ok: true,
            total: 1,
            success: 1,
            pending: 0,
            failed: 0,
            items: vec![TrialItemDto {
                input: "关山酒+等什么君".to_owned(),
                candidates: Vec::new(),
                chosen: None,
                via_pick: false,
                state: "success".to_owned(),
                note: String::new(),
            }],
            message: String::new(),
        };
        let empty = export_need_inner(Some(&ok_only), Some(dir.to_string_lossy().as_ref()));
        assert!(!empty.ok, "全成功时应拒绝导出");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
