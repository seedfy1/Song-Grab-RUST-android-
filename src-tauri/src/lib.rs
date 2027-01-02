use tauri::Manager;
#[cfg(desktop)]
use tauri::{menu::Menu, menu::MenuItem, tray::MouseButton, tray::MouseButtonState, tray::TrayIconBuilder, tray::TrayIconEvent};

// L0 基础设施层：公开模块供 L1–L6 依赖。
pub mod l0;
pub use l0::android_log;

// L2 端口层 / L3 领域层：P2 落盘。
pub mod l2;
pub mod l3;

// L1 适配层：P3 落盘；网易能力已纯 Rust 内置。
pub mod l1;

// L4 编排层：P4 落盘；用例编排 + 状态机 + 回退链，不注册命令、不碰窗口。
pub mod l4;

// L5 命令层：P5 落盘；薄封装，依赖 L0/L4，不直接调 L1。
pub mod l5;

// L6 装配辅助：OS 全局快捷键（命令面在 l5::desktop_commands）。
pub mod l6_shortcuts;
#[cfg(target_os = "android")]
pub mod l6_android_playback;
#[cfg(target_os = "android")]
use l6_android_playback::feiyu_playback_command;

// L6 装配：命令注册集中在这里（组合根，不放业务逻辑）。
use l5::commands::*;
use l5::music_commands::*;
use l5::desktop_commands::*;

// L6 注入的最小状态容器：只装配 L1 生产端口，不放业务逻辑、不注册命令。
// 命令层经 tauri::State 取用；不直接 crate::l1。
use crate::l0::dto::TrialResultDto;
use crate::l0::library::PlayerState;
use crate::l1::library_store::LibraryStore;
use crate::l1::bili::BiliAdapter;
use crate::l1::bili_link::BiliLinkResolver;
use crate::l1::lofty_adapter::LoftyAdapter;
use crate::l1::music_dl_sidecar::MusicDlSidecar;
use crate::l1::netease_resolve::NeteaseLinkResolver;
use crate::l1::netease_search::NeteaseSearchResolver;
use crate::l1::process_runner::StdCommandRunner;
use crate::l1::quality::BestQualityPolicy;
use crate::l1::store::FileStore;
use crate::l1::ureq_downloader::UreqDownloader;
use crate::l4::ports::SourceRouter;

/// 已装配的生产端口容器：Send + Sync + 'static。
/// 6 个 L2 基础端口 + 7 个音源端口（2 内置 + 5 Rust 进程内 sidecar）。
/// 仅证明结构死锁已解除；不表示命令已接真实联网结果。
pub struct AppState {
    pub resolver: BiliAdapter,
    /// 网易搜索源（SourceResolver），与 linker 同类型但用途不同：只做候选搜索。
    /// 只读程序目录下的 netease_cookie.txt，绝不喂 B站 cookies.txt 给网易（用户红线）。
    pub netease: NeteaseSearchResolver,
    /// 多源路由：B站 / 网易走纯 Rust 内置，其余 5 源走 Rust 进程内 sidecar。
    pub linker: SourceRouter<BiliLinkResolver, NeteaseLinkResolver, MusicDlSidecar<StdCommandRunner>>,
    pub downloader: UreqDownloader,
    pub reader: LoftyAdapter,
    pub store: FileStore,
    pub quality: BestQualityPolicy,
    /// 最近一次试搜结果，供 export_need 导出待补清单（进程内状态，不落盘）。
    pub last_trial: std::sync::Mutex<Option<TrialResultDto>>,
    /// 当前扫码会话的 qrcode_key（内存态，不落盘、不进日志、不进诊断文本）。
    pub qr_key: std::sync::Mutex<Option<String>>,
    /// 播放状态机：队列 / 循环 / 随机 / 位置 / 元数据（进程内，不含音频输出）。
    /// 语义对齐 MPRIS MediaPlayer2.Player 与 Media Session API。
    pub player: std::sync::Mutex<PlayerState>,
    /// 收藏与歌单落库：单一《音乐库.json》，与既有 Cookie/记录文件同目录。
    pub library: LibraryStore,
    /// 下载控制与故障统计：取消/暂停标志、失败项队列、故障事件队列（进程内）。
    pub control: std::sync::Arc<crate::l5::commands::DownloadControl>,
}

