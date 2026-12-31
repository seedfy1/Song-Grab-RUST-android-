//! 五个端口 trait 的纯签名 + mock 契约测试。
//!
//! 同步签名：原生 `async fn in trait` 不保证返回 Future 的 `Send` 且不支持 `dyn`；
//! 要满足《指导》126 行需 `async_trait`（新增 crate）或手写 `impl Future + Send`。
//! 本阶段按零新增 crate 取同步签名，async 留待点名（与《指导》并列登记、不互认）。

use std::path::Path;

use crate::l0::dto::{QualityDto, SongDto};
use crate::l0::error::AppError;

use super::dto::{DownloadOutcome, MetadataDto, SongQuery};

/// 歌名 + 作者 → 候选列表；缺字段如实登记，不伪造。
pub trait SourceResolver {
    fn resolve(&self, query: &SongQuery) -> Result<Vec<SongDto>, AppError>;
}

/// 文件 → 只读探测结果；标签原样上抛。
pub trait MetadataReader {
    fn read(&self, path: &Path) -> Result<MetadataDto, AppError>;
    /// 写标签与内嵌歌词；默认不写（旧适配器保持只读）。
    fn write_tags(&self, _song: &SongDto, _path: &Path, _lyrics: Option<&str>) -> Result<(), AppError> {
        Ok(())
    }
}

/// URL → 落盘结果；非零退出由实现方映射为 `AppError`。
pub trait Downloader {
    fn download(&self, url: &str, dest: &Path) -> Result<DownloadOutcome, AppError>;
}

/// 结果落库 / 落盘；只消费 L0 `SongDto`。
pub trait Store {
    fn save(&self, song: &SongDto, dest: &Path) -> Result<(), AppError>;
    /// 写入保存目录的单一《歌曲元数据记录.json》，按音频文件名覆盖同一键。
    fn save_record(&self, song: &SongDto, audio_path: &Path) -> Result<(), AppError>;
    /// 启动惰性对账：把旧版每曲同名 `.json` 合并进记录文件后清理，返回（合并条数，清理文件数）。
    fn reconcile_records(&self, dir: &Path) -> Result<(usize, usize), AppError>;
}

/// 只消费上游给出的档位候选，不复制档位阶梯。
pub trait QualityPolicy {
    fn select(&self, candidates: &[QualityDto]) -> Result<QualityDto, AppError>;
}

/// 取链结果 DTO：只承载上游给出的字段，不在此判断档位阶梯。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLink {
    pub url: String,
    pub ext: String,
    pub bitrate: u32,
    pub level: String,
    pub expires_at: String,
}

/// 取链端口：由 L1 适配器实现、L4 编排消费；放在 L2 使依赖方向为 l1/l4 → l2。
pub trait LinkResolver {
    fn resolve_link(&self, id: &str, quality: Option<&str>) -> Result<ResolvedLink, AppError>;
    /// 歌词获取（可选）：默认无歌词；网易路由实现取 LRC 文本。
    fn lyrics(&self, _id: &str) -> Result<Option<String>, AppError> {
        Ok(None)
    }
}

