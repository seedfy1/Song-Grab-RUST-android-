//! 打分判据：对齐 `songgrab_core.py` 的 `_clip_factor`（:451-455）、`_play_floor`
//! （:458-473）、`title_score`（:1703-1763）、`up_score`（:1766-1783）、
//! `album_like`（:1786-1799）、`tag_score`（:1802-1821）、`lyric_like`（:1837-1853）、
//! `artist_mismatch`（:1868-1907）、`_cover_kind`（:545-578）、`_shell_of`（:590-616）、
//! `_emotion_title`（:476-497）、`wl_blocked`（:3560-3568）与 `split_version_hint`（:1656）。

use super::normalize::normalize;
use super::text::{book_count, contains_word_ci, count_word_ci, strip_quote_spans, strip_tag_blocks};

/// L3 层最小判定结构：不改 L0 `/SongDto`，只承接旧 `Card` 的判据字段。
#[derive(Debug, Clone, Default)]
pub struct JudgeCard {
    pub bvid: String,
    pub title: String,
    pub play: i64,
    pub duration: f64,
    pub author: String,
    pub from_music: bool,
    pub tags: String,
    pub videos: u32,
}

pub(crate) const TITLE_DOWN_STRONG: &[&str] = &[
    "歌单", "playlist", "循环", "原曲：", "原曲:", "翻弹", "纯享", "片段", "试听", "off vocal",
    "インスト", "伴奏", "动态歌词", "歌词排版", "歌词版", "歌词向", "歌词mv", "歌词视频",
];
pub(crate) const TITLE_DOWN_MILD: &[&str] = &["remix", "リミックス", "live", "现场", "演唱会"];
pub(crate) const TITLE_EVENT: &[&str] = &[
    "生日会", "生日演唱会", "生放", "周年", "音乐节", "跨年", "巡演", "路演", "商演", "见面会",
    "歌友会", "livehouse", "concert", "tour", "bml", "线上演唱会", "online live",
];
pub(crate) const TITLE_UP_WORDS: &[&str] = &["官方", "完整版", "无损", "hi-res", "原声", "本家"];
pub(crate) const TITLE_HIRES: &[&str] = &["hi-res", "hires", "无损", "高音质", "母带", "lossless"];
pub(crate) const TITLE_COVER: &[&str] = &["cover", "翻唱", "翻自"];
pub(crate) const TITLE_EDIT: &[&str] = &["剪辑", "卡点", "踩点", "燃向", "回忆向", "amv", "mad", "mmd", "pv向"];
pub(crate) const TITLE_AI: &[&str] = &["ai翻唱", "ai cover", "aicover", "sovits", "rvc", "ai孙燕姿", "ai周杰伦"];
pub(crate) const TITLE_FX: &[&str] = &["8d", "环绕", "加速版", "减速版", "变速", "降调", "升调", "dj版", "慢摇", "蹦迪", "电音版"];
pub(crate) const TITLE_PAY: &[&str] = &["充电专属", "大会员", "付费", "会员专享"];
pub(crate) const TITLE_INSTR: &[&str] = &[
    "古筝", "钢琴", "小提琴", "大提琴", "吉他", "二胡", "笛子", "琵琶", "陶笛", "卡林巴", "口琴",
    "萨克斯", "架子鼓", "演奏", "翻奏", "弹出", "乐器", "编曲", "改编", "混音", "八音盒", "钢琴版",
    "吉他版", "纯音乐版", "piano", "instrumental", "贝斯", "电吉他", "贝斯翻奏", "鼓谱", "乐谱",
    "谱", "太鼓", "鼓", "打击乐", "唢呐", "手风琴", "长笛", "竖笛", "黑管", "圆号", "小号",
    "双排键", "电子琴", "电钢琴", "电风琴", "管风琴", "合成器", "口风琴", "长号", "中提琴",
    "单簧管", "双簧管", "大管",
];
pub(crate) const TITLE_ALBUM: &[&str] = &["专辑", "album", "全专", "全碟", "完整专辑", "曲目", "收录于", "首播", "试听碟"];
pub(crate) const UP_PLAYER: &[&str] = &[
    "animenz", "animenzzz", "演奏", "四重奏", "乐团", "钢琴家", "小提琴家", "贝斯", "电吉他",
    "鼓手", "鼓谱", "扒谱", "翻谱", "指弹", "太鼓", "双排键", "电子琴", "管风琴", "合成器",
];
pub(crate) const UP_COVER: &[&str] = &["儿童合唱团", "合唱团", "童声", "翻唱", "cover"];
pub(crate) const OFFICIAL_HINT: &[&str] = &["官方", "原版", "本家", "official", "频道"];
pub(crate) const UP_COUNTERFEIT: &[&str] = &["un", "not", "fake", "pseudo", "imitation"];
pub(crate) const UP_MOVER: &[&str] = &["搬运", "合集", "音乐站", "歌单", "电台", "音乐库", "精选"];
pub(crate) const SHELL_TECH: &[&str] = &[
    "4k", "8k", "60fps", "1080", "720", "hi-res", "hires", "无损", "高清", "超清", "修复",
    "官方", "原版", "本家", "完整版", "纯享", "现场", "live", "mv", "pv", "中字", "字幕", "双语",
    "钢琴", "古筝", "吉他", "小提琴", "二胡", "演奏",
];
pub(crate) const TAG_UP: &[&str] = &["bgm", "ost", "原创音乐", "游戏音乐", "电音", "无损", "hi-res", "hires", "纯音乐", "ep"];
pub(crate) const TAG_DOWN: &[&str] = &["鬼畜", "搞笑", "沙雕", "漫展", "vlog", "生活记录", "解说", "实况", "攻略", "直播", "反应", "吐槽", "翻唱"];
pub(crate) const DASH_TECH_WORDS: &[&str] = &[
    "res", "hi", "hires", "lossless", "flac", "aac", "mp3", "wav", "sq", "hq", "bit", "khz",
    "kbps", "fps", "hd", "uhd", "k", "4k", "8k", "2k", "1080p", "720p", "2160p", "60fps", "30fps",
    "mv", "pv", "live", "ost", "bgm", "ep", "demo", "remix", "ver", "官方", "高清", "无损",
    "完整版", "高音质", "字幕", "中字", "动态歌词", "纯享", "双语字幕", "搬运", "合集", "精选",
    "原声", "伴奏", "纯音乐",
];
pub(crate) const WL_BLOCK_TERMS: &[&str] = &[
    "合唱", "合唱版", "三人合唱", "多人合唱", "大合唱", "万人合唱", "接力合唱", "接龙", "全员合唱",
    "群星", "分声部", "多声部", "三声部", "混声合唱", "轮唱", "和声", "伴唱", "阿卡贝拉", "无伴奏",
    "纯人声", "单人阿卡贝拉", "翻唱", "翻唱版", "男声版", "女声版", "童声版", "戏腔版", "升key",
    "降key", "变速", "加速", "清唱", "试唱", "纯享版", "现场版", "舞台版", "演唱会", "演唱会版",
    "Live版本", "live版", "导师互唱", "改编", "重编曲", "混音", "填词", "中文填词", "翻填", "空耳",
    "串烧", "组曲", "重置版", "伴奏", "消音", "纯音乐", "无人声", "卡拉OK", "调教", "声库",
    "AI翻唱", "AI音乐", "鬼畜调教", "音MAD", "人力VOCALOID", "演奏", "钢琴版", "指弹", "民乐版",
    "古筝", "纯器乐",
];
pub(crate) const WL_BLOCK_ASCII: &[&str] = &["cover", "demo", "mashup", "ace", "diffsinger", "mmd"];

