//! L1 多源 sidecar 适配器：把 `music-dl-sidecar` 的统一 stdio 信封归一成 L0 DTO。
//!
//! 装配口径：B站 / 网易仍走本仓纯 Rust 内置实现（含 `netease_lyrics`），其余 5 源
//! 经本适配器调 `music-dl-sidecar`；合起来 7 源。分发随包工具的许可见
//! `music-dl-sidecar/docs/BUILD.md`。
//!
//! 只做协议翻译：不带领域规则、不复制档位阶梯、不读 B站 cookies.txt 喂给别的源。
//! 唯一 `Command::new` 仍在 `process_runner.rs`，本层只依赖 `CommandRunner`。

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::l0::dto::{SongDto, SourceDto};
use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;
use crate::l0::source_catalog::{label, qualify, upstream_id};
use crate::l2::dto::SongQuery;
use crate::l2::traits::{LinkResolver, ResolvedLink, SourceResolver};

use super::process_runner::{CommandRunner, StdCommandRunner};
use super::rust_sidecar_runner::InProcessRunner;

const TIMEOUT_MS: u64 = 30_000;
const STDERR_LIMIT: usize = 300;

/// 统一信封（与 `music-dl-sidecar/internal/contract` 一致）。
#[derive(Debug, Clone, Deserialize)]
pub struct Envelope {
    #[serde(default)] pub ok: bool,
    #[serde(default)] pub command: String,
    #[serde(default)] pub source: String,
    #[serde(default)] pub data: serde_json::Value,
    #[serde(default)] pub error: Option<EnvelopeError>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnvelopeError {
    #[serde(default)] pub code: String,
    #[serde(default)] pub message: String,
    #[serde(default)] pub exit: i32,
}

/// music-lib model.Song 的 JSON 原样结构（只取本层需要的字段，缺字段不伪造）。
#[derive(Debug, Clone, Deserialize)]
struct SidecarSong {
    #[serde(default)] id: String,
    #[serde(default)] name: String,
    #[serde(default)] artist: String,
    #[serde(default)] album: String,
    #[serde(default)] duration: f64,
    #[serde(default)] size: u64,
    #[serde(default)] bitrate: u32,
    #[serde(default)] cover: String,
    #[serde(default)] link: String,
    #[serde(default)] extra: serde_json::Map<String, serde_json::Value>,
}

/// `resolve` 命令 data：quality 是**请求档位**而非实际命中档位（Go 侧只返回 url）。
#[derive(Debug, Clone, Deserialize)]
struct ResolveData {
    #[serde(default)] url: String,
    #[serde(default)] ext: String,
    #[serde(default)] bitrate: u32,
    #[serde(default)] quality: String,
}

#[derive(Debug, Clone, Deserialize)]
struct LyricsData {
    #[serde(default)] text: String,
}

/// 扫码登录会话 / 结果（与 music-lib model 的 JSON 一致，凭据值不进日志）。
#[derive(Debug, Clone, Deserialize)]
pub struct QrSession {
    #[serde(default)] pub key: String,
    #[serde(default)] pub url: String,
    #[serde(default)] pub expires_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QrResult {
    #[serde(default)] pub status: String,
    #[serde(default)] pub message: String,
    /// 登录成功时的 Cookie 文本；只用于写文件，绝不进 message / 日志。
    #[serde(default)] pub cookie: String,
}

/// 单个音源的 sidecar 适配器；`source` 决定 `--source` 与 id 命名空间。
pub struct MusicDlSidecar<R: CommandRunner> {
    pub runner: R,
    pub program: String,
    /// 多源 cookie JSON 文件路径；参数里永远只出现路径，不出现 cookie 值。
    pub cookie_file: Option<PathBuf>,
    pub source: String,
}

impl Default for MusicDlSidecar<StdCommandRunner> {
    fn default() -> Self {
        Self {
            runner: StdCommandRunner::default(),
            program: super::tools::resolve_program("music-dl-sidecar"),
            cookie_file: None,
            source: String::new(),
        }
    }
}

impl Default for MusicDlSidecar<InProcessRunner> {
    fn default() -> Self {
        Self {
            runner: InProcessRunner::default(),
            // 进程内形态只保留标识，不做裸名/PATH 解析；InProcessRunner 忽略 program 入参。
            program: super::embedded_sidecar::ensure_program(),
            cookie_file: None,
            source: String::new(),
        }
    }
}

impl<R: CommandRunner> MusicDlSidecar<R> {
    /// 只在本 crate 装配时使用：按音源键构造，cookie 走统一多源文件。
    pub fn for_source(runner: R, program: String, cookie_file: Option<PathBuf>, source: &str) -> Self {
        Self { runner, program, cookie_file, source: source.to_owned() }
    }

