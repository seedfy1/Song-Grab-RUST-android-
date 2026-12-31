//! 对齐 Go `internal/registry/registry.go`：音源注册表、归一化、能力位、QR 源。
//!
//! `Definitions` / `QRDefinitions` / `Names` / `NormalizeSource` / `For` / `ChoicesFor`
//! / `QRNames` 全部保持同名同义；`For` 每次构造新客户端以读取最新 cookie。
//! 档位表由 `quality_options.json` 提供（与 Go `ChoicesFor` 同一「档位表单一事实源」口径），
//! 不把档位定义复制进命令层或音质阶梯层（对齐静态断言 D2）。

use serde::Deserialize;

use crate::model::{normalize_audio_quality, AudioQuality, AudioQualityOption};
use crate::providers::{self, Client};

/// 7 个音源键：与 Go `Definitions` 的 key 集合及 `registry.Names()` 排序结果一致。
pub const SOURCES: [&str; 7] = ["qq", "netease", "kugou", "kuwo", "migu", "joox", "bilibili"];

/// 扫码登录源（5 个）：与 Go `QRDefinitions` 一致；`qq_wx` 是 qq 包的微信登录分支。
pub const QR_SOURCES: [&str; 5] = ["netease", "qq", "qq_wx", "kugou", "bilibili"];

/// 扩展能力位（Go 里通过 `provider.*` / `registry.*Client` 接口断言生成）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Album,
    Toplist,
    HotSongs,
    Recommend,
    Category,
    UserPlaylists,
}

/// 能力差异逐项对齐 `docs/CONTRACT.md` 第 6 节：
/// album 缺 bilibili；recommend 缺 migu/joox/bilibili；其余无缺失。
pub fn has_capability(source: &str, cap: Cap) -> bool {
    let source = normalize_source(source);
    match cap {
        Cap::Album => source != "bilibili",
        Cap::Recommend => !matches!(source.as_str(), "migu" | "joox" | "bilibili"),
        Cap::Toplist | Cap::HotSongs | Cap::Category | Cap::UserPlaylists => true,
    }
}

pub fn normalize_source(source: &str) -> String {
    source.trim().to_lowercase()
}

/// `Names` 返回固定顺序的音源名，保证 `sources` 命令输出稳定（Go `sort.Strings`）。
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = SOURCES.iter().map(|s| (*s).to_owned()).collect();
    names.sort();
    names
}

/// `QRNames` 返回固定顺序的扫码源名（Go `sort.Strings`）。
pub fn qr_names() -> Vec<String> {
    let mut names: Vec<String> = QR_SOURCES.iter().map(|s| (*s).to_owned()).collect();
    names.sort();
    names
}

pub fn has_definition(source: &str) -> bool {
    SOURCES.contains(&normalize_source(source).as_str())
}

pub fn is_qr_source(source: &str) -> bool {
    QR_SOURCES.contains(&normalize_source(source).as_str())
}

/// `For` 每次构造新客户端，以读取最新 cookie（与上游「Construct a fresh client」一致）。
pub fn for_source(source: &str, cookie: &str) -> Option<Box<dyn Client>> {
    let name = normalize_source(source);
    if !has_definition(&name) {
        return None;
    }
    Some(providers::make_client(&name, cookie))
}

#[derive(Debug, Deserialize)]
struct QualityTable {
    #[serde(default)] version: i32,
    #[serde(default)] sources: std::collections::BTreeMap<String, Vec<AudioQualityOption>>,
}

const QUALITY_TABLE_JSON: &str = include_str!("../quality_options.json");

fn quality_table() -> QualityTable {
    serde_json::from_str(QUALITY_TABLE_JSON).unwrap_or(QualityTable { version: 0, sources: Default::default() })
}

/// `ChoicesFor` 返回该源档位表的副本（Go 里 `append([]model.AudioQualityOption(nil), def.Choices()...)`）。
pub fn choices_for(source: &str) -> Option<Vec<AudioQualityOption>> {
    let name = normalize_source(source);
    if !has_definition(&name) {
        return None;
    }
    quality_table().sources.get(&name).cloned()
}

/// QR 定义：`For` 的 QR 版，不需要 cookie（与 Go 包级函数一致）。
pub fn qr_provider(source: &str) -> Option<Box<dyn providers::QrProvider>> {
    if !is_qr_source(source) {
        return None;
    }
    Some(providers::make_qr_provider())
}

/// 归一化档位（对齐 Go `model.NormalizeAudioQuality` 在 QualityOptionFor 中的调用）。
pub fn normalized_quality(quality: &str) -> Option<AudioQuality> {
    normalize_audio_quality(quality)
}

/// 档位表版本号，供等价性检查与诊断读取。
pub fn quality_table_version() -> i32 {
    quality_table().version
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn seven_sources_and_five_qr_sources() {
        assert_eq!(SOURCES.len(), 7);
        assert_eq!(QR_SOURCES.len(), 5);
        assert_eq!(names(), vec!["bilibili", "joox", "kugou", "kuwo", "migu", "netease", "qq"]);
        assert_eq!(qr_names(), vec!["bilibili", "kugou", "netease", "qq", "qq_wx"]);
    }

    #[test]
    fn capability_differences_match_contract() {
        assert!(!has_capability("bilibili", Cap::Album));
        assert!(has_capability("qq", Cap::Album));
        for s in ["migu", "joox", "bilibili"] {
            assert!(!has_capability(s, Cap::Recommend));
        }
        for s in SOURCES {
            assert!(has_capability(s, Cap::Toplist));
            assert!(has_capability(s, Cap::HotSongs));
            assert!(has_capability(s, Cap::Category));
            assert!(has_capability(s, Cap::UserPlaylists));
        }
    }

    #[test]
    fn normalize_and_for_match_go_semantics() {
        assert_eq!(normalize_source("  NeTeAsE "), "netease");
        assert!(for_source("NETEASE", "").is_some());
        assert!(for_source("soda", "").is_none());
        assert!(qr_provider("qq_wx").is_some());
        assert!(qr_provider("kuwo").is_none());
    }

    #[test]
    fn choices_table_covers_all_seven_sources() {
        for s in SOURCES {
            assert!(choices_for(s).is_some(), "missing choices for {s}");
            assert!(!choices_for(s).unwrap_or_default().is_empty());
        }
        assert!(choices_for("soda").is_none());
    }
}