// 引用转发：让 &T 在实现 T 时也满足同一 trait，供 L6 用端口引用构造 GrabFlow，
// 不转移所有权、不复制业务逻辑。
impl<T: SourceResolver + ?Sized> SourceResolver for &T {
    fn resolve(&self, q: &SongQuery) -> Result<Vec<SongDto>, AppError> { (*self).resolve(q) }
}
impl<T: MetadataReader + ?Sized> MetadataReader for &T {
    fn read(&self, p: &Path) -> Result<MetadataDto, AppError> { (*self).read(p) }
    fn write_tags(&self, s: &SongDto, p: &Path, lyrics: Option<&str>) -> Result<(), AppError> {
        (*self).write_tags(s, p, lyrics)
    }
}
impl<T: Downloader + ?Sized> Downloader for &T {
    fn download(&self, u: &str, d: &Path) -> Result<DownloadOutcome, AppError> { (*self).download(u, d) }
}
impl<T: Store + ?Sized> Store for &T {
    fn save(&self, s: &SongDto, d: &Path) -> Result<(), AppError> { (*self).save(s, d) }
    fn save_record(&self, s: &SongDto, audio: &Path) -> Result<(), AppError> {
        (*self).save_record(s, audio)
    }
    fn reconcile_records(&self, dir: &Path) -> Result<(usize, usize), AppError> {
        (*self).reconcile_records(dir)
    }
}
impl<T: QualityPolicy + ?Sized> QualityPolicy for &T {
    fn select(&self, c: &[QualityDto]) -> Result<QualityDto, AppError> { (*self).select(c) }
}
impl<T: LinkResolver + ?Sized> LinkResolver for &T {
    fn resolve_link(&self, id: &str, q: Option<&str>) -> Result<ResolvedLink, AppError> {
        (*self).resolve_link(id, q)
    }
    fn lyrics(&self, id: &str) -> Result<Option<String>, AppError> {
        (*self).lyrics(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::error::ErrorCode;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn song(name: &str, artist: &str) -> SongDto {
        SongDto {
            id: "1".to_owned(),
            name: name.to_owned(),
            artist: artist.to_owned(),
            album: String::new(),
            duration: 215.5,
            size: 1_024_000,
            bitrate: 320,
            cover: String::new(),
            link: String::new(),
            extra: serde_json::Map::new(),
            source: None,
            ..Default::default()
        }
    }

    fn quality(format: &str, bitrate: Option<u32>) -> QualityDto {
        QualityDto {
            format: format.to_owned(),
            bitrate,
            sample_rate: Some(44100),
            channels: Some(2),
        }
    }

    // ---- SourceResolver mock ----
    struct MockResolver {
        result: RefCell<Result<Vec<SongDto>, AppError>>,
    }

    impl SourceResolver for MockResolver {
        fn resolve(&self, _query: &SongQuery) -> Result<Vec<SongDto>, AppError> {
            self.result.borrow().clone()
        }
    }

    #[test]
    fn resolver_mock_normal_result() {
        let m = MockResolver {
            result: RefCell::new(Ok(vec![song("星河万里", "ROM邢锐")])),
        };
        let out = m.resolve(&SongQuery::new("星河万里", Some("ROM邢锐")));
        assert!(out.is_ok());
        assert_eq!(out.expect("mock ok").len(), 1);
    }

    #[test]
    fn resolver_mock_empty_result() {
        let m = MockResolver {
            result: RefCell::new(Ok(Vec::new())),
        };
        assert!(m.resolve(&SongQuery::new("无结果", None)).expect("mock ok").is_empty());
    }

    #[test]
    fn resolver_mock_maps_error() {
        let m = MockResolver {
            result: RefCell::new(Err(AppError::new(ErrorCode::NotFound, "missing"))),
        };
        let err = m.resolve(&SongQuery::new("x", None)).expect_err("mock err");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }

    // ---- MetadataReader mock ----
    struct MockReader;

    impl MetadataReader for MockReader {
        fn read(&self, _path: &Path) -> Result<MetadataDto, AppError> {
            let mut tags = BTreeMap::new();
            tags.insert("USLT".to_owned(), "内嵌歌词".to_owned());
            Ok(MetadataDto {
                duration: 215.5,
                quality: quality("m4a", Some(128)),
                tags,
            })
        }
    }

    #[test]
    fn reader_mock_embedded_uslt() {
        let meta = MockReader.read(Path::new("a.m4a")).expect("mock ok");
        assert_eq!(meta.tags.get("USLT").map(String::as_str), Some("内嵌歌词"));
    }

    #[test]
    fn reader_mock_missing_tag_registered() {
        struct Empty;
        impl MetadataReader for Empty {
            fn read(&self, _path: &Path) -> Result<MetadataDto, AppError> {
                Ok(MetadataDto {
                    duration: 1.0,
                    quality: quality("m4a", None),
                    tags: BTreeMap::new(),
                })
            }
        }
        let meta = Empty.read(Path::new("b.m4a")).expect("mock ok");
        assert!(meta.tags.is_empty());
    }

    // ---- Downloader mock ----
    struct MockDownloader {
        exit: i32,
    }

    impl Downloader for MockDownloader {
        fn download(&self, _url: &str, dest: &Path) -> Result<DownloadOutcome, AppError> {
            if self.exit != 0 {
                return Err(AppError::process(self.exit, "mock nonzero"));
            }
            let mut info = BTreeMap::new();
            info.insert("dest".to_owned(), dest.to_string_lossy().into_owned());
            Ok(DownloadOutcome {
                path: PathBuf::from(dest),
                info,
            })
        }
    }

    #[test]
    fn downloader_mock_success() {
        let d = MockDownloader { exit: 0 };
        let out = d.download("url", Path::new("out.m4a")).expect("mock ok");
        assert_eq!(out.path.to_string_lossy(), "out.m4a");
    }

    #[test]
    fn downloader_mock_nonzero_maps_error() {
        let d = MockDownloader { exit: 7 };
        let err = d.download("url", Path::new("out.m4a")).expect_err("mock err");
        assert_eq!(err.code(), ErrorCode::Process { exit: 7 });
    }

    // ---- Store mock ----
    struct MockStore;

    impl Store for MockStore {
        fn save(&self, _song: &SongDto, dest: &Path) -> Result<(), AppError> {
            if dest.as_os_str().is_empty() {
                return Err(AppError::new(ErrorCode::Io, "empty path"));
            }
            Ok(())
        }
        fn save_record(&self, song: &SongDto, audio: &Path) -> Result<(), AppError> {
            self.save(song, audio)
        }
        fn reconcile_records(&self, _dir: &Path) -> Result<(usize, usize), AppError> {
            Ok((0, 0))
        }
    }

    #[test]
    fn store_mock_success_and_path_error() {
        let s = MockStore;
        assert!(s.save(&song("n", "a"), Path::new("out.m4a")).is_ok());
        let err = s.save(&song("n", "a"), Path::new("")).expect_err("mock err");
        assert_eq!(err.code(), ErrorCode::Io);
    }

    // ---- QualityPolicy mock ----
    struct MockPolicy;

    impl QualityPolicy for MockPolicy {
        fn select(&self, candidates: &[QualityDto]) -> Result<QualityDto, AppError> {
            candidates
                .iter()
                .filter(|q| q.bitrate.is_some())
                .max_by_key(|q| q.bitrate.unwrap_or(0))
                .cloned()
                .ok_or_else(|| AppError::new(ErrorCode::NotFound, "no candidate"))
        }
    }

    #[test]
    fn policy_mock_selects_best() {
        let p = MockPolicy;
        let list = [quality("m4a", Some(128)), quality("flac", Some(320))];
        let picked = p.select(&list).expect("mock ok");
        assert_eq!(picked.format, "flac");
    }

    #[test]
    fn policy_mock_empty_is_error() {
        let p = MockPolicy;
        let err = p.select(&[]).expect_err("mock err");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }
}
