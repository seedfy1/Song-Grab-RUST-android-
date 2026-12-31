//! 作者判据：对齐 `songgrab_core.py` 的 `_same_person`（:367-387）、
//! `_artist_counts`（:390-409）、`_artist_count_of`（:412-420），以及旧测试
//! `tests/test_pick.py:141-186` 的 `_mainstream` 断言。

use super::normalize::normalize;

/// 两个已 normalize 的作者名是否同一人（繁简/异体差异）。
///
/// 长度相同、最多差 1 字、且长度 ≥3 才算同一人；2 字名不合并，
/// 避免「王菲/王非」这类误并。
pub fn same_person(n1: &str, n2: &str) -> bool {
    if n1.is_empty() || n2.is_empty() {
        return false;
    }
    if n1 == n2 {
        return true;
    }
    let a: Vec<char> = n1.chars().collect();
    let b: Vec<char> = n2.chars().collect();
    if a.len() != b.len() || a.len() < 3 {
        return false;
    }
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count() <= 1
}

/// 曲库里每个作者（合并繁简/异体后）有多少条记录。
/// 输入元素为旧接口 `(artist, source, duration)` 三元组。
pub fn artist_counts(mus: &[(String, String, i64)]) -> Vec<(String, usize)> {
    let mut groups: Vec<(String, usize)> = Vec::new();
    for (a, _s, _d) in mus {
        if a.is_empty() {
            continue;
        }
        let n = normalize(a);
        if n.is_empty() {
            continue;
        }
        let mut merged = false;
        for (rep, cnt) in groups.iter_mut() {
            if same_person(rep, &n) {
                *cnt += 1;
                merged = true;
                break;
            }
        }
        if !merged {
            groups.push((n, 1));
        }
    }
    groups
}

/// 某作者在 `artist_counts` 结果里的条数（含繁简/异体合并）。
pub fn artist_count_of(name: &str, counts: &[(String, usize)]) -> usize {
    let n = normalize(name);
    if n.is_empty() {
        return 0;
    }
    for (rep, cnt) in counts {
        if same_person(rep, &n) {
            return *cnt;
        }
    }
    0
}

/// 旧测试 `tests/test_pick.py:162-168` 的内联 `_mainstream` 判据：
/// 标题作者条数 ≥ 2 且 ≥ 众数簇内主导作者条数（且簇内有作者）。
pub fn mainstream(
    title_artist: &str,
    mus_all: &[(String, String, i64)],
    mode: &[(String, String, i64)],
) -> bool {
    let counts = artist_counts(mus_all);
    let t = artist_count_of(title_artist, &counts);
    let mc = artist_counts(mode);
    let dom = mc.iter().map(|(_, c)| *c).max().unwrap_or(0);
    t >= 2 && dom > 0 && t >= dom
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mus(items: &[(&str, &str, i64)]) -> Vec<(String, String, i64)> {
        items
            .iter()
            .map(|(a, s, d)| (a.to_string(), s.to_string(), *d))
            .collect()
    }

    #[test]
    fn same_person_identical() {
        assert!(same_person("张国荣", "张国荣"));
    }

    #[test]
    fn same_person_traditional_variant() {
        assert!(same_person(&normalize("張國榮"), &normalize("张国荣")));
    }

    #[test]
    fn same_person_missing_char_variant() {
        assert!(same_person(&normalize("聞人听書_"), &normalize("闻人听书_")));
    }

    #[test]
    fn same_person_two_char_no_merge() {
        assert!(!same_person("王菲", "王非"));
    }

    #[test]
    fn same_person_two_diff_no_merge() {
        assert!(!same_person("张三丰", "张四平"));
    }

    #[test]
    fn artist_count_traditional_merged() {
        let data = mus(&[
            ("聞人聽書_", "apple_hk", 208),
            ("闻人听书_", "netease", 208),
            ("聞人听書_", "apple_tw", 208),
            ("闻人听書_", "apple_jp", 208),
            ("Cindy Dong", "apple_tw", 150),
            ("Cindy Dong", "apple_hk", 150),
            ("Cindy Dong", "apple_jp", 150),
        ]);
        let cnt = artist_counts(&data);
        assert_eq!(artist_count_of("闻人听書_", &cnt), 4);
    }

    #[test]
    fn artist_count_unmerged() {
        let data = mus(&[
            ("聞人聽書_", "apple_hk", 208),
            ("闻人听书_", "netease", 208),
            ("聞人听書_", "apple_tw", 208),
            ("闻人听書_", "apple_jp", 208),
            ("Cindy Dong", "apple_tw", 150),
            ("Cindy Dong", "apple_hk", 150),
            ("Cindy Dong", "apple_jp", 150),
        ]);
        let cnt = artist_counts(&data);
        assert_eq!(artist_count_of("Cindy Dong", &cnt), 3);
    }

    #[test]
    fn artist_count_missing() {
        let data = mus(&[("某人某", "netease", 200)]);
        let cnt = artist_counts(&data);
        assert_eq!(artist_count_of("某人", &cnt), 0);
    }

    #[test]
    fn mainstream_mayday_true() {
        assert!(mainstream(
            "五月天",
            &mus(&[
                ("五月天", "netease", 261),
                ("五月天", "netease", 269),
                ("苏晚星", "netease", 208),
            ]),
            &mus(&[("苏晚星", "netease", 208)]),
        ));
    }

    #[test]
    fn mainstream_wenren_true() {
        let all = mus(&[
            ("聞人聽書_", "apple_hk", 208),
            ("闻人听书_", "netease", 208),
            ("聞人听書_", "apple_tw", 208),
            ("闻人听書_", "apple_jp", 208),
            ("Cindy Dong", "apple_tw", 150),
            ("Cindy Dong", "apple_hk", 150),
            ("Cindy Dong", "apple_jp", 150),
        ]);
        let mode = mus(&[
            ("Cindy Dong", "apple_tw", 150),
            ("Cindy Dong", "apple_hk", 150),
            ("Cindy Dong", "apple_jp", 150),
        ]);
        assert!(mainstream("闻人听書_", &all, &mode));
    }

    #[test]
    fn mainstream_wubai_false() {
        let mut all = Vec::new();
        for _ in 0..5 {
            all.push(("陈淑桦".to_string(), "netease".to_string(), 246i64));
        }
        for _ in 0..4 {
            all.push(("伍佰".to_string(), "netease".to_string(), 226i64));
        }
        let mode = all[..5].to_vec();
        assert!(!mainstream("伍佰", &all, &mode));
    }

    #[test]
    fn mainstream_xiaoafeng_false() {
        let mut all = Vec::new();
        for _ in 0..6 {
            all.push(("陈瑞".to_string(), "netease".to_string(), 307i64));
        }
        all.push(("小阿枫".to_string(), "apple_hk".to_string(), 238));
        all.push(("小阿枫".to_string(), "apple_tw".to_string(), 245));
        let mode = all[..6].to_vec();
        assert!(!mainstream("小阿枫", &all, &mode));
    }

    #[test]
    fn mainstream_single_false() {
        assert!(!mainstream(
            "某人",
            &mus(&[("某人", "netease", 200)]),
            &mus(&[("某人", "netease", 200)]),
        ));
    }
}