pub(crate) const SING_LEAD: &[&str] = &["听完", "听了", "听", "看完", "看", "让", "由", "被", "请", "跟", "和", "与", "当"];
pub(crate) const REACTION_WORDS: &[&str] = &[
    "反应", "reaction", "吐槽", "点评", "解析", "解说", "盘点", "听后感", "为啥", "为什么", "冷知识",
    "知识", "秘闻", "揭秘", "科普", "冷门", "涨知识", "爆火", "突然火", "访谈", "采访", "杂谈", "测评",
    "评测", "赏析", "乐评", "速学", "教学", "教程", "开课", "逐句", "歌词分解",
];
pub(crate) const ORAL_WORDS: &[&str] = &[
    "我想", "我觉得", "我认为", "你知道吗", "你们知道", "应该是", "其实是", "明明是", "到底", "居然",
    "竟然", "原来", "据说", "讲讲", "聊聊", "说说",
];
pub(crate) const EXPLICIT_RELEASE_TERMS: &[&str] = &[
    "伴奏", "卡拉ok", "karaoke", "消音", "instrumental", "off vocal", "インスト",
];
pub(crate) const EXPLICIT_RELEASE_REMIX: &[&str] = &["remix", "リミックス", "混音", "改编"];
pub(crate) const EXPLICIT_RELEASE_LIVE: &[&str] = &["live", "现场", "演唱会"];
pub(crate) const EXPLICIT_RELEASE_FX: &[&str] = &[
    "加速版", "减速版", "变速", "降调", "升调", "dj版", "8d", "慢摇", "蹦迪", "电音版",
];

/// `_clip_factor(duration, ref_dur)`：明显短于基准 → 0.4，否则 1.0。
pub fn clip_factor(duration: f64, ref_dur: f64) -> f64 {
    if ref_dur <= 0.0 || duration == 0.0 {
        return 1.0;
    }
    if duration < ref_dur * 0.65 {
        0.4
    } else {
        1.0
    }
}

/// `_play_floor(play)`：按播放量分档降权（不奖励）。
pub fn play_floor(play: i64) -> f64 {
    if play <= 0 {
        1.0
    } else if play < 1000 {
        0.45
    } else if play < 10000 {
        0.65
    } else {
        1.0
    }
}

/// `up_score(card, artist)`：UP 主名含作者名（且无冒充前缀）→ 1.10；搬运号 → 0.85。
pub fn up_score(author: &str, artist: &str) -> f64 {
    let a = normalize(artist);
    let up = normalize(author);
    if !a.is_empty() && !up.is_empty() && up.contains(&a) {
        let head = up.split_once(&a).map(|(h, _)| h).unwrap_or("");
        let head_trimmed = head.trim();
        if !UP_COUNTERFEIT.contains(&head_trimmed) {
            return 1.10;
        }
    }
    let low = author.to_lowercase();
    if UP_MOVER.iter().any(|k| low.contains(k)) {
        return 0.85;
    }
    1.0
}

