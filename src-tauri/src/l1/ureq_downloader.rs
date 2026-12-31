//! UreqDownloader：纯 Rust ureq 直下，不转码、源格式直存。
//!
//! 负责：目标已存在跳过（承接 --no-overwrites）、.part 临时文件 → 原子改名、
//! 失败清理、超时（连接 15s / 读 60s / 总 30min）、非 2xx / 空文件 / 断流报错、
//! B站 Referer、按实际落盘格式定扩展名、fMP4 dfLa → 裸 FLAC 提取。

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;
use crate::l2::dto::DownloadOutcome;
use crate::l2::traits::Downloader;

use super::bili_link::bili_cookie_header_from_text;
use super::flac_extract::try_extract_flac;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/121.0.0.0 Safari/537.36";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sniff {
    Ftyp,
    RawFlac,
    Mp3,
    Wav,
    Other,
}

fn is_bilibili_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("bilivideo.com") || lower.contains("bilibili.com")
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// FLAC 提取专用临时名：恒与下载临时名 `.part` 不同，避免同一路径被截断/误删。
fn extract_part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".flac-extract.part");
    dest.with_file_name(name)
}

/// 下载请求头：B站音频 URL 带 Referer 与 cookies.txt 的 B站登录态；
/// 其它源（含网易）不读 cookies.txt、不混用 netease_cookie.txt。
fn download_headers(url: &str, cookie: &str) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("User-Agent", USER_AGENT.to_owned()),
        ("Accept", "*/*".to_owned()),
    ];
    if is_bilibili_url(url) {
        headers.push(("Referer", "https://www.bilibili.com/".to_owned()));
        if !cookie.is_empty() {
            headers.push(("Cookie", cookie.to_owned()));
        }
    }
    headers
}

/// 组装 header 的纯逻辑入口：只从 B站 cookies.txt 文本取 bilibili 域行，绝不读 netease_cookie.txt。
fn bili_headers_from_cookie_text(url: &str, netscape_text: &str) -> Vec<(&'static str, String)> {
    download_headers(url, &bili_cookie_header_from_text(netscape_text))
}

fn bili_download_headers(url: &str) -> Vec<(&'static str, String)> {
    let text = super::tools::default_cookie_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    bili_headers_from_cookie_text(url, &text)
}

fn sniff_file(path: &Path) -> Result<Sniff, AppError> {
    let file = File::open(path)?;
    let mut head = Vec::new();
    file.take(12).read_to_end(&mut head)?;
    if head.len() >= 8 && &head[4..8] == b"ftyp" {
        return Ok(Sniff::Ftyp);
    }
    if head.starts_with(b"fLaC") {
        return Ok(Sniff::RawFlac);
    }
    if head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0) {
        return Ok(Sniff::Mp3);
    }
    if head.starts_with(b"RIFF") {
        return Ok(Sniff::Wav);
    }
    Ok(Sniff::Other)
}

fn skipped_outcome(path: &Path, url: &str, bytes: u64) -> DownloadOutcome {
    let mut info = BTreeMap::new();
    info.insert("url".to_owned(), mask_log(url));
    info.insert("dest".to_owned(), path.to_string_lossy().into_owned());
    info.insert("bytes".to_owned(), bytes.to_string());
    info.insert("skipped".to_owned(), "1".to_owned());
    DownloadOutcome {
        path: path.to_path_buf(),
        info,
    }
}

fn ok_outcome(path: &Path, url: &str, bytes: u64) -> DownloadOutcome {
    let mut info = BTreeMap::new();
    info.insert("url".to_owned(), mask_log(url));
    info.insert("dest".to_owned(), path.to_string_lossy().into_owned());
    info.insert("bytes".to_owned(), bytes.to_string());
    DownloadOutcome {
        path: path.to_path_buf(),
        info,
    }
}

/// 提交临时文件到目标；目标已存在则丢弃临时文件并返回 false（跳过）。
fn commit_temp(temp: &Path, target: &Path) -> Result<bool, AppError> {
    if target.exists() {
        let _ = fs::remove_file(temp);
        return Ok(false);
    }
    fs::rename(temp, target)?;
    Ok(true)
}