impl Default for AppState {
    fn default() -> Self {
        let netease_cookie = crate::l1::tools::netease_cookie_path();
        let netease_search = NeteaseSearchResolver {
            cookie_file: netease_cookie.clone(),
        };
        let netease_linker = NeteaseLinkResolver {
            cookie_file: netease_cookie,
        };
        // 多源 cookie 单独一份 source_cookies.json，绝不喂 B站 cookies.txt 给别的源。
        let sidecar_cookie = crate::l1::music_dl_sidecar::source_cookie_path();
        // Rust 进程内 sidecar：仅取装配标识，不编译/释放/启动任何 Go 二进制。
        let program = crate::l1::embedded_sidecar::ensure_program();
        let mut extra = std::collections::BTreeMap::new();
        for key in crate::l0::source_catalog::SIDECAR_SEARCH_SOURCES {
            extra.insert(
                key.to_owned(),
                MusicDlSidecar::for_source(
                    StdCommandRunner::default(),
                    program.clone(),
                    sidecar_cookie.clone(),
                    key,
                ),
            );
        }
        Self {
            resolver: BiliAdapter::default(),
            netease: netease_search,
            linker: SourceRouter {
                bili: BiliLinkResolver::default(),
                netease: netease_linker,
                extra,
            },
            downloader: UreqDownloader::default(),
            reader: LoftyAdapter,
            store: FileStore,
            quality: BestQualityPolicy,
            last_trial: std::sync::Mutex::new(None),
            qr_key: std::sync::Mutex::new(None),
            player: std::sync::Mutex::new(PlayerState::default()),
            library: LibraryStore::at_app_root().unwrap_or_else(|_| LibraryStore::empty_for_fallback()),
            control: std::sync::Arc::new(crate::l5::commands::DownloadControl::default()),
        }
    }
}

impl AppState {
    /// 已装配端口数：6 个 L2 基础端口 + 已装配音源数（默认 7）。
    /// 供命令层如实登记，不等于「已执行」，也不等于「7 源都能搜到数据」。
    pub fn wired_port_count(&self) -> usize {
        6 + self.linker.wired_count()
    }

    /// 记住最近一次试搜结果（只存内存，不伪造持久化）。
    pub fn remember_trial(&self, out: &TrialResultDto) {
        let mut slot = self
            .last_trial
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = Some(out.clone());
    }

    /// 取最近一次试搜结果。
    pub fn last_trial_result(&self) -> Option<TrialResultDto> {
        let slot = self
            .last_trial
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        slot.clone()
    }

    /// 记住或清除扫码会话 key（只存内存）。
    pub fn remember_qr_key(&self, key: Option<String>) {
        let mut slot = self
            .qr_key
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = key;
    }

    /// 取当前扫码会话 key。
    pub fn qr_key(&self) -> Option<String> {
        let slot = self
            .qr_key
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        slot.clone()
    }

    /// 多源搜索端口统一入口：内置两源取独立字段，其余从 L4 路由取。
    pub fn resolver_for(&self, key: &str) -> Option<&dyn crate::l2::traits::SourceResolver> {
        match key {
            "bilibili" => Some(&self.resolver),
            "netease" => Some(&self.netease),
            other => self.linker.resolver(other),
        }
    }

    /// 诊断文本：程序路径、随包工具就位情况、Cookie 文件状态（只读探测，不改外部状态）。
    pub fn diag_text(&self) -> String {
        let mut missing: Vec<&str> = Vec::new();
        let mut found = 0usize;
        for name in crate::l1::tools::SIDECARS {
            if crate::l1::tools::find_program(name).is_some() {
                found += 1;
            } else {
                missing.push(name);
            }
        }
        let tools = if crate::l1::tools::SIDECARS.is_empty() {
            crate::l1::embedded_sidecar::status_text()
        } else if missing.is_empty() {
            format!("随包工具 {found}/{} 就位", crate::l1::tools::SIDECARS.len())
        } else {
            format!(
                "随包工具 {found}/{} 就位（缺：{}）",
                crate::l1::tools::SIDECARS.len(),
                missing.join("、")
            )
        };
        let cookie = if crate::l1::tools::default_cookie_file().is_some() {
            "已存在"
        } else {
            "未导入"
        };
        let exe = std::env::current_exe()
            .ok()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let root = crate::l0::config::app_root()
            .ok()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        format!("版本 {}；{tools}；Cookie 文件：{cookie}；程序路径：{exe}；程序目录：{root}", env!("CARGO_PKG_VERSION"))
    }