/// `album_like(card)`：整张专辑/合集判据。
pub fn album_like(card: &JudgeCard) -> bool {
    let dur = card.duration;
    if dur > 25.0 * 60.0 {
        return true;
    }
    let low = card.title.to_lowercase();
    let has_album = TITLE_ALBUM.iter().any(|k| low.contains(k));
    if has_album && dur > 8.0 * 60.0 {
        return true;
    }
    card.videos > 1 && has_album
}

/// `tag_score(card)`：标签加权 0.85～1.15。
pub fn tag_score(card: &JudgeCard) -> f64 {
    let raw = card.tags.to_lowercase();
    if raw.is_empty() {
        return 1.0;
    }
    let tags: Vec<&str> = raw.split(',').map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
    let hit = |k: &str| -> bool {
        if k.chars().count() <= 3 {
            tags.contains(&k)
        } else {
            tags.iter().any(|t| t.contains(k))
        }
    };
    let up = TAG_UP.iter().filter(|k| hit(k)).count();
    let down = TAG_DOWN.iter().filter(|k| hit(k)).count();
    let score = 1.0 + (up.min(3) as f64) * 0.05 - (down.min(3) as f64) * 0.05;
    score.clamp(0.85, 1.15)
}

/// 白名单屏蔽词：标题命中合唱/翻唱/改编等 → 不享受白名单优先。
pub fn wl_blocked(title: &str) -> bool {
    let low = title.to_lowercase();
    if WL_BLOCK_TERMS.iter().any(|w| low.contains(&w.to_lowercase())) {
        return true;
    }
    for w in WL_BLOCK_ASCII {
        let word = w.to_lowercase();
        if ascii_letter_bounded(&low, &word) {
            return true;
        }
    }
    false
}

fn ascii_letter_bounded(hay_lower: &str, word: &str) -> bool {
    let hay: Vec<char> = hay_lower.chars().collect();
    let w: Vec<char> = word.chars().collect();
    let wlen = w.len();
    if wlen == 0 || wlen > hay.len() {
        return false;
    }
    let mut at = 0;
    while at + wlen <= hay.len() {
        if hay[at..at + wlen] == w[..] {
            let before = at.checked_sub(1).map(|i| hay[i]);
            let after = hay.get(at + wlen).copied();
            if !before.is_some_and(|c| c.is_ascii_alphabetic())
                && !after.is_some_and(|c| c.is_ascii_alphabetic())
            {
                return true;
            }
        }
        at += 1;
    }
    false
}

fn any_in_lower(lower: &str, words: &[&str]) -> bool {
    words.iter().any(|w| lower.contains(&w.to_lowercase()))
}

fn count_in_lower(lower: &str, words: &[&str]) -> usize {
    words.iter().filter(|w| lower.contains(&w.to_lowercase())).count()
}

fn in_release(lower_word: &str, release: &[&str]) -> bool {
    release.iter().any(|r| r.to_lowercase() == lower_word)
}

fn has_adapt(t: &str) -> bool {
    let chars: Vec<char> = t.chars().collect();
    for i in 0..chars.len() {
        if matches!(chars[i], '（' | '(' | '【' | '[') {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j + 1 < chars.len() && chars[j] == '原' && chars[j + 1] == '曲' {
                let mut k = j + 2;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                if k < chars.len() && (chars[k] == '：' || chars[k] == ':') {
                    return true;
                }
            }
        }
    }
    false
}

