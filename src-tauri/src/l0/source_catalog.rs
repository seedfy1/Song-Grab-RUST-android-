//! L0 音源目录：7 个音源的唯一事实源（名字、显示名、装配方式、能力如实标注）。
//!
//! 这里只登记「名字与标签」，不放领域规则、不接适配器、不联网。
//! `capability` 是**接口层能力**，不等于「真能搜到数据」；music-lib 部分音源
//! 对可选能力提供 stub 实现，详见包内 `docs/CAPABILITY.md`。

/// 能力档位：如实区分「列得出名字」与「确认有真实实现」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// 纯 Rust 内置实现，搜索/取链/歌词都在本仓 Rust 源码里可查。
    Builtin,
    /// 经 music-dl-sidecar 的 music-lib 实现；方法存在，但部分能力可能是空壳 stub。
    SidecarStubRisk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceInfo {
    /// 稳定英文键：用于 id 前缀、命令行 --source、cookie 文件名。
    pub key: &'static str,
    /// 界面显示名。
    pub label: &'static str,
    /// 装配方式。
    pub capability: Capability,
    /// 是否支持扫码登录（与 sidecar 的 5 个扫码源对齐）。
    pub qr_login: bool,
    /// 是否需要独立 Cookie 入口。
    pub cookie_entry: bool,
}

/// 固定顺序：B站 / 网易在前（保留旧装配语义），其余按 sidecar `sources` 输出顺序。
pub const SOURCES: [SourceInfo; 7] = [
    SourceInfo { key: "bilibili", label: "B站", capability: Capability::Builtin, qr_login: true, cookie_entry: true },
    SourceInfo { key: "netease", label: "网易云", capability: Capability::Builtin, qr_login: true, cookie_entry: true },
    SourceInfo { key: "qq", label: "QQ音乐", capability: Capability::SidecarStubRisk, qr_login: true, cookie_entry: true },
    SourceInfo { key: "kugou", label: "酷狗", capability: Capability::SidecarStubRisk, qr_login: true, cookie_entry: true },
    SourceInfo { key: "kuwo", label: "酷我", capability: Capability::SidecarStubRisk, qr_login: false, cookie_entry: true },
    SourceInfo { key: "migu", label: "咪咕", capability: Capability::SidecarStubRisk, qr_login: false, cookie_entry: true },
    SourceInfo { key: "joox", label: "JOOX", capability: Capability::SidecarStubRisk, qr_login: false, cookie_entry: true },
];

/// 需要 sidecar 进程装配的音源（7 - 2 内置 = 5）；`qq_wx` 只是 qq 的扫码分支，
/// 不作为独立搜索音源，故不计入。
pub const SIDECAR_SEARCH_SOURCES: [&str; 5] = [
    "qq", "kugou", "kuwo", "migu", "joox",
];

/// sidecar 的 5 个扫码登录源（与 `music-dl-sidecar` 的 `QRDefinitions` 一致）。
pub const QR_SOURCES: [&str; 5] = ["netease", "qq", "qq_wx", "kugou", "bilibili"];

pub fn info(key: &str) -> Option<&'static SourceInfo> {
    SOURCES.iter().find(|s| s.key == key)
}

pub fn label(key: &str) -> &str {
    info(key).map(|s| s.label).unwrap_or(key)
}

pub fn is_known(key: &str) -> bool {
    SOURCES.iter().any(|s| s.key == key)
}

pub fn is_qr_source(key: &str) -> bool {
    QR_SOURCES.contains(&key)
}

/// id 命名空间：非内置音源统一用 `<key>:<上游id>`，避免与「网易纯数字 id」「B站 BV」撞车。
pub fn qualify(key: &str, upstream_id: &str) -> String {
    match key {
        "netease" | "bilibili" => upstream_id.to_owned(),
        _ => format!("{key}:{upstream_id}"),
    }
}

/// 从 id 反解音源键：显式前缀优先，纯数字回落网易，其余回落 B站（兼容旧行为）。
pub fn route_of(id: &str) -> &'static str {
    let id = id.trim();
    if let Some((prefix, _)) = id.split_once(':') {
        if is_known(prefix) {
            return info(prefix).map(|s| s.key).unwrap_or("bilibili");
        }
    }
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        "netease"
    } else {
        "bilibili"
    }
}

/// 剥掉命名空间前缀，得到传给 sidecar 的上游 id。
pub fn upstream_id(id: &str) -> &str {
    match id.trim().split_once(':') {
        Some((prefix, rest)) if is_known(prefix) => rest,
        _ => id.trim(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_seven_sources_and_five_qr() {
        assert_eq!(SOURCES.len(), 7);
        assert_eq!(QR_SOURCES.len(), 5);
        assert_eq!(SIDECAR_SEARCH_SOURCES.len(), 5);
        let mut keys: Vec<&str> = SOURCES.iter().map(|s| s.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 7);
        assert!(!is_known("soda") && !is_known("spotify") && !is_known("jamendo")
            && !is_known("apple") && !is_known("qianqian") && !is_known("fivesing"));
    }

    #[test]
    fn builtin_pair_is_two() {
        assert_eq!(SOURCES.iter().filter(|s| s.capability == Capability::Builtin).count(), 2);
    }

    #[test]
    fn qualify_keeps_builtin_ids_untouched() {
        assert_eq!(qualify("netease", "3416268491"), "3416268491");
        assert_eq!(qualify("bilibili", "BV1xx411c7mD"), "BV1xx411c7mD");
        assert_eq!(qualify("qq", "abc123"), "qq:abc123");
    }

    #[test]
    fn route_of_handles_prefix_digits_and_bv() {
        assert_eq!(route_of("qq:abc123"), "qq");
        assert_eq!(route_of("3416268491"), "netease");
        assert_eq!(route_of("BV1xx411c7mD"), "bilibili");
        assert_eq!(route_of("unknown:9"), "bilibili");
    }

    #[test]
    fn upstream_id_strips_only_known_prefix() {
        assert_eq!(upstream_id("qq:abc123"), "abc123");
        assert_eq!(upstream_id("3416268491"), "3416268491");
        assert_eq!(upstream_id("unknown:9"), "unknown:9");
    }
}