    /// 调一次 sidecar 命令并解析统一信封。失败信封映射为 `Sidecar{code}` 领域错误。
    pub fn call(&self, command: &str, extra: &[&str]) -> Result<Envelope, AppError> {
        crate::android_log::core(&format!("call command={} source={}", command, self.source));

        let cookie_holder = self.cookie_file.as_ref().map(|p| p.to_string_lossy().into_owned());
        let mut args: Vec<&str> = vec![command, "--source", self.source.as_str()];
        args.extend_from_slice(extra);
        if let Some(ref path) = cookie_holder {
            args.push("--cookie-file");
            args.push(path.as_str());
        }
        let out = self.runner.run(&self.program, &args, TIMEOUT_MS)?;
        let env: Envelope = serde_json::from_str(out.stdout.trim())
            .map_err(|err| AppError::new(ErrorCode::Json, format!("sidecar envelope: {err}")))?;
        if !out.success() || !env.ok || env.error.is_some() {
            let code = env.error.as_ref().map(|e| e.exit).unwrap_or(out.exit_code);
            let go_code = env.error.as_ref().map(|e| e.code.as_str()).unwrap_or("unknown");
            let body = env.error.as_ref().map(|e| e.message.as_str()).unwrap_or("");
            let tail = mask_log(&format!("{go_code}: {body} {}", mask_log(&out.stderr)));
            let tail: String = tail.chars().take(STDERR_LIMIT).collect();
            return Err(AppError::sidecar(code, tail));
        }
        Ok(env)
    }

    fn to_song(&self, raw: SidecarSong) -> SongDto {
        let key = self.source.as_str();
        let link = raw.link.clone();
        SongDto {
            // 非内置源加命名空间前缀，供 L4 多源路由反解。
            id: qualify(key, &raw.id),
            name: raw.name,
            artist: raw.artist,
            album: raw.album,
            duration: raw.duration,
            // sidecar 不提供播放量/分P；缺字段留 0，不伪造。
            play: 0,
            videos: 0,
            tags: String::new(),
            from_music: true,
            size: raw.size,
            bitrate: raw.bitrate,
            cover: raw.cover,
            link,
            extra: raw.extra,
            source: Some(SourceDto {
                platform: key.to_owned(),
                // 上游给什么就填什么，不自己拼 canonical URL（避免伪造）。
                canonical_url: raw.link.clone(),
                source_id: raw.id,
                fetched_at: String::new(),
            }),
        }
    }

    /// 扫码登录：创建会话（5 个扫码源之一）。
    pub fn qr_create(&self) -> Result<QrSession, AppError> {
        let env = self.call("qr-create", &[])?;
        let raw = env.data.get("session").cloned().unwrap_or(serde_json::Value::Null);
        serde_json::from_value(raw)
            .map_err(|err| AppError::new(ErrorCode::Json, format!("qr session: {err}")))
    }

    /// 扫码登录：轮询；成功时 Cookie 文本只在返回值里，不进日志。
    pub fn qr_check(&self, key: &str) -> Result<QrResult, AppError> {
        let env = self.call("qr-check", &["--key", key])?;
        let raw = env.data.get("result").cloned().unwrap_or(serde_json::Value::Null);
        serde_json::from_value(raw)
            .map_err(|err| AppError::new(ErrorCode::Json, format!("qr result: {err}")))
    }

    /// 音质档位（查表值，不联网；`--available` 才联网探测账号权益）。
    pub fn qualities(&self) -> Result<Vec<serde_json::Value>, AppError> {
        let env = self.call("qualities", &[])?;
        Ok(env.data.get("options")
            .and_then(|v| v.as_array()).cloned().unwrap_or_default())
    }
}

impl<R: CommandRunner> SourceResolver for MusicDlSidecar<R> {
    fn resolve(&self, query: &SongQuery) -> Result<Vec<SongDto>, AppError> {
        // 手写作者进入搜索词：只搜歌名会把同名不同曲的候选混在一起（与内置网易同口径）。
        let keyword = match query.artist.as_deref() {
            Some(artist) if !artist.trim().is_empty() => format!("{} {}", query.name, artist.trim()),
            _ => query.name.clone(),
        };
        let env = self.call("search", &["--keyword", keyword.as_str()])?;
        let raw: Vec<SidecarSong> = serde_json::from_value(
            env.data.get("songs").cloned().unwrap_or(serde_json::Value::Array(vec![])),
        )
        .map_err(|err| AppError::new(ErrorCode::Json, format!("songs: {err}")))?;
        Ok(raw.into_iter().map(|s| self.to_song(s)).collect())
    }
}