fn finalize(temp: &Path, dest: &Path, url: &str, bytes: u64) -> Result<DownloadOutcome, AppError> {
    let sniff = sniff_file(temp)?;
    match sniff {
        Sniff::Ftyp => {
            let flac_target = dest.with_extension("flac");
            let extract_tmp = extract_part_path(dest);
            let extracted = {
                let mut src = File::open(temp)?;
                let mut out = File::create(&extract_tmp)?;
                match try_extract_flac(&mut src, &mut out) {
                    Ok(v) => v,
                    Err(err) => {
                        let _ = fs::remove_file(&extract_tmp);
                        return Err(err);
                    }
                }
            };
            if extracted {
                let _ = fs::remove_file(temp);
                let committed = match commit_temp(&extract_tmp, &flac_target) {
                    Ok(v) => v,
                    Err(err) => {
                        let _ = fs::remove_file(&extract_tmp);
                        return Err(err);
                    }
                };
                if committed {
                    Ok(ok_outcome(&flac_target, url, bytes))
                } else {
                    Ok(skipped_outcome(&flac_target, url, bytes))
                }
            } else {
                let _ = fs::remove_file(&extract_tmp);
                let target = dest.with_extension("m4a");
                if commit_temp(temp, &target)? {
                    Ok(ok_outcome(&target, url, bytes))
                } else {
                    Ok(skipped_outcome(&target, url, bytes))
                }
            }
        }
        Sniff::RawFlac => {
            let target = dest.with_extension("flac");
            if commit_temp(temp, &target)? {
                Ok(ok_outcome(&target, url, bytes))
            } else {
                Ok(skipped_outcome(&target, url, bytes))
            }
        }
        Sniff::Mp3 => {
            let target = dest.with_extension("mp3");
            if commit_temp(temp, &target)? {
                Ok(ok_outcome(&target, url, bytes))
            } else {
                Ok(skipped_outcome(&target, url, bytes))
            }
        }
        Sniff::Wav => {
            let target = dest.with_extension("wav");
            if commit_temp(temp, &target)? {
                Ok(ok_outcome(&target, url, bytes))
            } else {
                Ok(skipped_outcome(&target, url, bytes))
            }
        }
        Sniff::Other => {
            if commit_temp(temp, dest)? {
                Ok(ok_outcome(dest, url, bytes))
            } else {
                Ok(skipped_outcome(dest, url, bytes))
            }
        }
    }
}

/// 直接下载到指定临时文件再定格式；联网函数。
fn fetch_to_file(
    agent: &ureq::Agent,
    url: &str,
    temp: &Path,
) -> Result<u64, AppError> {
    let mut req = agent.get(url);
    for (key, value) in bili_download_headers(url) {
        req = req.set(key, &value);
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, _)) => {
            return Err(AppError::new(
                ErrorCode::Other,
                format!("下载失败：HTTP {code}"),
            ))
        }
        Err(ureq::Error::Transport(err)) => {
            return Err(AppError::new(
                ErrorCode::Other,
                format!("下载失败：{}", mask_log(&err.to_string())),
            ))
        }
    };
    let status = resp.status();
    if !(200..300).contains(&status) {
        return Err(AppError::new(
            ErrorCode::Other,
            format!("下载失败：HTTP {status}"),
        ));
    }
    let expected = resp
        .header("Content-Length")
        .and_then(|v| v.trim().parse::<u64>().ok());
    let mut reader = resp.into_reader();
    let mut file = File::create(temp)?;
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|err| {
            AppError::new(
                ErrorCode::Io,
                format!("下载中断：{}", mask_log(&err.to_string())),
            )
        })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        total += n as u64;
    }
    file.flush()?;
    if total == 0 {
        return Err(AppError::new(ErrorCode::Other, "下载失败：空文件"));
    }
    if let Some(want) = expected {
        if want != total {
            return Err(AppError::new(
                ErrorCode::Other,
                format!("下载不完整：期望 {want} 字节，实收 {total} 字节"),
            ));
        }
    }
    Ok(total)
}

pub struct UreqDownloader {
    pub agent: ureq::Agent,
}

impl Default for UreqDownloader {
    fn default() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(CONNECT_TIMEOUT)
            .timeout_read(READ_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .build();
        Self { agent }
    }
}

