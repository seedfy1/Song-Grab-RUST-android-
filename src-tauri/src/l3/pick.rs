//! 选片判据：对齐 `songgrab_core.py` 的 `pick_card`（:1910-2157）、`_priority_hit`
//! （:1526-1542）与 `tests/test_pick.py`、`tests/test_l51_pick_guards.py` 的选片断言。
//!
//! 本层不改 L0 `SongDto`；判据用 L3 内部最小判定结构 [`JudgeCard`] 承接。
//! `known_bad_active` 在迁移层没有对应状态：调用方把已确认的 bad bvid 传入
//! `known_bad_bvids`，命中即按旧规则 ×0.5，不读全局、不写流水。

use std::collections::HashSet;

use super::normalize::normalize;
use super::score::{
    album_like, artist_mismatch, clip_factor, cover_kind, has_karaoke, has_long_title, has_reaction,
    oral_matches, play_floor, release_terms, shell_of, tag_score, title_blocked, title_score,
    up_score, JudgeCard,
};
use super::text::match_rank;

pub use super::score::JudgeCard as PickCard;

#[derive(Debug, Clone)]
pub struct PickOptions {
    pub min_play: i64,
    pub min_dur: f64,
    pub max_dur: f64,
    /// None 等价旧 `DEFAULT_PRIORITY`（空表）；Some 按给定顺序。
    pub priority_words: Option<Vec<String>>,
    pub strict_music: bool,
    pub ignore_play: bool,
    pub artist: String,
    pub exclude: Vec<String>,
    pub ref_dur: f64,
    pub known_artists: Vec<String>,
    pub canonical_artist: Option<String>,
    pub pool_n: usize,
    pub allow_cover: bool,
    pub explicit_kind: String,
    pub known_bad_bvids: Vec<String>,
}

