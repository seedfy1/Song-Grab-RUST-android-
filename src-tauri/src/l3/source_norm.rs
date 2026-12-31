//! source 字段归一化判定：只做四字段齐备与同源判定，不识别具体平台名。
//! 具体平台名由 L1 上游给出；本层不写具体源名字面量到类型 / 分支。

use crate::l0::dto::SourceDto;

/// 四字段齐备才算完整；缺就登记，不补造。
pub fn is_complete(source: &SourceDto) -> bool {
    !source.platform.is_empty()
        && !source.canonical_url.is_empty()
        && !source.source_id.is_empty()
        && !source.fetched_at.is_empty()
}

/// 列出缺失字段名（稳定标签，不含具体源名）。
pub fn missing_fields(source: &SourceDto) -> &'static [&'static str] {
    const ALL: [&str; 4] = ["platform", "canonical_url", "source_id", "fetched_at"];
    let flags = [
        source.platform.is_empty(),
        source.canonical_url.is_empty(),
        source.source_id.is_empty(),
        source.fetched_at.is_empty(),
    ];
    for (i, flag) in flags.iter().enumerate() {
        if !flag {
            continue;
        }
        return match i {
            0 => &ALL[0..1],
            1 => &ALL[1..2],
            2 => &ALL[2..3],
            _ => &ALL[3..4],
        };
    }
    &ALL[0..0]
}

/// 同源判定：平台与源 ID 都相同才同源；不同源不互通。
pub fn same_origin(a: &SourceDto, b: &SourceDto) -> bool {
    a.platform == b.platform && a.source_id == b.source_id
}

/// 两侧来源是否可互通：任一侧缺失都不互通（缺字段登记，不伪造）。
pub fn can_share(a: Option<&SourceDto>, b: Option<&SourceDto>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => is_complete(x) && is_complete(y) && same_origin(x, y),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // fixture：测试用具体平台名，非测试代码/类型/分支中无源名字面量。
    fn complete(platform: &str, id: &str) -> SourceDto {
        SourceDto {
            platform: platform.to_owned(),
            canonical_url: format!("https://example.test/{id}"),
            source_id: id.to_owned(),
            fetched_at: "2026-12-18T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn complete_source_passes() {
        let s = complete("netease", "sid-1"); // fixture
        assert!(is_complete(&s));
        assert!(missing_fields(&s).is_empty());
    }

    #[test]
    fn missing_field_is_registered() {
        let mut s = complete("netease", "sid-1"); // fixture
        s.source_id.clear();
        assert!(!is_complete(&s));
        assert_eq!(missing_fields(&s), &["source_id"]);
    }

    #[test]
    fn same_origin_and_cross_origin() {
        let a = complete("netease", "sid-1"); // fixture
        let b = complete("netease", "sid-1"); // fixture
        let c = complete("bilibili", "BV1"); // fixture
        assert!(same_origin(&a, &b));
        assert!(!same_origin(&a, &c));
        assert!(can_share(Some(&a), Some(&b)));
        assert!(!can_share(Some(&a), Some(&c)));
        assert!(!can_share(Some(&a), None));
    }

    #[test]
    fn incomplete_source_cannot_share() {
        let mut a = complete("netease", "sid-1"); // fixture
        a.fetched_at.clear();
        let b = complete("netease", "sid-1"); // fixture
        assert!(!can_share(Some(&a), Some(&b)));
    }
}