    /// 用已装配端口构造 L4 GrabFlow（消费端口引用，不转移所有权）。
    pub fn grab_flow(&self) -> crate::l4::grab::GrabFlow<
        &BiliAdapter,
        &SourceRouter<BiliLinkResolver, NeteaseLinkResolver, MusicDlSidecar<StdCommandRunner>>,
        &UreqDownloader,
        &LoftyAdapter,
        &FileStore,
    > {
        crate::l4::grab::GrabFlow::new(
            &self.resolver,
            &self.linker,
            &self.downloader,
            &self.reader,
            &self.store,
        )
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    crate::android_log::log_init();
    // 全局快捷键插件的 Builder / GlobalShortcutExt 在 Android 目标下不提供（desktop-only），
    // 故把 plugin 注册拆成 cfg 分支；其余装配链两平台共用一份。
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    if let Err(e) = builder
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            songgrab_version,
            ping,
            set_theme,
            set_words,
            set_cookie_enabled,
            set_update_url,
            import_cookie_file,
            import_cookie_text,
            clear_account_cache,
            bili_cookie_state,
            import_netease_cookie_file,
            import_netease_cookie_text,
            import_source_cookie,
            qr_start_multi,
            qr_poll_multi,
            source_catalog,
            sidecar_qualities,
            start_qr_login,
            cancel_qr_login,
            poll_qr_login,
            read_manual,
            diag,
            export_need,
            export_metrics,
            restore_core,
            open_error_log,
            open_bili_preview,
            choose_out_dir,
            reconcile_metadata_record,
            open_out_dir,
            import_song_list,
            retry_failed,
            stop_download,
            pause_download,
            trial,
            trial_dual,
            start_download,
            stream_proxy,
            player_state,
            player_set_queue,
            player_play,
            player_pause,
            player_stop,
            player_next,
            player_prev,
            player_seek,
            player_set_volume,
            player_set_rate,
            player_set_repeat,
            player_set_shuffle,
            player_resolve,
            player_lyrics,
            player_media_session,
            #[cfg(target_os = "android")]
            feiyu_playback_command,
            player_mpris,
            favorite_add,
            favorite_remove,
            favorite_list,
            favorite_has,
            collection_folder_list,
            collection_folder_create,
            collection_folder_rename,
            collection_folder_delete,
            collection_folder_set_cover,
            favorite_add_to,
            favorite_remove_from,
            favorite_folders_of,
            playlist_create,
            playlist_create_with,
            playlist_set_cover,
            playlist_rename,
            playlist_delete,
            playlist_add_track,
            playlist_remove_track,
            playlist_reorder,
            playlist_list,
            playlist_detail,
            playlist_to_queue,
            playlist_export_xspf,
            playlist_export_m3u8,
            playlist_import_xspf,
            playlist_import_m3u8,
            library_stats,
            library_ready,
            mini_window_enter,
            mini_window_exit,
            mini_window_drag,
            mini_window_state,
            desktop_lyric_toggle,
            desktop_lyric_drag,
            desktop_lyric_sync,
            desktop_lyric_state,
            local_scan,
            local_write_tags,
            local_allow_dir,
            queue_reorder,
            global_shortcut_state
        ])
        .setup(|app| {
            // 本地回环流代理：只影响在线播放的直链加载；装配失败只记日志，不阻断主程序启动。
            if let Err(e) = crate::l1::stream_proxy::start() {
                eprintln!("本地流代理未启动：{}", e);
            }
            #[cfg(desktop)]
            {
                // OS 全局快捷键：注册失败只留痕，不阻断启动；声明清单 ≠ 注册成功。
                let n = crate::l6_shortcuts::register_all(app.handle());
                eprintln!("全局快捷键已注册 {}/{}", n, crate::l6_shortcuts::SHORTCUT_BINDINGS.len());
            }
            // 关闭主窗口只隐藏到托盘，退出走托盘菜单「退出」，避免托盘随进程一起消失。
            let handle = app.handle().clone();
            if let Some(win) = app.get_webview_window("main") {
                win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        if let Some(w) = handle.get_webview_window("main") {
                            let _ = w.hide();
                        }
                    }
                });
            }
            #[cfg(desktop)]
            {
                // 托盘：最小化/关闭后可从托盘找回主窗口；左键单击显示主窗口，右键弹菜单。
                let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
                let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
                let menu = Menu::with_items(app, &[&show, &quit])?;
                let mut tray = TrayIconBuilder::with_id("songgrab-tray")
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "show" => {
                            if let Some(win) = app.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.unminimize();
                                let _ = win.set_focus();
                            }
                        }
                        "quit" => app.exit(0),
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            if let Some(win) = tray.app_handle().get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.unminimize();
                                let _ = win.set_focus();
                            }
                        }
                    });
                if let Some(icon) = app.default_window_icon() {
                    tray = tray.icon(icon.clone());
                } else {
                    // 取空不再静默跳过：托盘会退化成无图标，明确留痕便于定位。
                    eprintln!("SongGrab：未取得默认窗口图标，托盘将使用系统默认图标");
                }
                tray.build(app)?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
    {
        // 启动失败只记录，不 panic（RUST_RULES.md:22 / clippy expect_used）。
        // run() 仍返回 ()，不动 mobile_entry_point 宏假定的入口签名。
        eprintln!("SongGrab 启动失败：{e}");
    }
}