impl Default for PickOptions {
    fn default() -> Self {
        Self {
            min_play: 1,
            min_dur: 50.0,
            max_dur: 720.0,
            priority_words: None,
            strict_music: true,
            ignore_play: false,
            artist: String::new(),
            exclude: Vec::new(),
            ref_dur: 0.0,
            known_artists: Vec::new(),
            canonical_artist: None,
            pool_n: 10,
            allow_cover: false,
            explicit_kind: String::new(),
            known_bad_bvids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PickResult {
    pub card: Option<JudgeCard>,
    pub reason: String,
    pub top: Vec<JudgeCard>,
    pub pool: Vec<JudgeCard>,
    pub scores: Vec<(String, f64)>,
}

impl PickResult {
    fn fail(reason: impl Into<String>) -> Self {
        Self { card: None, reason: reason.into(), top: Vec::new(), pool: Vec::new(), scores: Vec::new() }
    }
    fn fail_with_pool(reason: impl Into<String>, mut above: Vec<JudgeCard>, pool_n: usize) -> Self {
        above.sort_by_key(|a| std::cmp::Reverse(a.play));
        let pool = above.into_iter().take(pool_n).collect();
        Self { card: None, reason: reason.into(), top: Vec::new(), pool, scores: Vec::new() }
    }
    fn ok(card: JudgeCard, reason: impl Into<String>, top: Vec<JudgeCard>, pool: Vec<JudgeCard>, scores: Vec<(String, f64)>) -> Self {
        Self { card: Some(card), reason: reason.into(), top, pool, scores }
    }
}

fn fmt_num(v: f64) -> String {
    if (v - v.round()).abs() < f64::EPSILON {
        format!("{}", v.round() as i64)
    } else {
        format!("{}", v)
    }
}

/// 旧 `_priority_hit`：含正则符号（`|()[]{}*+?^$\`）按正则，否则普通文字包含。
///
/// 迁移层零新增 crate（无 regex）；本实现支持普通文字包含与纯 `a|b|c` 交替，
/// 其余带正则元字符的词条按普通文字包含退化，登记为残余（不宣布等价）。
pub(crate) fn priority_hit(pattern: &str, title: &str) -> bool {
    let p = pattern.trim();
    if p.is_empty() {
        return false;
    }
    let low_title = title.to_lowercase();
    const META: &str = "|()[]{}*+?^$\\";
    if !p.chars().any(|c| META.contains(c)) {
        return low_title.contains(&p.to_lowercase());
    }
    if p.chars().all(|c| c == '|' || (!META.contains(c) && !c.is_whitespace())) {
        return p
            .split('|')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .any(|s| low_title.contains(&s.to_lowercase()));
    }
    low_title.contains(&p.to_lowercase())
}

/// 完整 `pick_card`：过滤 → 加权 → 排序 → 去重 → 优先词/高音质 → 选一。
pub fn pick_card(cards: &[JudgeCard], keyword: &str, opts: &PickOptions) -> PickResult {
    let default_words: Vec<String> = Vec::new();
    let words: &Vec<String> = opts.priority_words.as_ref().unwrap_or(&default_words);
    let words: Vec<&String> = words.iter().filter(|w| !w.trim().is_empty()).collect();

    let mut ranked: Vec<(&JudgeCard, u8)> = Vec::new();
    for c in cards {
        if c.title.is_empty() || opts.exclude.iter().any(|b| b == &c.bvid) {
            continue;
        }
        let r = match_rank(&c.title, keyword);
        if r > 0 {
            ranked.push((c, r));
        }
    }
    let relevant: Vec<&JudgeCard> = ranked.iter().map(|(c, _)| *c).collect();
    if relevant.is_empty() {
        return PickResult::fail("没有标题匹配的视频");
    }

    let mut musical: Vec<&JudgeCard> = relevant
        .iter()
        .filter(|c| !title_blocked(&c.title, opts.allow_cover))
        .copied()
        .collect();
    let de_oral: Vec<&JudgeCard> = musical
        .iter()
        .copied()
        .filter(|c| {
            let matched = oral_matches(&c.title);
            if matched.is_empty() {
                return true;
            }
            matched.iter().any(|w| keyword.contains(w.as_str()))
        })
        .collect();
    if !de_oral.is_empty() {
        musical = de_oral;
    } else if !musical.is_empty() {
        return PickResult::fail("候选池无正片（全是口语/情绪号标题）");
    }

    let de_shell: Vec<&JudgeCard> = musical
        .iter()
        .copied()
        .filter(|c| {
            !shell_of(
                &c.title,
                keyword,
                &opts.known_artists,
                release_terms(&opts.explicit_kind),
            )
        })
        .collect();
    if !de_shell.is_empty() {
        musical = de_shell;
    } else if !musical.is_empty() {
        return PickResult::fail("候选池无正片（全是鬼畜/二创壳）");
    }

    let de_talk: Vec<&JudgeCard> = musical
        .iter()
        .copied()
        .filter(|c| !has_reaction(&c.title))
        .collect();
    if !de_talk.is_empty() {
        musical = de_talk;
    }

    if opts.explicit_kind != "karaoke" && opts.explicit_kind != "instr" {
        let de_inst: Vec<&JudgeCard> = musical
            .iter()
            .copied()
            .filter(|c| !has_karaoke(&c.title))
            .collect();
        if !de_inst.is_empty() {
            musical = de_inst;
        }
    }
    if musical.is_empty() {
        return PickResult::fail("匹配结果都不是歌曲视频");
    }

    let mut long_enough: Vec<&JudgeCard> = if opts.min_dur > 0.0 {
        let kept: Vec<&JudgeCard> = musical
            .iter()
            .copied()
            .filter(|c| c.duration == 0.0 || c.duration >= opts.min_dur)
            .collect();
        if kept.is_empty() {
            return PickResult::fail(format!("匹配视频都短于 {}s", fmt_num(opts.min_dur)));
        }
        kept
    } else {
        musical
    };
    if opts.max_dur > 0.0 {
        long_enough.retain(|c| c.duration == 0.0 || c.duration <= opts.max_dur);
        if long_enough.is_empty() {
            return PickResult::fail(format!("匹配视频都长于 {}s", fmt_num(opts.max_dur)));
        }
    }

    let pool: Vec<&JudgeCard> = long_enough.clone();
    let music_factor = |c: &JudgeCard| -> f64 {
        if !opts.strict_music {
            1.0
        } else if c.from_music {
            1.5
        } else {
            1.0
        }
    };

    let mut above: Vec<&JudgeCard> = if opts.ignore_play {
        pool
    } else {
        let kept: Vec<&JudgeCard> = pool.into_iter().filter(|c| c.play >= opts.min_play).collect();
        if kept.is_empty() {
            return PickResult::fail(format!(
                "匹配视频播放量不足 {}w",
                fmt_num(opts.min_play as f64 / 10000.0)
            ));
        }
        kept
    };

    let without_album: Vec<&JudgeCard> = above
        .iter()
        .copied()
        .filter(|c| !album_like(c))
        .collect();
    if without_album.is_empty() {
        return PickResult::fail_with_pool(
            "只搜到专辑/合集，未找到单曲",
            above.iter().map(|c| (*c).clone()).collect(),
            opts.pool_n,
        );
    }
    above = without_album;

    if opts.ref_dur > 0.0 {
        let keep: Vec<&JudgeCard> = above
            .iter()
            .copied()
            .filter(|c| c.duration == 0.0 || c.duration >= opts.ref_dur * 0.65)
            .collect();
        if keep.is_empty() {
            return PickResult::fail_with_pool(
                "候选池无正片（只剩切片/片段）",
                above.iter().map(|c| (*c).clone()).collect(),
                opts.pool_n,
            );
        }
        above = keep;
    }
    if opts.ref_dur > 0.0 {
        let keep: Vec<&JudgeCard> = above
            .iter()
            .copied()
            .filter(|c| {
                !(c.duration > opts.ref_dur * 1.6
                    && (c.duration > 900.0
                        || has_long_title(&c.title)
                        || has_karaoke(&c.title)))
            })
            .collect();
        if !keep.is_empty() {
            above = keep;
        }
    }

    let kinds: Vec<(String, u8)> = above
        .iter()
        .map(|c| (c.bvid.clone(), cover_kind(c, &opts.known_artists, opts.allow_cover)))
        .collect();
    let kind_of = |bvid: &str| -> u8 {
        kinds.iter().find(|(b, _)| b == bvid).map(|(_, k)| *k).unwrap_or(0)
    };
    if !kinds.is_empty() && kinds.iter().all(|(_, k)| *k == 2) {
        return PickResult::fail_with_pool(
            "候选池无正片（全是翻唱/器乐改编）",
            above.iter().map(|c| (*c).clone()).collect(),
            opts.pool_n,
        );
    }

    let release = release_terms(&opts.explicit_kind);
    let artist = opts.artist.as_str();
    let title_weight = |c: &JudgeCard| -> f64 {
        let clip = clip_factor(c.duration, opts.ref_dur);
        let ts = title_score(c, artist, clip < 1.0, release, keyword);
        if clip < 1.0 {
            return ts * clip;
        }
        if super::score::emotion_title(&c.title) {
            return ts * 0.6;
        }
        ts
    };
    let score_of = |c: &JudgeCard| -> f64 {
        let videos_factor = if c.videos > 1 { 0.8 } else { 1.0 };
        let mut s = 1.0
            * play_floor(c.play)
            * tag_score(c)
            * title_weight(c)
            * videos_factor
            * up_score(&c.author, artist)
            * music_factor(c)
            * (if artist_mismatch(&c.title, artist, keyword) { 0.5 } else { 1.0 });
        if kind_of(&c.bvid) == 1 {
            s *= 0.45;
        }
        if !opts.known_artists.is_empty() {
            let tn = normalize(&c.title);
            let upn = normalize(&c.author);
            let tn_low = c.title.to_lowercase();
            let has_neg = tn_low.contains("cover")
                || c.title.contains("翻唱")
                || c.title.contains("翻自")
                || c.title.contains("翻弹")
                || tn_low.contains("dj")
                || tn_low.contains("live")
                || c.title.contains("改编");
            for a in &opts.known_artists {
                if a.is_empty() {
                    continue;
                }
                let an = normalize(a);
                if an.chars().count() < 2 || !tn.contains(&an) {
                    continue;
                }
                if let Some(canon) = &opts.canonical_artist {
                    if traverse_canonical(canon, &an) {
                        break;
                    }
                }
                let hits = [
                    !upn.is_empty() && upn.contains(&an),
                    c.from_music,
                    !has_neg,
                ]
                .iter()
                .filter(|b| **b)
                .count();
                if hits >= 2 {
                    s *= 1.15;
                }
                break;
            }
        }
        if opts.known_bad_bvids.iter().any(|b| b == &c.bvid) {
            s *= 0.5;
        }
        s
    };
    let scores: Vec<(String, f64)> = above
        .iter()
        .map(|c| (c.bvid.clone(), score_of(c)))
        .collect();
    let sc_of = |bvid: &str| -> f64 {
        scores
            .iter()
            .find(|(b, _)| b == bvid)
            .map(|(_, s)| *s)
            .unwrap_or(0.0)
    };

    let rel_words: Vec<String> = release.iter().map(|w| w.to_lowercase()).collect();
    let rel_of = |c: &JudgeCard| -> i64 {
        if rel_words.is_empty() {
            0
        } else {
            let low = c.title.to_lowercase();
            if rel_words.iter().any(|w| low.contains(w)) {
                1
            } else {
                0
            }
        }
    };

    above.sort_by(|a, b| {
        let ka = (
            if kind_of(&a.bvid) == 2 { 0 } else { 1 },
            rel_of(a),
            sc_of(&a.bvid),
            a.play,
        );
        let kb = (
            if kind_of(&b.bvid) == 2 { 0 } else { 1 },
            rel_of(b),
            sc_of(&b.bvid),
            b.play,
        );
        kb.partial_cmp(&ka).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut deduped: Vec<&JudgeCard> = Vec::new();
    for c in above {
        let key = (normalize(&c.author), normalize(&c.title));
        if seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        deduped.push(c);
    }
    above = deduped;
    if above.is_empty() {
        return PickResult::fail("匹配结果都不是歌曲视频");
    }

    for w in words {
        let group: Vec<&JudgeCard> = above
            .iter()
            .copied()
            .filter(|c| priority_hit(w, &c.title))
            .collect();
        if !group.is_empty() {
            let first = group[0];
            let mut pool_cards: Vec<JudgeCard> = vec![first.clone()];
            pool_cards.extend(
                above
                    .iter()
                    .filter(|c| c.bvid != first.bvid)
                    .take(opts.pool_n.saturating_sub(1))
                    .map(|c| (*c).clone()),
            );
            let top = above.iter().take(5).map(|c| (*c).clone()).collect();
            let scores_out: Vec<(String, f64)> = pool_cards
                .iter()
                .map(|c| (c.bvid.clone(), sc_of(&c.bvid)))
                .collect();
            return PickResult::ok(
                first.clone(),
                format!("命中优先词「{}」", w),
                top,
                pool_cards,
                scores_out,
            );
        }
    }

    let hires_pool: Vec<&JudgeCard> = above
        .iter()
        .copied()
        .filter(|c| {
            c.from_music
                && super::score::TITLE_HIRES
                    .iter()
                    .any(|k| c.title.to_lowercase().contains(k))
        })
        .collect();
    if !hires_pool.is_empty()
        && sc_of(&hires_pool[0].bvid) >= sc_of(&above[0].bvid) * 0.25
    {
        let first = hires_pool[0];
        let mut pool_cards: Vec<JudgeCard> = vec![first.clone()];
        pool_cards.extend(
            above
                .iter()
                .filter(|c| c.bvid != first.bvid)
                .take(opts.pool_n.saturating_sub(1))
                .map(|c| (*c).clone()),
        );
        let top = above.iter().take(5).map(|c| (*c).clone()).collect();
        let scores_out: Vec<(String, f64)> = pool_cards
            .iter()
            .map(|c| (c.bvid.clone(), sc_of(&c.bvid)))
            .collect();
        return PickResult::ok(
            first.clone(),
            "高音质（Hi-Res/无损）",
            top,
            pool_cards,
            scores_out,
        );
    }

    let first = above[0];
    let top = above.iter().take(5).map(|c| (*c).clone()).collect();
    let pool_cards: Vec<JudgeCard> = above.iter().take(opts.pool_n).map(|c| (*c).clone()).collect();
    let scores_out: Vec<(String, f64)> = pool_cards
        .iter()
        .map(|c| (c.bvid.clone(), sc_of(&c.bvid)))
        .collect();
    PickResult::ok(first.clone(), "加权得分最高", top, pool_cards, scores_out)
}

fn traverse_canonical(canonical: &str, an: &str) -> bool {
    normalize(canonical) != an
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l3::score::JudgeCard;

    fn card(title: &str, play: i64, dur: f64, author: &str, music: bool) -> JudgeCard {
        JudgeCard {
            bvid: format!("BV1{:010}", title.len()),
            title: title.to_string(),
            play,
            duration: dur,
            author: author.to_string(),
            from_music: music,
            tags: String::new(),
            videos: 1,
        }
    }

    fn card_bv(bv: &str, title: &str, play: i64, dur: f64, author: &str, music: bool) -> JudgeCard {
        JudgeCard {
            bvid: bv.to_string(),
            title: title.to_string(),
            play,
            duration: dur,
            author: author.to_string(),
            from_music: music,
            tags: String::new(),
            videos: 1,
        }
    }

    #[test]
    fn pick_priority_hi_res_beats_plain() {
        let cards = vec![
            card("百万级装备听《X》Hi-Res", 300000, 220.0, "某UP", true),
            card("普通搬运 X", 900000, 220.0, "某UP", true),
        ];
        let r = pick_card(&cards, "X", &PickOptions::default());
        assert!(r.card.unwrap().title.starts_with("百万级装备听"));
    }

    #[test]
    fn pick_no_priority_highest_play() {
        let cards = vec![
            card("普通搬运 X", 900000, 220.0, "某UP", true),
            card("另一个 X", 500000, 220.0, "某UP", true),
        ];
        let r = pick_card(&cards, "X", &PickOptions::default());
        assert_eq!(r.card.unwrap().play, 900000);
    }

    #[test]
    fn pick_custom_priority_order() {
        let cards = vec![
            card("【本家投稿】X", 500000, 220.0, "某UP", true),
            card("百万级录音棚听《X》", 300000, 220.0, "某UP", true),
        ];
        let opts = PickOptions {
            priority_words: Some(vec!["百万级录音棚听".to_string(), "本家".to_string()]),
            ..Default::default()
        };
        let r = pick_card(&cards, "X", &opts);
        assert!(r.card.unwrap().title.starts_with("百万级录音棚听"));
    }

    #[test]
    fn pick_empty_priority_degrades_play() {
        let cards = vec![
            card("【本家投稿】X", 500000, 220.0, "某UP", true),
            card("百万级录音棚听《X》", 300000, 220.0, "某UP", true),
        ];
        let opts = PickOptions { priority_words: Some(Vec::new()), ..Default::default() };
        let r = pick_card(&cards, "X", &opts);
        assert_eq!(r.card.unwrap().play, 500000);
    }

    #[test]
    fn pick_filter_cover_rejected() {
        let cards = vec![card("X 翻唱", 900000, 220.0, "某UP", true)];
        let r = pick_card(&cards, "X", &PickOptions::default());
        assert!(r.card.is_none());
    }

    #[test]
    fn pick_filter_tutorial_rejected() {
        let cards = vec![card("X 教程", 900000, 220.0, "某UP", true)];
        let r = pick_card(&cards, "X", &PickOptions::default());
        assert!(r.card.is_none());
    }

    #[test]
    fn pick_min_play_threshold() {
        let cards = vec![card("X", 5000, 220.0, "某UP", true)];
        let opts = PickOptions { min_play: 10000, ..Default::default() };
        let r = pick_card(&cards, "X", &opts);
        assert!(r.card.is_none());
    }

    #[test]
    fn pick_min_dur_threshold() {
        let cards = vec![card("X", 100000, 30.0, "某UP", true)];
        let opts = PickOptions { min_dur: 90.0, ..Default::default() };
        let r = pick_card(&cards, "X", &opts);
        assert!(r.card.is_none());
    }

    #[test]
    fn pick_relevance_threshold() {
        let cards = vec![card("完全无关", 900000, 220.0, "某UP", true)];
        let r = pick_card(&cards, "X", &PickOptions::default());
        assert!(r.card.is_none());
    }

    #[test]
    fn pick_min_play_zero_unlimited() {
        let cards = vec![card("X", 1000, 220.0, "某UP", true)];
        let opts = PickOptions { min_play: 0, ..Default::default() };
        let r = pick_card(&cards, "X", &opts);
        assert!(r.card.is_some());
    }

    #[test]
    fn pick_artist_mismatch_demoted() {
        let him = card_bv("BV1xxxxxaaa", "某歌 - 李四", 500000, 220.0, "甲UP", true);
        let ok = card_bv("BV1xxxxxbbb", "某歌", 50000, 220.0, "乙UP", true);
        let opts = PickOptions { artist: "张三".to_string(), ..Default::default() };
        let r = pick_card(&[him.clone(), ok.clone()], "某歌", &opts);
        assert_eq!(r.card.unwrap().bvid, "BV1xxxxxbbb");
    }

    #[test]
    fn pick_artist_empty_short_circuit() {
        let him = card_bv("BV1xxxxxaaa", "某歌 - 李四", 500000, 220.0, "甲UP", true);
        let ok = card_bv("BV1xxxxxbbb", "某歌", 50000, 220.0, "乙UP", true);
        let opts = PickOptions { artist: String::new(), ..Default::default() };
        let r = pick_card(&[him.clone(), ok.clone()], "某歌", &opts);
        assert_eq!(r.card.unwrap().bvid, "BV1xxxxxaaa");
    }
}