impl Downloader for UreqDownloader {
    fn download(&self, url: &str, dest: &Path) -> Result<DownloadOutcome, AppError> {
        if dest.as_os_str().is_empty() {
            return Err(AppError::new(ErrorCode::Io, "下载目标路径为空"));
        }
        if dest.is_file() {
            return Ok(skipped_outcome(dest, url, 0));
        }
        let tmp = part_path(dest);
        let result = fetch_to_file(&self.agent, url, &tmp)
            .and_then(|bytes| finalize(&tmp, dest, url, bytes));
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("sg_ureq_{}_{}", std::process::id(), name))
    }

    #[test]
    fn existing_target_is_skipped_without_network() {
        let path = temp_path("exists.m4a");
        fs::write(&path, b"old").expect("write");
        let dl = UreqDownloader::default();
        let out = dl
            .download("http://127.0.0.1:9/never", &path)
            .expect("skip");
        assert_eq!(out.path, path);
        assert_eq!(out.info.get("skipped").map(String::as_str), Some("1"));
        assert_eq!(fs::read(&path).expect("read"), b"old");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn finalize_sniffs_mp3_and_renames_to_actual_ext() {
        let dir = temp_path("mp3_dir");
        fs::create_dir_all(&dir).expect("mkdir");
        let temp = dir.join("name.m4a.part");
        let dest = dir.join("name.m4a");
        fs::write(&temp, b"ID3\x03\x00\x00\x00\x00\x00\x00").expect("write");
        let out = finalize(&temp, &dest, "https://x/y", 10).expect("ok");
        assert_eq!(out.path, dir.join("name.mp3"));
        assert!(out.path.is_file());
        assert!(!temp.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    fn synthetic_fmp4() -> Vec<u8> {
        // 极小 fMP4：moov/trak/mdia/minf/stbl/stsd/fLaC/dfLa + moof/trun + mdat
        let meta = {
            let mut m = vec![0x80, 0x00, 0x00, 0x22];
            m.extend_from_slice(&[0u8; 34]);
            m
        };
        let bx = |kind: &[u8; 4], payload: &[u8]| {
            let mut v = Vec::new();
            v.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
            v.extend_from_slice(kind);
            v.extend_from_slice(payload);
            v
        };
        let df_la = bx(b"dfLa", &{ let mut p = vec![0, 0, 0, 0]; p.extend_from_slice(&meta); p });
        let sample_entry = bx(b"fLaC", &{ let mut p = vec![0u8; 6]; p.extend_from_slice(&[0, 1]); p.extend_from_slice(&df_la); p });
        let stsd = bx(b"stsd", &{ let mut p = vec![0, 0, 0, 0, 0, 0, 0, 1]; p.extend_from_slice(&sample_entry); p });
        let stts = bx(b"stts", &[0; 8]);
        let stsc = bx(b"stsc", &[0; 8]);
        let stsz = bx(b"stsz", &[0; 12]);
        let stco = bx(b"stco", &[0; 8]);
        let mut stbl_p = Vec::new();
        for b in [&stsd, &stts, &stsc, &stsz, &stco] { stbl_p.extend_from_slice(b); }
        let stbl = bx(b"stbl", &stbl_p);
        let minf = bx(b"minf", &{ let mut p = bx(b"smhd", &[0; 8]); p.extend_from_slice(&stbl); p });
        let mdia = bx(b"mdia", &minf);
        let tkhd = bx(b"tkhd", &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1]);
        let mut trak_p = Vec::new();
        trak_p.extend_from_slice(&tkhd);
        trak_p.extend_from_slice(&mdia);
        let trak = bx(b"trak", &trak_p);
        let moov = bx(b"moov", &trak);
        let tfhd = bx(b"tfhd", &[0, 2, 0, 0, 0, 0, 0, 1]);
        let trun = bx(b"trun", &[0, 0, 2, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 3]);
        let traf = bx(b"traf", &{ let mut p = tfhd; p.extend_from_slice(&trun); p });
        let mfhd = bx(b"mfhd", &[0, 0, 0, 0, 0, 0, 0, 1]);
        let mut moof_p = mfhd;
        moof_p.extend_from_slice(&traf);
        let mut moof = bx(b"moof", &moof_p);
        let mdat = bx(b"mdat", &[1, 2, 3]);
        let data_offset = (moof.len() + 8) as i32;
        let trun_pos = moof.windows(4).position(|w| w == b"trun").expect("trun");
        let off_pos = trun_pos + 4 + 8;
        moof[off_pos..off_pos + 4].copy_from_slice(&data_offset.to_be_bytes());
        let mut data = Vec::new();
        data.extend_from_slice(&bx(b"ftyp", b"isom"));
        data.extend_from_slice(&moov);
        data.extend_from_slice(&moof);
        data.extend_from_slice(&mdat);
        data
    }

    #[test]
    fn finalize_extracts_dfla_flac_from_synthetic_fmp4() {
        let dir = temp_path("flac_dir");
        fs::create_dir_all(&dir).expect("mkdir");
        let temp = dir.join("name.m4a.part");
        let dest = dir.join("name.m4a");
        let data = synthetic_fmp4();
        fs::write(&temp, &data).expect("write");
        let out = finalize(&temp, &dest, "https://x/flac", data.len() as u64).expect("ok");
        assert_eq!(out.path, dir.join("name.flac"));
        let bytes = fs::read(&out.path).expect("read");
        assert!(bytes.starts_with(b"fLaC"));
        assert_eq!(&bytes[bytes.len() - 3..], &[1, 2, 3]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn flac_extract_uses_distinct_temp_when_dest_already_flac() {
        let dir = temp_path("flac_same_dest");
        fs::create_dir_all(&dir).expect("mkdir");
        let dest = dir.join("晴天.flac");
        let temp = part_path(&dest);
        let extract_tmp = extract_part_path(&dest);
        assert_ne!(temp, extract_tmp, "提取临时名不得与下载临时名同路径");
        let data = synthetic_fmp4();
        fs::write(&temp, &data).expect("write");
        let out = finalize(&temp, &dest, "https://x/flac", data.len() as u64).expect("ok");
        assert_eq!(out.path, dest);
        let bytes = fs::read(&dest).expect("read");
        assert!(bytes.starts_with(b"fLaC"));
        assert_eq!(&bytes[4..8], &[0x80, 0x00, 0x00, 0x22]);
        assert_eq!(&bytes[bytes.len() - 3..], &[1, 2, 3], "样本完整");
        assert!(!temp.exists() && !extract_tmp.exists(), "两个临时文件都应清理");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bili_download_headers_carry_bili_cookie_without_netease_cookie() {
        let netscape = "# Netscape HTTP Cookie File\n.bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tabc\n#HttpOnly_.bilibili.com\tTRUE\t/\tFALSE\t0\tbili_jct\txyz\n.music.163.com\tTRUE\t/\tFALSE\t0\tMUSIC_U\tsecret999\n";
        let headers = bili_headers_from_cookie_text("https://upos-sz-mirrorali.bilivideo.com/audio.m4s", netscape);
        let cookie = headers.iter().find(|(k, _)| *k == "Cookie").map(|(_, v)| v.as_str()).expect("B站下载应有 Cookie");
        assert_eq!(cookie, "SESSDATA=abc; bili_jct=xyz");
        assert!(!cookie.contains("MUSIC_U") && !cookie.contains("secret999"), "不得混用网易 Cookie");
        assert!(headers.iter().any(|(k, v)| *k == "Referer" && v == "https://www.bilibili.com/"));
        let other = bili_headers_from_cookie_text("https://m10.music.126.net/audio.mp3", netscape);
        assert!(!other.iter().any(|(k, _)| *k == "Cookie" || *k == "Referer"), "非 B站 URL 不带 B站 Cookie/Referer");
    }

    #[test]
    fn sniff_classifies_magic_bytes() {
        let dir = temp_path("sniff_dir");
        fs::create_dir_all(&dir).expect("mkdir");
        for (name, bytes, want) in [
            ("a.bin", b"\x00\x00\x00\x18ftypisom".as_slice(), Sniff::Ftyp),
            ("b.bin", b"fLaC\x00\x00".as_slice(), Sniff::RawFlac),
            ("c.bin", b"ID3\x03\x00".as_slice(), Sniff::Mp3),
            ("d.bin", b"\xFF\xFB\x90\x00".as_slice(), Sniff::Mp3),
            ("e.bin", b"RIFF\x00\x00".as_slice(), Sniff::Wav),
            ("f.bin", b"junk".as_slice(), Sniff::Other),
        ] {
            let p = dir.join(name);
            fs::write(&p, bytes).expect("write");
            assert_eq!(sniff_file(&p).expect("sniff"), want, "{name}");
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