/// 无窗口 CLI 半边：`songgrab.exe trial <歌名[+作者]>...` /
/// `songgrab.exe download <保存目录> <歌名[+作者]>...`。
/// 只走已有 L2/L4 链路（经 AppState 装配），不开窗、不注 GUI。
pub fn run_cli(args: &[String]) -> i32 {
    let state = AppState::default();
    match args.get(1).map(String::as_str) {
        Some("trial") => {
            let songs: Vec<String> = args.iter().skip(2).cloned().collect();
            let out = l5::commands::trial_with(&state.resolver, songs);
            println!(
                "{}",
                serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_owned())
            );
            if out.ok { 0 } else { 1 }
        }
        Some("download") => {
            let out_dir = args.get(2).cloned();
            let songs: Vec<String> = args.iter().skip(3).cloned().collect();
            let flow = state.grab_flow();
            let out = l5::commands::download_songs_with(
                |q, d, _opt| {
                    flow.run(&l4::grab::GrabRequest {
                        query: q.clone(),
                        dest: d.clone(),
                        quality: None,
                        min_duration: None,
                        max_duration: None,
                    })
                },
                songs,
                out_dir,
            );
            println!(
                "{}",
                serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_owned())
            );
            if out.ok { 0 } else { 1 }
        }
        _ => {
            eprintln!("usage: songgrab trial <song[+artist]>... | songgrab download <out_dir> <song[+artist]>...");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l2::traits::{Downloader, LinkResolver, MetadataReader, QualityPolicy, SourceResolver, Store};

    fn assert_source<T: SourceResolver>(_: &T) {}
    fn assert_linker<T: LinkResolver>(_: &T) {}
    fn assert_downloader<T: Downloader>(_: &T) {}
    fn assert_reader<T: MetadataReader>(_: &T) {}
    fn assert_store<T: Store>(_: &T) {}
    fn assert_quality<T: QualityPolicy>(_: &T) {}

    #[test]
    fn app_state_wires_all_six_l2_ports() {
        let state = AppState::default();
        assert_source(&state.resolver);
        assert_linker(&state.linker);
        assert_downloader(&state.downloader);
        assert_reader(&state.reader);
        assert_store(&state.store);
        assert_quality(&state.quality);
        assert_eq!(state.wired_port_count(), 6 + state.linker.wired_count());
        assert_eq!(state.linker.source_names().len(), 7);
        // 结构装配证明：能构造 GrabFlow，不表示已执行下载。
        let _flow = state.grab_flow();
    }

    #[test]
    fn app_state_remembers_last_trial_and_reports_diag() {
        let state = AppState::default();
        assert!(state.last_trial_result().is_none());
        let out = crate::l0::dto::TrialResultDto {
            ok: true,
            total: 0,
            success: 0,
            pending: 0,
            failed: 0,
            items: Vec::new(),
            message: "试搜完成".to_owned(),
        };
        state.remember_trial(&out);
        assert_eq!(state.last_trial_result().map(|r| r.total), Some(0));
        let text = state.diag_text();
        assert!(text.contains("多源能力：已内嵌主程序"), "{text}");
        assert!(text.contains("Cookie 文件"));
        assert!(text.contains("程序目录"));
    }

    #[test]
    fn poisoned_state_locks_recover_without_losing_access() {
        let state = AppState::default();
        for target in ["trial", "qr"] {
            let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if target == "trial" {
                    let _guard = state.last_trial.lock().expect("poison trial lock");
                    panic!("intentional trial poison");
                }
                let _guard = state.qr_key.lock().expect("poison qr lock");
                panic!("intentional qr poison");
            }));
            assert!(poisoned.is_err());
        }
        assert!(state.last_trial.is_poisoned());
        assert!(state.qr_key.is_poisoned());
        let out = TrialResultDto {
            ok: true,
            total: 0,
            success: 0,
            pending: 0,
            failed: 0,
            items: Vec::new(),
            message: "ok".to_owned(),
        };
        state.remember_trial(&out);
        assert_eq!(state.last_trial_result().map(|r| r.message), Some("ok".to_owned()));
        state.remember_qr_key(Some("qr-test".to_owned()));
        assert_eq!(state.qr_key().as_deref(), Some("qr-test"));
        state.remember_qr_key(None);
        assert_eq!(state.qr_key(), None);
    }
}
