//! L4 用例所需、L2 未覆盖的端口（推导项，登记）。
//!
//! `ResolvedLink` / `LinkResolver` 原定义在本文件（798 B / 21 行）。为满足
//! 「l1 不倒依赖 l4」的分层铁律，已迁至 `crate::l2::traits`，此处 re-export，
//! 保持 L4 既有调用点（`super::ports::*`）不变。

pub use crate::l2::traits::{LinkResolver, ResolvedLink};

use std::collections::BTreeMap;

use crate::l0::error::{AppError, ErrorCode};
use crate::l0::source_catalog::{route_of, SOURCES};
use crate::l2::traits::SourceResolver;

/// 多源取链路由：从「B站 + 网易」扩成 7 源。
///
/// - `bili` / `netease` 为本仓纯 Rust 内置实现（保留既有装配语义）；
/// - `extra` 为其余 5 源，由 L6 注入 L1 的 sidecar 适配器（本层不依赖 L1，
///   只要求 `X` 同时实现 L2 的 `LinkResolver` 与 `SourceResolver`）。
///
/// 路由判定统一走 L0 `source_catalog::route_of`：`<key>:<id>` 显式前缀优先，
/// 纯数字回落网易，其余回落 B站（兼容旧行为）。
pub struct SourceRouter<B, N, X> {
    pub bili: B,
    pub netease: N,
    pub extra: BTreeMap<String, X>,
}

impl<B, N, X> SourceRouter<B, N, X> {
    /// 已装配的音源键，按 L0 目录固定顺序，供命令层与界面枚举。
    pub fn source_names(&self) -> Vec<&'static str> {
        SOURCES.iter().map(|s| s.key).filter(|k| self.has(k)).collect()
    }

    pub fn has(&self, key: &str) -> bool {
        matches!(key, "bilibili" | "netease") || self.extra.contains_key(key)
    }


    /// 已装配的音源端口数（2 内置 + extra 条目数），供 `wired_port_count` 如实登记。
    pub fn wired_count(&self) -> usize {
        2 + self.extra.len()
    }
}

/// 取链所需的最小能力块：只要求三个泛型参数实现 L2 `LinkResolver`。
/// 内置两源（BiliLinkResolver / NeteaseLinkResolver）只实现 LinkResolver，
/// 不能要求它们也实现 SourceResolver，否则 L6 无法用本路由构造 GrabFlow。
impl<B: LinkResolver, N: LinkResolver, X: LinkResolver> SourceRouter<B, N, X> {
    fn link_for(&self, id: &str) -> Result<&dyn LinkResolver, AppError> {
        match route_of(id) {
            "netease" => Ok(&self.netease),
            "bilibili" => Ok(&self.bili),
            other => self
                .extra
                .get(other)
                .map(|x| x as &dyn LinkResolver)
                .ok_or_else(|| {
                    AppError::new(
                        ErrorCode::NotFound,
                        format!("音源 {other} 未装配 sidecar 适配器"),
                    )
                }),
        }
    }
}

/// sidecar 音源的搜索端口：只有 `extra` 需要提供 `SourceResolver`；
/// 内置两源的搜索端口在 AppState 独立字段上，由 `AppState::resolver_for` 统一暴露。
impl<B, N, X: SourceResolver> SourceRouter<B, N, X> {
    pub fn resolver(&self, key: &str) -> Option<&dyn SourceResolver> {
        self.extra.get(key).map(|x| x as &dyn SourceResolver)
    }
}

impl<B: LinkResolver, N: LinkResolver, X: LinkResolver> LinkResolver for SourceRouter<B, N, X> {
    fn resolve_link(&self, id: &str, quality: Option<&str>) -> Result<ResolvedLink, AppError> {
        self.link_for(id)?.resolve_link(id, quality)
    }

    fn lyrics(&self, id: &str) -> Result<Option<String>, AppError> {
        self.link_for(id)?.lyrics(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::dto::SongDto;
    use crate::l2::dto::SongQuery;

    #[derive(Debug, Clone, Copy)]
    struct FakePort(&'static str);

    impl SourceResolver for FakePort {
        fn resolve(&self, _q: &SongQuery) -> Result<Vec<SongDto>, AppError> { Ok(vec![]) }
    }
    impl LinkResolver for FakePort {
        fn resolve_link(&self, id: &str, _q: Option<&str>) -> Result<ResolvedLink, AppError> {
            Ok(ResolvedLink {
                url: format!("{}://{id}", self.0), ext: "m4a".into(),
                bitrate: 0, level: String::new(), expires_at: String::new(),
            })
        }
        fn lyrics(&self, id: &str) -> Result<Option<String>, AppError> {
            Ok(Some(format!("{}-lrc:{id}", self.0)))
        }
    }

    fn router() -> SourceRouter<FakePort, FakePort, FakePort> {
        let mut extra = BTreeMap::new();
        for k in crate::l0::source_catalog::SIDECAR_SEARCH_SOURCES {
            extra.insert(k.to_owned(), FakePort(k));
        }
        SourceRouter { bili: FakePort("bilibili"), netease: FakePort("netease"), extra }
    }

    #[test]
    fn seven_sources_are_wired() {
        let r = router();
        assert_eq!(r.source_names().len(), 7);
        assert_eq!(r.wired_count(), 7);
        assert_eq!(r.source_names()[0], "bilibili");
        assert_eq!(r.source_names()[1], "netease");
        assert!(r.resolver("qq").is_some());
        assert!(r.resolver("qq_wx").is_none(), "qq_wx 只是扫码分支，不是搜索音源");
    }

    #[test]
    fn route_by_prefix_digit_and_bv() {
        let r = router();
        assert_eq!(r.resolve_link("qq:001", None).unwrap().url, "qq://qq:001");
        assert_eq!(r.resolve_link("3416268491", None).unwrap().url, "netease://3416268491");
        assert_eq!(r.resolve_link("BV1xx411c7mD", None).unwrap().url, "bilibili://BV1xx411c7mD");
    }

    #[test]
    fn lyrics_route_includes_netease_builtin() {
        let r = router();
        assert_eq!(r.lyrics("3416268491").unwrap().as_deref(), Some("netease-lrc:3416268491"));
        assert_eq!(r.lyrics("kugou:9").unwrap().as_deref(), Some("kugou-lrc:kugou:9"));
    }

    #[test]
    fn missing_adapter_is_not_faked() {
        let mut r = router();
        r.extra.remove("qq");
        let err = r.resolve_link("qq:001", None).expect_err("err");
        assert_eq!(err.code(), ErrorCode::NotFound);
        assert_eq!(r.wired_count(), 6);
    }
}