fn feat_names(t: &str) -> Vec<String> {
    let chars: Vec<char> = t.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < chars.len() {
        if chars[i] == 'f' && chars[i + 1] == 'e' && chars[i + 2] == 'a' && chars[i + 3] == 't' {
            let mut j = i + 4;
            if j < chars.len() && chars[j] == '.' {
                j += 1;
            }
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let start = j;
            while j < chars.len() && !matches!(chars[j], ')' | ']' | '】' | '/' | ',' | '，' | '、') {
                j += 1;
            }
            if j > start {
                out.push(chars[start..j].iter().collect());
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn has_ghost(t: &str) -> bool {
    if ["台词唱", "配音唱", "拼出一首"].iter().any(|w| t.contains(w)) {
        return true;
    }
    let chars: Vec<char> = t.chars().collect();
    for i in 0..chars.len() {
        if chars[i] != '用' {
            continue;
        }
        let mut run = 0usize;
        let mut j = i + 1;
        while j < chars.len() && run < 14 && !matches!(chars[j], '《' | '「' | '」') {
            j += 1;
            run += 1;
        }
        while j > i {
            let after = j;
            if after < chars.len() && matches!(chars[after], '部' | '个') {
                let mut run2 = 0usize;
                let mut k = after + 1;
                while k < chars.len() && run2 < 12 && !matches!(chars[k], '《' | '「' | '」') {
                    if matches!(chars[k], '唱' | '拼' | '合' | '演' | '填') {
                        return true;
                    }
                    k += 1;
                    run2 += 1;
                }
            }
            if j == i + 1 {
                break;
            }
            j -= 1;
        }
    }
    false
}

/// 小写标题里是否存在被非 ASCII 字母包围的 `word`（对应 Python `(?<![a-z])word(?![a-z])`）。
fn bounded_no_ascii_alpha(hay_lower: &str, word: &str) -> bool {
    let hay: Vec<char> = hay_lower.chars().collect();
    let w: Vec<char> = word.chars().collect();
    let wlen = w.len();
    if wlen == 0 || wlen > hay.len() {
        return false;
    }
    let mut at = 0;
    while at + wlen <= hay.len() {
        if hay[at..at + wlen] == w[..] {
            let before = at.checked_sub(1).map(|i| hay[i]);
            let after = hay.get(at + wlen).copied();
            if !before.is_some_and(|c| c.is_ascii_lowercase())
                && !after.is_some_and(|c| c.is_ascii_lowercase())
            {
                return true;
            }
        }
        at += 1;
    }
    false
}

pub(crate) fn emotion_title(title: &str) -> bool {
    let t = title;
    let tl = t.to_lowercase();
    for w in ["mv", "4k", "8k", "fps", "1080p", "2160p", "hi-res", "hires"] {
        if bounded_no_ascii_alpha(&tl, w) {
            return false;
        }
    }
    if ["官方", "修复", "超清", "高清", "原版", "完整版", "无损"].iter().any(|w| t.contains(w)) {
        return false;
    }
    let no_book = strip_book_spans(t);
    let no_tags = strip_tag_blocks(&no_book);
    let rest: String = no_tags.chars().filter(|c| !c.is_whitespace()).collect();
    let rest = rest.trim_matches(|c: char| "-_|·— ".contains(c));
    if rest.chars().count() < 7 {
        return false;
    }
    if !rest.chars().any(|c| "?？!！你".contains(c) || c == '我') {
        return false;
    }
    let nr = normalize(rest);
    !super::text::title_tail_word_in(&nr)
}

fn strip_book_spans(title: &str) -> String {
    let chars: Vec<char> = title.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '《' {
            let mut j = i + 1;
            let mut found = None;
            while j < chars.len() {
                if chars[j] == '》' {
                    found = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(end) = found {
                out.push(' ');
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_dash_artist_char(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fff}') || c.is_ascii_alphabetic() || matches!(c, '\u{3040}'..='\u{30ff}') || c == '·' || c == '&'
}

fn is_dash_lookahead(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '“' | '”' | '「' | '』' | '【' | '[' | '（' | '(')
}

fn dash_artist_captures(t: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = t.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if matches!(chars[i], '-' | '–' | '—') {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let start = j;
            let mut end = j;
            while end < chars.len() && end - start < 12 && is_dash_artist_char(chars[end]) {
                end += 1;
            }
            let mut len = end - start;
            while len >= 2 {
                let k = start + len;
                if k == chars.len() || is_dash_lookahead(chars[k]) {
                    out.push((i, chars[start..k].iter().collect()));
                    i = k;
                    break;
                }
                len -= 1;
            }
            if len >= 2 {
                continue;
            }
        }
        i += 1;
    }
    out
}

/// `artist_mismatch(title, artist, song)`：标题写「-某歌手」而不同于已知作者 → True。
pub fn artist_mismatch(title: &str, artist: &str, song: &str) -> bool {
    let a = normalize(artist);
    if a.is_empty() {
        return false;
    }
    let t = title;
    let tn = normalize(t);
    if tn.contains(&a) {
        return false;
    }
    let nsong = normalize(song);
    let chars: Vec<char> = t.chars().collect();
    for (m_start, cap) in dash_artist_captures(t) {
        let n = normalize(&cap);
        if n.is_empty() || n == a {
            continue;
        }
        if DASH_TECH_WORDS.iter().any(|w| *w == n) {
            continue;
        }
        if n.chars().count() >= 2 && (a.starts_with(&n) || n.starts_with(&a)) {
            continue;
        }
        if !nsong.is_empty() && (n == nsong || nsong.starts_with(&n)) {
            continue;
        }
        let prefix: String = chars[..m_start].iter().collect();
        if normalize(&prefix).contains(&a) {
            continue;
        }
        return true;
    }
    false
}

/// `title_score(card, artist, skip_dur, release, song)`：标题加权 0.25～1.40。
pub fn title_score(card: &JudgeCard, artist: &str, skip_dur: bool, release: &[&str], song: &str) -> f64 {
    let t = card.title.to_lowercase();
    if t.is_empty() {
        return 1.0;
    }
    let adapt = if has_adapt(&t) { 1 } else { 0 };
    let strong = TITLE_DOWN_STRONG
        .iter()
        .filter(|k| {
            !(**k == "原曲：" || **k == "原曲:")
                && t.contains(**k)
                && !in_release(&k.to_lowercase(), release)
        })
        .count();
    // 按 _MILD_RX.findall 只统计不在 release 中的匹配：
    let mut mild_final = 0usize;
    let mut mild_words: Vec<String> = Vec::new();
    {
        let hay: Vec<char> = t.chars().collect();
        for w in ["remix", "live"] {
            let wl: Vec<char> = w.chars().collect();
            let mut at = 0;
            while at + wl.len() <= hay.len() {
                if hay[at..at + wl.len()] == wl[..] {
                    let before = at.checked_sub(1).map(|i| hay[i]);
                    let after = hay.get(at + wl.len()).copied();
                    let bw = before.is_some_and(|c| c.is_alphanumeric() || c == '_');
                    let aw = after.is_some_and(|c| c.is_alphanumeric() || c == '_');
                    if !bw && !aw {
                        mild_words.push(w.to_string());
                        if !in_release(w, release) {
                            mild_final += 1;
                        }
                        at += wl.len();
                        continue;
                    }
                }
                at += 1;
            }
        }
    }
    let mut mild = mild_final;
    mild += TITLE_DOWN_MILD
        .iter()
        .filter(|k| !(**k == "remix" || **k == "live"))
        .filter(|k| t.contains(*k) && !in_release(&k.to_lowercase(), release))
        .count();
    if t.contains("live")
        && !in_release("live", release)
        && !song.to_lowercase().contains("live")
        && !mild_words.iter().any(|m| m == "live")
    {
        mild += 1;
    }
    let up = count_in_lower(&t, TITLE_UP_WORDS)
        + count_word_ci(&t, "hi-res")
        + count_word_ci(&t, "ost");
    let edit = TITLE_EDIT
        .iter()
        .filter(|k| t.contains(*k) && !in_release(&k.to_lowercase(), release))
        .count();
    let ai = count_in_lower(&t, TITLE_AI);
    let fx = TITLE_FX
        .iter()
        .filter(|k| t.contains(**k) && !in_release(&k.to_lowercase(), release))
        .count();
    let pay = count_in_lower(&t, TITLE_PAY);
    let album = count_in_lower(&t, TITLE_ALBUM);
    let hires = if any_in_lower(&t, TITLE_HIRES) { 1 } else { 0 };
    let cover = if TITLE_COVER
        .iter()
        .any(|k| t.contains(*k) && !in_release(&k.to_lowercase(), release))
    {
        1
    } else {
        0
    };
    let instr = TITLE_INSTR
        .iter()
        .filter(|k| t.contains(**k) && !in_release(&k.to_lowercase(), release))
        .count();
    let event = TITLE_EVENT
        .iter()
        .filter(|k| t.contains(**k) && !in_release(&k.to_lowercase(), release))
        .count();
    let ghost = if has_ghost(&t) { 1 } else { 0 };
    let mut feat = 0;
    if !artist.is_empty() {
        let a = normalize(artist);
        for name in feat_names(&t) {
            let n = normalize(&name);
            if !n.is_empty() && !a.contains(&n) && !n.contains(&a) {
                feat = 1;
                break;
            }
        }
    }
    let multi_book = if book_count(&t) >= 2 { 1 } else { 0 };
    let dur_bad = if skip_dur {
        0
    } else if card.duration != 0.0 && (card.duration < 90.0 || card.duration > 12.0 * 60.0) {
        1
    } else {
        0
    };
    let score = 1.0
        - (adapt as f64) * 0.62
        - (strong.min(2) as f64) * 0.35
        - (mild.min(2) as f64) * 0.12
        - (edit.min(2) as f64) * 0.35
        - (ai.min(1) as f64) * 0.50
        - (fx.min(2) as f64) * 0.35
        - (pay.min(1) as f64) * 0.40
        - (album.min(1) as f64) * 0.45
        - (multi_book as f64) * 0.30
        - (cover as f64) * 0.30
        - (instr.min(2) as f64) * 0.35
        - (event.min(2) as f64) * 0.20
        - (ghost as f64) * 0.45
        - (feat as f64) * 0.25
        - (dur_bad as f64) * 0.65
        + (up.min(2) as f64) * 0.05
        + (hires as f64) * 0.25;
    score.clamp(0.25, 1.40)
}

fn sing_singer(title: &str) -> String {
    let chars: Vec<char> = title.chars().collect();
    let is_name_char = |c: char| matches!(c, '\u{4e00}'..='\u{9fff}') || c.is_ascii_alphabetic() || c == '·';
    for start in 0..chars.len() {
        for len in 2..=6usize {
            if start + len > chars.len() {
                break;
            }
            if !chars[start..start + len].iter().all(|c| is_name_char(*c)) {
                continue;
            }
            if match_sing_suffix(&chars, start + len) {
                let mut who: String = chars[start..start + len].iter().collect();
                for w in SING_LEAD {
                    if who.starts_with(w) && who.chars().count() > w.chars().count() {
                        who = who[w.len()..].to_string();
                        break;
                    }
                }
                return who.trim().to_string();
            }
        }
    }
    String::new()
}

fn match_sing_suffix(chars: &[char], p: usize) -> bool {
    let n = chars.len();
    let skip_ws = |mut q: usize| -> usize {
        while q < n && chars[q].is_whitespace() {
            q += 1;
        }
        q
    };
    let p0 = skip_ws(p);
    let mut opts: Vec<usize> = vec![p0];
    for w in ["终于", "也", "又", "还", "首次", "再次", "翻唱"] {
        let wc: Vec<char> = w.chars().collect();
        if p0 + wc.len() <= n && chars[p0..p0 + wc.len()] == wc[..] {
            opts.push(skip_ws(p0 + wc.len()));
        }
    }
    for after_opt in opts {
        if after_opt >= n || chars[after_opt] != '唱' {
            continue;
        }
        let mut q = after_opt + 1;
        if q < n && matches!(chars[q], '了' | '过' | '出') {
            q += 1;
        }
        q = skip_ws(q);
        // 可选「这首|这一首|这一?首|出?一首|一曲」
        let mut qs = vec![q];
        for w in ["这首", "这一首", "这一首", "这一首", "出一首", "一首", "一曲"] {
            let wc: Vec<char> = w.chars().collect();
            if q + wc.len() <= n && chars[q..q + wc.len()] == wc[..] {
                qs.push(skip_ws(q + wc.len()));
            }
        }
        // 这一?首 与 出?一首 变体
        for w in ["这一首", "这一首", "一首"] {
            let wc: Vec<char> = w.chars().collect();
            if q + wc.len() <= n && chars[q..q + wc.len()] == wc[..] {
                qs.push(skip_ws(q + wc.len()));
            }
        }
        for qq in qs {
            if qq < n && matches!(chars[qq], '《' | '「') {
                return true;
            }
        }
    }
    false
}

/// `_cover_kind`：0=正常 1=演奏者 2=翻唱。
pub fn cover_kind(card: &JudgeCard, known: &[String], allow_cover: bool) -> u8 {
    if allow_cover {
        return 0;
    }
    let up = normalize(&card.author);
    let ttl = normalize(&card.title);
    for w in UP_COVER {
        if up.contains(w) {
            return 2;
        }
    }
    let who = sing_singer(&card.title);
    if !who.is_empty() {
        let wn = normalize(&who);
        let names: Vec<String> = known.iter().filter(|a| !a.is_empty()).map(|a| normalize(a)).collect();
        let hit = names.iter().any(|a| {
            !wn.is_empty() && (wn.contains(a.as_str()) || a.contains(&wn))
        });
        if !hit {
            return 2;
        }
    }
    if has_cover_ver(&card.title) {
        return 2;
    }
    if has_title_cover(&card.title) {
        return 2;
    }
    for w in UP_PLAYER {
        if up.contains(w) {
            if OFFICIAL_HINT.iter().any(|g| ttl.contains(g) || up.contains(g)) {
                break;
            }
            return 1;
        }
    }
    0
}

fn has_cover_ver(title: &str) -> bool {
    let low = title.to_lowercase();
    if low.contains("翻唱版") {
        return true;
    }
    for p in ["日语", "粤语", "英文", "中文", "国语", "女声", "男声", "童声", "群星"] {
        if low.contains(&format!("{p}版")) {
            return true;
        }
    }
    false
}

pub(crate) fn has_title_cover(title: &str) -> bool {
    let low = title.to_lowercase();
    low.contains("翻唱") || low.contains("翻自") || contains_word_ci(&low, "cover")
}

pub(crate) fn has_karaoke(title: &str) -> bool {
    let low = title.to_lowercase();
    if low.contains("karaoke") || low.contains("消音") || low.contains("instrumental version") {
        return true;
    }
    let chars: Vec<char> = low.chars().collect();
    for i in 0..chars.len() {
        if i + 1 < chars.len() && chars[i] == '卡' && chars[i + 1] == '拉' {
            let mut j = i + 2;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j + 1 < chars.len() && chars[j] == 'o' && chars[j + 1] == 'k' {
                return true;
            }
        }
    }
    false
}

pub(crate) fn has_long_title(title: &str) -> bool {
    let low = title.to_lowercase();
    ["循环", "歌单", "合集", "小时", "全曲", "串烧"].iter().any(|w| low.contains(w))
}

pub(crate) fn has_reaction(title: &str) -> bool {
    let low = title.to_lowercase();
    REACTION_WORDS.iter().any(|w| low.contains(&w.to_lowercase()))
}

pub(crate) fn oral_matches(title: &str) -> Vec<String> {
    let stripped = strip_quote_spans(title);
    ORAL_WORDS
        .iter()
        .filter(|w| stripped.contains(**w))
        .map(|w| w.to_string())
        .collect()
}

pub(crate) fn title_blocked(title: &str, allow_cover: bool) -> bool {
    let _ = allow_cover; // TITLE_BLOCK 与 _TITLE_BLOCK_NOCV 当前正则完全相同
    let low = title.to_lowercase();
    const SUBS: &[&str] = &[
        "教程", "教学", "如何", "怎么", "手书", "攻略", "实况", "通关", "记录", "谱面", "自制谱",
        "全连", "首杀", "理论值", "解说", "混剪", "reaction", "合集", "十选", "排行榜", "盘点",
    ];
    if SUBS.iter().any(|w| low.contains(w)) {
        return true;
    }
    ["amv", "mad", "chart", "anim", "animation"]
        .iter()
        .any(|w| contains_word_ci(&low, w))
}

/// `_shell_of(title, song, known, extra_tech)`。
pub(crate) fn shell_of(title: &str, song: &str, known: &[String], extra_tech: &[&str]) -> bool {
    let t = title.trim();
    let chars: Vec<char> = t.chars().collect();
    let after_open = if chars.first() == Some(&'【') || chars.first() == Some(&'[') {
        1
    } else {
        return false;
    };
    let mut close_at = None;
    for (idx, c) in chars.iter().enumerate().skip(after_open) {
        if *c == '】' || *c == ']' {
            close_at = Some(idx);
            break;
        }
    }
    let Some(close_at) = close_at else { return false; };
    let raw: String = chars[after_open..close_at].iter().collect();
    let trimmed_end = raw.trim_end();
    let xchars: Vec<char> = trimmed_end.chars().collect();
    if xchars.is_empty() || xchars.len() > 14 {
        return false;
    }
    let x = normalize(&raw);
    if x.is_empty() {
        return false;
    }
    let ks = normalize(song);
    if !ks.is_empty() && (x == ks || x.contains(&ks)) {
        return false;
    }
    if SHELL_TECH.iter().any(|t| x.contains(&t.to_lowercase())) {
        return false;
    }
    if extra_tech.iter().any(|t| !t.is_empty() && x.contains(&t.to_lowercase())) {
        return false;
    }
    for a in known {
        let an = normalize(a);
        if an.chars().count() >= 2 && (x.contains(&an) || an.contains(&x)) {
            return false;
        }
    }
    true
}

pub(crate) fn release_terms(kind: &str) -> &'static [&'static str] {
    match kind {
        "karaoke" => EXPLICIT_RELEASE_TERMS,
        "instr" => TITLE_INSTR,
        "remix" => EXPLICIT_RELEASE_REMIX,
        "live" => EXPLICIT_RELEASE_LIVE,
        "fx" => EXPLICIT_RELEASE_FX,
        _ => &[],
    }
}

/// 把歌名末尾的版本词切出来；切不出返回 (原文去尾空白, "")。
pub fn split_version_hint(text: &str) -> (String, String) {
    const EXPLICIT_VER: &[(&str, &str)] = &[
        ("伴奏版", "karaoke"), ("纯伴奏", "karaoke"), ("卡拉ok版", "karaoke"), ("卡拉ok", "karaoke"),
        ("消音版", "karaoke"), ("伴奏", "karaoke"), ("纯音乐版", "instr"), ("纯音乐", "instr"),
        ("器乐版", "instr"), ("器乐", "instr"), ("演奏版", "instr"), ("翻奏", "instr"),
        ("钢琴版", "instr"), ("古筝版", "instr"), ("吉他版", "instr"), ("小提琴版", "instr"),
        ("二胡版", "instr"), ("大提琴版", "instr"), ("remix版", "remix"), ("remix", "remix"),
        ("リミックス", "remix"), ("混音版", "remix"), ("混音", "remix"), ("现场版", "live"),
        ("现场", "live"), ("live版", "live"), ("live", "live"), ("演唱会版", "live"),
        ("演唱会", "live"), ("加速版", "fx"), ("减速版", "fx"), ("dj版", "fx"), ("8d版", "fx"),
        ("降调版", "fx"), ("升调版", "fx"),
    ];
    let s0 = text.trim();
    let low = s0.to_lowercase();
    for (w, kind) in EXPLICIT_VER {
        let wl = w.to_lowercase();
        if !low.ends_with(&wl) {
            continue;
        }
        let head = &s0[..s0.len() - w.len()];
        let base = head.trim_end_matches(|c: char| " \t-—–_·|/、，,.".contains(c));
        if base.is_empty() {
            continue;
        }
        if *w == "live"
            && head.ends_with(' ')
            && !head.ends_with("- ")
            && !head.ends_with("— ")
            && !head.ends_with("– ")
            && base.is_ascii()
        {
            continue;
        }
        return (base.to_string(), kind.to_string());
    }
    (s0.to_string(), String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(bvid: &str, title: &str, play: i64, dur: f64, author: &str, music: bool) -> JudgeCard {
        JudgeCard {
            bvid: bvid.to_string(),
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
    fn clip_factor_quarter() {
        assert_eq!(clip_factor(400.0 * 0.25, 400.0), 0.4);
    }
    #[test]
    fn clip_factor_064() {
        assert_eq!(clip_factor(400.0 * 0.64, 400.0), 0.4);
    }
    #[test]
    fn clip_factor_threshold_065() {
        assert_eq!(clip_factor(260.0, 400.0), 1.0);
    }
    #[test]
    fn clip_factor_full() {
        assert_eq!(clip_factor(400.0, 400.0), 1.0);
    }
    #[test]
    fn clip_factor_longer() {
        assert_eq!(clip_factor(800.0, 400.0), 1.0);
    }
    #[test]
    fn clip_factor_no_ref() {
        assert_eq!(clip_factor(100.0, 0.0), 1.0);
    }
    #[test]
    fn clip_factor_no_duration() {
        assert_eq!(clip_factor(0.0, 400.0), 1.0);
    }

    #[test]
    fn play_floor_zero() {
        assert_eq!(play_floor(0), 1.0);
    }
    #[test]
    fn play_floor_under_1000() {
        assert_eq!(play_floor(999), 0.45);
    }
    #[test]
    fn play_floor_1000() {
        assert_eq!(play_floor(1000), 0.65);
    }
    #[test]
    fn play_floor_9999() {
        assert_eq!(play_floor(9999), 0.65);
    }
    #[test]
    fn play_floor_10000() {
        assert_eq!(play_floor(10000), 1.0);
    }
    #[test]
    fn play_floor_no_reward() {
        assert_eq!(play_floor(64900000), 1.0);
    }

    #[test]
    fn up_score_official_110() {
        assert_eq!(up_score("Official髭男dism", "Official髭男dism"), 1.10);
    }
    #[test]
    fn up_score_counterfeit_100() {
        assert_eq!(up_score("UnOfficial髭男dism", "Official髭男dism"), 1.00);
    }
    #[test]
    fn up_score_mover_085() {
        assert_eq!(up_score("音乐搬运工", ""), 0.85);
    }
    #[test]
    fn up_score_plain_100() {
        assert_eq!(up_score("路人甲", ""), 1.00);
    }
    #[test]
    fn up_score_un_not_prefix() {
        assert_eq!(up_score("SoundOfUnderworld", "Underworld"), 1.10);
    }

    #[test]
    fn artist_mismatch_other_credit() {
        assert!(artist_mismatch("某歌 - 李四", "张三", ""));
    }
    #[test]
    fn artist_mismatch_title_has_artist() {
        assert!(!artist_mismatch("某歌 张三 原版", "张三", ""));
    }
    #[test]
    fn artist_mismatch_hires_not_person() {
        assert!(!artist_mismatch("【Hi-Res 4K】《宁夏》-梁静茹", "梁静茹", ""));
    }
    #[test]
    fn artist_mismatch_reversed_direction() {
        assert!(!artist_mismatch("Taylor Swift - Shake It Off", "Taylor Swift", ""));
    }
    #[test]
    fn artist_mismatch_capture_is_song() {
        assert!(!artist_mismatch("某歌 - 某歌", "张三", "某歌"));
    }
    #[test]
    fn artist_mismatch_song_filter_active() {
        assert!(artist_mismatch("某歌 - 某歌", "张三", ""));
    }
    #[test]
    fn artist_mismatch_author_prefix() {
        assert!(!artist_mismatch("Song - Ed 官方", "Ed Sheeran", ""));
    }
    #[test]
    fn artist_mismatch_empty_artist() {
        assert!(!artist_mismatch("某歌 - 李四", "", ""));
    }

    #[test]
    fn title_score_base() {
        assert_eq!(title_score(&card("BV1aaaaaaaaa", "某歌", 0, 220.0, "", false), "", false, &[], ""), 1.0);
    }
    #[test]
    fn title_score_lossless_130() {
        assert_eq!(title_score(&card("BV1aaaaaaaaa", "某歌【无损】", 0, 220.0, "", false), "", false, &[], ""), 1.30);
    }
    #[test]
    fn title_score_hires_lossless_135() {
        assert_eq!(title_score(&card("BV1aaaaaaaaa", "某歌【Hi-Res无损】", 0, 220.0, "", false), "", false, &[], ""), 1.35);
    }
    #[test]
    fn title_score_cover_minus_030() {
        assert_eq!(title_score(&card("BV1aaaaaaaaa", "某歌【翻唱】", 0, 220.0, "", false), "", false, &[], ""), 0.70);
    }
    #[test]
    fn title_score_cap_140() {
        assert!(title_score(&card("BV1aaaaaaaaa", "某歌【Hi-Res】【无损】【高音质】【官方】", 0, 220.0, "", false), "", false, &[], "") <= 1.40);
    }
    #[test]
    fn title_score_floor_025() {
        assert!(title_score(&card("BV1aaaaaaaaa", "某歌【翻唱】【伴奏】【原曲：别人】解说 盘点 合集 生日会", 0, 220.0, "", false), "", false, &[], "") >= 0.25);
    }
    #[test]
    fn title_score_live_version_111() {
        let v = title_score(&card("BV1bbbbbbbbb", "夕阳之歌【Hi-Res无损】告别演唱会Live版本", 0, 220.0, "", false), "", false, &[], "夕阳之歌");
        assert_eq!((v * 100.0).round() / 100.0, 1.11);
    }
    #[test]
    fn title_score_live_only_123() {
        let v = title_score(&card("BV1ccccccccc", "某歌【Hi-Res无损】Live版本", 0, 220.0, "", false), "", false, &[], "某歌");
        assert_eq!((v * 100.0).round() / 100.0, 1.23);
    }
    #[test]
    fn title_score_live_song_exempt_135() {
        let v = title_score(&card("BV1ddddddddd", "某歌【Hi-Res无损】Live版本", 0, 220.0, "", false), "", false, &[], "I Want To Live");
        assert_eq!((v * 100.0).round() / 100.0, 1.35);
    }
    #[test]
    fn wl_block_concert_live() {
        assert!(wl_blocked("梅艳芳《夕阳之歌》2003告别演唱会Live版本"));
    }
}