impl<R: CommandRunner> LinkResolver for MusicDlSidecar<R> {
    fn resolve_link(&self, id: &str, quality: Option<&str>) -> Result<ResolvedLink, AppError> {
        let upstream = upstream_id(id);
        let mut extra: Vec<&str> = vec!["--id", upstream];
        if let Some(q) = quality {
            extra.push("--quality");
            extra.push(q);
        }
        let env = self.call("resolve", &extra)?;
        let data: ResolveData = serde_json::from_value(env.data)
            .map_err(|err| AppError::new(ErrorCode::Json, format!("resolve data: {err}")))?;
        if data.url.trim().is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "sidecar returned empty url"));
        }
        Ok(ResolvedLink {
            url: data.url,
            ext: data.ext,
            bitrate: data.bitrate,
            // 如实登记：这是请求档位（或 auto），Go 侧只返回 url，无法给出实际命中档位。
            level: data.quality,
            expires_at: String::new(),
        })
    }

    fn lyrics(&self, id: &str) -> Result<Option<String>, AppError> {
        let env = self.call("lyrics", &["--id", upstream_id(id)])?;
        let data: LyricsData = serde_json::from_value(env.data)
            .map_err(|err| AppError::new(ErrorCode::Json, format!("lyrics data: {err}")))?;
        if data.text.trim().is_empty() {
            Ok(None)
        } else {
            Ok(Some(data.text))
        }
    }
}

/// 多源 Cookie 文件：程序目录下的 `source_cookies.json`（与 B站 cookies.txt、
/// 网易 netease_cookie.txt 分开，绝不混喂）。
pub fn source_cookie_path() -> Option<PathBuf> {
    existing_cookie_file(
        crate::l0::config::app_root()
            .ok()
            .map(|r| r.join("source_cookies.json")),
    )
}

fn existing_cookie_file(path: Option<PathBuf>) -> Option<PathBuf> {
    path.filter(|path| path.is_file())
}

/// 把某个音源的 Cookie 文本写进统一多源 JSON；返回写入的源名，不回显 Cookie 值。
pub fn write_source_cookie(source: &str, cookie_text: &str, path: &Path) -> Result<(), AppError> {
    if !crate::l0::source_catalog::is_known(source) {
        return Err(AppError::new(ErrorCode::Config, "unknown source"));
    }
    let mut map: serde_json::Map<String, serde_json::Value> = path
        .is_file()
        .then(|| std::fs::read_to_string(path).ok())
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    map.insert(source.to_owned(), serde_json::Value::String(cookie_text.trim().to_owned()));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(&map).unwrap_or_default().as_bytes())?;
    Ok(())
}

/// 界面标签：空壳风险源在名字后加标记，避免把「列得出名字」当「真能搜到」。
pub fn source_label_with_risk(key: &str) -> String {
    match crate::l0::source_catalog::info(key) {
        Some(info) if info.capability == crate::l0::source_catalog::Capability::SidecarStubRisk => {
            format!("{}（接口有，数据可能为空壳）", label(key))
        }
        _ => label(key).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::process::ProcessOutcome;
    use crate::l1::process_runner::FakeRunner;

    const SEARCH_OK: &str = r#"{"ok":true,"command":"search","source":"qq",
      "data":{"keyword":"晴天 周杰伦","songs":[{"id":"001","name":"晴天","artist":"周杰伦",
      "album":"叶惠美","duration":269.0,"size":0,"bitrate":320,"cover":"","link":"",
      "extra":{}}]},"error":null}"#;
    const RESOLVE_OK: &str = r#"{"ok":true,"command":"resolve","source":"qq",
      "data":{"source":"qq","id":"001","quality":"high","url":"https://cdn/a.mp3",
      "ext":"mp3","bitrate":320},"error":null}"#;
    const LYRICS_OK: &str = r#"{"ok":true,"command":"lyrics","source":"qq",
      "data":{"id":"001","text":"[00:00.00]词"},"error":null}"#;

    fn adapter(stdout: &str, source: &str, cookie: Option<&str>) -> MusicDlSidecar<FakeRunner> {
        MusicDlSidecar::for_source(
            FakeRunner::from_stdout(stdout),
            "music-dl-sidecar".to_owned(),
            cookie.map(PathBuf::from),
            source,
        )
    }

    #[test]
    fn search_parses_envelope_and_qualifies_id() {
        let a = adapter(SEARCH_OK, "qq", None);
        let songs = a.resolve(&SongQuery::new("晴天", Some("周杰伦"))).expect("ok");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].id, "qq:001");
        assert_eq!(songs[0].source.as_ref().unwrap().platform, "qq");
        assert_eq!(songs[0].play, 0, "不伪造播放量");
        let args = &a.runner.calls.borrow()[0].args;
        assert!(args.contains(&"--source".to_owned()) && args.contains(&"qq".to_owned()));
        assert!(args.contains(&"晴天 周杰伦".to_owned()), "手写作者进搜索词");
    }

    #[test]
    fn source_cookie_path_is_present_only_when_file_exists() {
        let dir = std::env::temp_dir().join(format!("sg_source_cookie_test_{}", std::process::id()));
        let path = dir.join("source_cookies.json");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(existing_cookie_file(Some(path.clone())), None);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(&path, b"{}").expect("write");
        assert_eq!(existing_cookie_file(Some(path.clone())).as_deref(), Some(path.as_path()));
        assert_eq!(existing_cookie_file(None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cookie_path_only_no_value_in_args() {
        let a = adapter(SEARCH_OK, "qq", Some("D:/secure/source_cookies.json"));
        let _ = a.resolve(&SongQuery::new("晴天", None));
        let args = &a.runner.calls.borrow()[0].args;
        assert!(args.contains(&"--cookie-file".to_owned()));
        assert!(args.contains(&"D:/secure/source_cookies.json".to_owned()));
        assert!(!args.iter().any(|x| x.contains("MUSIC_U=")));
    }

    #[test]
    fn resolve_strips_prefix_and_keeps_requested_quality_as_level() {
        let a = adapter(RESOLVE_OK, "qq", None);
        let r = a.resolve_link("qq:001", Some("high")).expect("ok");
        assert_eq!(r.url, "https://cdn/a.mp3");
        assert_eq!(r.level, "high", "如实登记为请求档位");
        let args = &a.runner.calls.borrow()[0].args;
        assert!(args.contains(&"001".to_owned()), "传上游 id，不带前缀");
        assert!(!args.iter().any(|x| x.contains("qq:")));
    }

    #[test]
    fn lyrics_return_lrc_and_empty_is_none() {
        let a = adapter(LYRICS_OK, "qq", None);
        assert_eq!(a.lyrics("qq:001").expect("ok").as_deref(), Some("[00:00.00]词"));
        let b = adapter(r#"{"ok":true,"data":{"text":"  "},"error":null}"#, "qq", None);
        assert_eq!(b.lyrics("qq:001").expect("ok"), None);
    }

    #[test]
    fn error_envelope_maps_to_sidecar_code_and_masks_message() {
        let body = r#"{"ok":false,"command":"resolve","source":"qq","data":null,
          "error":{"code":"quality_unavailable","message":"cookie=abc123 unavailable","exit":4}}"#;
        let a = MusicDlSidecar::for_source(
            FakeRunner::new(vec![Ok(ProcessOutcome::new(body.to_owned(), String::new(), 4))]),
            "music-dl-sidecar".to_owned(), None, "qq");
        let err = a.lyrics("qq:001").expect_err("err");
        assert_eq!(err.code(), ErrorCode::Sidecar { code: 4 });
        assert!(err.message().contains("quality_unavailable"));
        assert!(!err.message().contains("abc123"));
    }

    #[test]
    fn invalid_envelope_maps_to_json_error() {
        let a = adapter("{bad", "qq", None);
        let err = a.resolve(&SongQuery::new("x", None)).expect_err("err");
        assert_eq!(err.code(), ErrorCode::Json);
    }

    #[test]
    fn qr_check_returns_cookie_without_logging() {
        let body = r#"{"ok":true,"command":"qr-check","source":"qq",
          "data":{"result":{"status":"success","message":"ok","cookie":"MUSIC_U=SECRET"}},"error":null}"#;
        let a = adapter(body, "qq", None);
        let r = a.qr_check("key-1").expect("ok");
        assert_eq!(r.status, "success");
        assert_eq!(r.cookie, "MUSIC_U=SECRET");
        let args = &a.runner.calls.borrow()[0].args;
        assert!(args.contains(&"key-1".to_owned()));
        assert!(!args.iter().any(|x| x.contains("SECRET")));
    }

    #[test]
    fn source_cookie_file_is_json_map_and_rejects_unknown_source() {
        let dir = std::env::temp_dir().join("sg_multisrc_cookie_test");
        let path = dir.join("source_cookies.json");
        let _ = std::fs::remove_file(&path);
        write_source_cookie("qq", "MUSIC_U=abc", &path).expect("write ok");
        write_source_cookie("kugou", "token=xyz", &path).expect("write ok");
        let text = std::fs::read_to_string(&path).expect("read");
        let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).expect("json");
        assert_eq!(map.len(), 2);
        assert!(write_source_cookie("not-a-source", "x", &path).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn risk_label_marks_stub_sources_only() {
        assert!(source_label_with_risk("qq").contains("空壳"));
        assert_eq!(source_label_with_risk("netease"), "网易云");
        assert_eq!(source_label_with_risk("bilibili"), "B站");
    }
}
