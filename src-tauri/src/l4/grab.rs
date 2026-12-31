//! L4 用例编排：搜索 → 选歌 → 取链(含回退) → 落盘 → 固化元数据。
//!
//! 只依赖 L0/L2/L3；通过 trait 调 L1；不直接 Command::new、不注册命令、不碰窗口、不吞错误。
//! 状态机复用 L3 `next`；失败按 L4 `fallback` 决策，不在此重判档位阶梯。

use std::path::PathBuf;

use crate::l0::dto::SongDto;
use crate::l0::error::{AppError, ErrorCode};
use crate::l2::dto::{MetadataDto, SongQuery};
use crate::l2::traits::{Downloader, MetadataReader, SourceResolver, Store};
use crate::l3::artist::same_person;
use crate::l3::normalize::normalize;
use crate::l3::pick::{pick_card, PickOptions};
use crate::l3::score::JudgeCard;
use crate::l3::state::{next, GrabEvent, GrabState};

use super::fallback::{decide_link_fallback, empty_url_is_insufficient, FallbackDecision};
use super::ports::LinkResolver;

#[derive(Debug, Clone)]
pub struct GrabRequest {
    pub query: SongQuery,
    pub dest: PathBuf,
    pub quality: Option<String>,
    pub min_duration: Option<f64>,
    pub max_duration: Option<f64>,
}

/// 用例结果：metadata 为 None 表示「信息不足、未执行到固化」，不是失败。
#[derive(Debug, Clone)]
pub struct GrabOutcome {
    pub song: SongDto,
    pub path: PathBuf,
    pub metadata: Option<MetadataDto>,
    /// 非终态表示挂起/未执行；Idle 表示完整走完。
    pub state: GrabState,
    /// 登记项（回退、信息不足），不吞错误、不混进线上数字。
    pub notes: Vec<String>,
}

/// 把真实候选 SongDto 转成 L3 判据输入 JudgeCard；缺字段（play/tags/videos）如实留 0，不伪造。
fn to_judge_card(s: &SongDto) -> JudgeCard {
    JudgeCard {
        bvid: s.id.clone(),
        title: s.name.clone(),
        play: s.play,
        duration: s.duration,
        author: s.artist.clone(),
        from_music: s.from_music,
        tags: s.tags.clone(),
        videos: s.videos,
    }
}

/// 选歌三段：①手写作者硬匹配（尊重显式输入，即同名曲认错歌的绕行入口）；
/// ②未写/未命中时用 L3 完整 pick_card 判据排序（含播放量/标题/作者/时长/标签）；
/// ③判据未选出（如真实数据缺 play 字段导致门禁空）兜底取第一个并登记，不伪造。
/// 返回 (候选, 选中来源)；三种来源不再共用同一个 bool。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectVia {
    /// 经 L3 判据选出。
    Pick,
    /// 手写作者硬匹配（不经判据）。
    HandwrittenArtist,
    /// 判据未选出，按首候选兜底（待确认）。
    Fallback,
}

pub(crate) fn select_song<'a>(
    candidates: &'a [SongDto],
    keyword: &str,
    preferred_artist: Option<&str>,
    min_duration: Option<f64>,
    max_duration: Option<f64>,
) -> Option<(&'a SongDto, SelectVia)> {
    if candidates.is_empty() {
        return None;
    }
    if let Some(artist) = preferred_artist {
        let want = normalize(artist);
        if !want.is_empty() {
            if let Some(song) = candidates
                .iter()
            .find(|s| same_person(&normalize(&s.artist), &want))
            {
                return Some((song, SelectVia::HandwrittenArtist)); // 手写作者硬匹配，不经判据
            }
        }
    }
    let cards: Vec<JudgeCard> = candidates.iter().map(to_judge_card).collect();
    let mut opts = PickOptions {
        artist: preferred_artist.unwrap_or("").to_owned(),
        // 真实候选（B站 view / 网易 sidecar）无播放量字段时 play=0；跳过硬门槛，
        // 但 play_floor 仍参与评分，避免播放量缺失把所有候选一并挡掉。
        // 有候选带真实播放量时恢复播放门槛，仅在播放量全缺时跳过。
        ignore_play: candidates.iter().all(|s| s.play == 0),
        ..PickOptions::default()
    };
    if let Some(min) = min_duration {
        opts.min_dur = min;
    }
    if let Some(max) = max_duration {
        opts.max_dur = max;
    }
    let result = pick_card(&cards, keyword, &opts);
    if let Some(ref card) = result.card {
        if let Some(pos) = candidates.iter().position(|s| s.id == card.bvid) {
            return Some((&candidates[pos], SelectVia::Pick));
        }
    }
    // 判据未选出：兜底取第一个，不伪造判据结论。
    candidates.first().map(|s| (s, SelectVia::Fallback))
}

/// 展示用候选排序：B站结果经 L3 pick_card 判据排序过滤，chosen 置首，最多 limit 个。
/// 只调用 pick_card，不改其四个硬过滤参数与其余过滤项（AGENTS.md §2 / 行为红线_02 C1）。
/// 去重按 SongDto.id；判据挡掉的候选仅在不足 limit 时按原顺序补齐，保证展示位不空。
pub(crate) fn pick_display(
    candidates: &[SongDto],
    chosen: Option<&SongDto>,
    keyword: &str,
    preferred_artist: Option<&str>,
    limit: usize,
) -> Vec<SongDto> {
    if candidates.is_empty() || limit == 0 {
        return Vec::new();
    }
    fn push_unique(
        out: &mut Vec<SongDto>,
        seen: &mut std::collections::HashSet<String>,
        candidates: &[SongDto],
        id: &str,
    ) {
        if seen.contains(id) {
            return;
        }
        if let Some(s) = candidates.iter().find(|s| s.id == id) {
            seen.insert(id.to_owned());
            out.push(s.clone());
        }
    }
    let opts = PickOptions {
        artist: preferred_artist.unwrap_or("").to_owned(),
        ignore_play: candidates.iter().all(|s| s.play == 0),
        ..PickOptions::default()
    };
    let cards: Vec<JudgeCard> = candidates.iter().map(to_judge_card).collect();
    let result = pick_card(&cards, keyword, &opts);
    let mut out: Vec<SongDto> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Some(s) = chosen {
        push_unique(&mut out, &mut seen, candidates, &s.id);
    }
    if let Some(ref card) = result.card {
        push_unique(&mut out, &mut seen, candidates, &card.bvid);
    }
    for card in result.top.iter().chain(result.pool.iter()) {
        push_unique(&mut out, &mut seen, candidates, &card.bvid);
    }
    for s in candidates {
        push_unique(&mut out, &mut seen, candidates, &s.id);
    }
    out.truncate(limit);
    out
}

pub struct GrabFlow<R, L, D, M, S>
where
    R: SourceResolver,
    L: LinkResolver,
    D: Downloader,
    M: MetadataReader,
    S: Store,
{
    resolver: R,
    linker: L,
    downloader: D,
    reader: M,
    store: S,
}

impl<R, L, D, M, S> GrabFlow<R, L, D, M, S>
where
    R: SourceResolver,
    L: LinkResolver,
    D: Downloader,
    M: MetadataReader,
    S: Store,
{
    pub fn new(resolver: R, linker: L, downloader: D, reader: M, store: S) -> Self {
        Self { resolver, linker, downloader, reader, store }
    }

    pub fn run(&self, req: &GrabRequest) -> Result<GrabOutcome, AppError> {
        let mut state = GrabState::Idle;
        let mut notes: Vec<String> = Vec::new();

        // 1. 搜索候选（手写作者已在 SongQuery.artist 里，交给 select_song 尊重）。
        state = next(state, GrabEvent::Start); // Resolving
        let candidates = self.resolver.resolve(&req.query)?;
        let (song, via) = select_song(
            &candidates,
            &req.query.name,
            req.query.artist.as_deref(),
            req.min_duration,
            req.max_duration,
        )
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "无可用候选"))?;
        if via == SelectVia::Fallback {
            notes.push("选歌未命中 L3 判据，按首候选兜底，未伪造判据结论".to_owned());
        }
        let song = song.clone();
        state = next(state, GrabEvent::Resolved); // Selecting

        self.finish(song, req, state, notes)
    }

    /// 用户在候选里点选指定下载：跳过搜索/选片，对已选 song 直接走取链→落盘→固化。
    /// 状态机仍从 Idle 走完整 Start→Resolved→Selected 事件序列，不伪造中间结论。
    pub fn run_with_song(&self, song: SongDto, req: &GrabRequest) -> Result<GrabOutcome, AppError> {
        let mut state = GrabState::Idle;
        let notes = vec!["用户点选候选指定下载，跳过自动搜索/选片".to_owned()];
        state = next(state, GrabEvent::Start); // Resolving
        state = next(state, GrabEvent::Resolved); // Selecting
        self.finish(song, req, state, notes)
    }

    /// 从「已选中」状态继续：取链 → 落盘 → 固化元数据。run / run_with_song 共用。
    fn finish(
        &self,
        song: SongDto,
        req: &GrabRequest,
        mut state: GrabState,
        mut notes: Vec<String>,
    ) -> Result<GrabOutcome, AppError> {
        // 2. 取链：网易数字 song_id 走网易取链，B站 BV 走 B站直链解析（经 SourceRouter 分流）；
        //    成功用上游 URL、失败按回退链决策；空 URL 登记信息不足、不重试。
        state = next(state, GrabEvent::Selected); // Downloading
        let mut url = song.link.clone();
        match self.linker.resolve_link(&song.id, req.quality.as_deref()) {
            Ok(link) => {
                if empty_url_is_insufficient(&link.url) {
                    notes.push("信息不足：取链返回空 URL，未执行，未重试".to_owned());
                    return Ok(GrabOutcome {
                        song,
                        path: req.dest.clone(),
                        metadata: None,
                        state,
                        notes,
                    });
                }
                url = link.url;
            }
            Err(err) => match decide_link_fallback(&err) {
                FallbackDecision::UseCandidateLink => {
                    notes.push(format!("取链失败，回退候选链接：{}", err.code().label()));
                }
                FallbackDecision::RegisterInsufficient => {
                    notes.push(format!("信息不足，未执行，未重试：{}", err.code().label()));
                    return Ok(GrabOutcome {
                        song,
                        path: req.dest.clone(),
                        metadata: None,
                        state,
                        notes,
                    });
                }
                FallbackDecision::Propagate => return Err(err),
            },
        }

        // 3. 落盘：下载失败原样上抛（取链阶段已回退过，此处无第二路径）。
        let outcome = self.downloader.download(&url, &req.dest)?;
        state = next(state, GrabEvent::Downloaded); // Metadata

        // 4. 写标签（网易侧写封面、B站侧挂起；歌词可由取链路由提供），失败只记 note。
        let lyrics = match self.linker.lyrics(&song.id) {
            Ok(value) => value,
            Err(err) => {
                notes.push(format!("歌词获取未完成：{}", err.code().label()));
                None
            }
        };
        if let Err(err) = self.reader.write_tags(&song, &outcome.path, lyrics.as_deref()) {
            notes.push(format!("标签写入未完成，已保留下载文件：{}", err.code().label()));
        }

        // 5. 固化元数据（只读探测，标签原样上抛，歌词转换归 L1 适配器）。
        // 元数据探测失败不抹掉已下载的音频，登记为 note；结果 JSON 落旁路，不覆盖音频。
        let meta = match self.reader.read(&outcome.path) {
            Ok(m) => Some(m),
            Err(err) => {
                notes.push(format!("元数据读取未完成，已保留下载文件：{}", err.code().label()));
                None
            }
        };
        state = next(state, GrabEvent::MetadataRead); // Stored
        self.store.save_record(&song, &outcome.path)?;
        state = next(state, GrabEvent::Stored); // Idle

        Ok(GrabOutcome {
            song,
            path: outcome.path,
            metadata: meta,
            state,
            notes,
        })
    }
}

/// 待补作者清单 TSV（对齐旧 `export_need_author` 六列表头）：跳过 success 项，
/// 只导出「无作者 / 待确认 / 失败」的行；单元格里的制表符/换行替换成空格。
pub fn need_author_tsv(result: &crate::l0::dto::TrialResultDto) -> (usize, String) {
    fn cell(value: &str) -> String {
        value.replace(['\t', '\r', '\n'], " ").trim().to_owned()
    }
    let mut out = String::from("song\tstage\tartist\treason\tbvid\tsuggest\n");
    let mut count = 0usize;
    for item in &result.items {
        if item.state == "success" {
            continue;
        }
        let input = cell(&item.input);
        if input.is_empty() {
            continue;
        }
        let artist = cell(item.chosen.as_ref().map(|s| s.artist.as_str()).unwrap_or(""));
        let bvid = cell(item.chosen.as_ref().map(|s| s.id.as_str()).unwrap_or(""));
        out.push_str(&format!(
            "{input}\t{}\t{artist}\t{}\t{bvid}\t{input}\n",
            cell(&item.state),
            cell(&item.note)
        ));
        count += 1;
    }
    (count, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::dto::{QualityDto, SongDto, SourceDto};
    use crate::l2::dto::DownloadOutcome;
    use crate::l2::traits::MetadataReader;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::path::Path;

    fn song(name: &str, artist: &str, id: &str, link: &str) -> SongDto {
        SongDto {
            id: id.to_owned(),
            name: name.to_owned(),
            artist: artist.to_owned(),
            album: String::new(),
            duration: 215.5,
            size: 1_024_000,
            bitrate: 320,
            cover: String::new(),
            link: link.to_owned(),
            extra: serde_json::Map::new(),
            source: Some(SourceDto {
                platform: "netease".to_owned(),
                canonical_url: format!("https://music.163.com/song?id={id}"),
                source_id: id.to_owned(),
                fetched_at: "2026-12-18T00:00:00Z".to_owned(),
            }),
            ..Default::default()
        }
    }

    struct FakeResolver {
        result: RefCell<Result<Vec<SongDto>, AppError>>,
        calls: Cell<usize>,
    }
    impl SourceResolver for FakeResolver {
        fn resolve(&self, _q: &SongQuery) -> Result<Vec<SongDto>, AppError> {
            self.calls.set(self.calls.get() + 1);
            self.result.borrow().clone()
        }
    }

    struct FakeLinker {
        result: RefCell<Result<super::super::ports::ResolvedLink, AppError>>,
        calls: Cell<usize>,
    }
    impl LinkResolver for FakeLinker {
        fn resolve_link(&self, _id: &str, _q: Option<&str>) -> Result<super::super::ports::ResolvedLink, AppError> {
            self.calls.set(self.calls.get() + 1);
            self.result.borrow().clone()
        }
    }
    fn good_link() -> super::super::ports::ResolvedLink {
        super::super::ports::ResolvedLink {
            url: "https://audio/m4a".to_owned(),
            ext: "m4a".to_owned(),
            bitrate: 320,
            level: "exhigh".to_owned(),
            expires_at: "2026-12-19T00:00:00Z".to_owned(),
        }
    }

    struct FakeDownloader {
        fail: Option<AppError>,
        calls: Cell<usize>,
        last_url: RefCell<String>,
    }
    impl Downloader for FakeDownloader {
        fn download(&self, url: &str, dest: &Path) -> Result<DownloadOutcome, AppError> {
            self.calls.set(self.calls.get() + 1);
            *self.last_url.borrow_mut() = url.to_owned();
            if let Some(err) = &self.fail {
                return Err(err.clone());
            }
            let mut info = BTreeMap::new();
            info.insert("dest".to_owned(), dest.to_string_lossy().into_owned());
            Ok(DownloadOutcome { path: dest.to_path_buf(), info })
        }
    }

    struct FakeReader;
    impl MetadataReader for FakeReader {
        fn read(&self, _p: &Path) -> Result<crate::l2::dto::MetadataDto, AppError> {
            Ok(crate::l2::dto::MetadataDto {
                duration: 215.5,
                quality: QualityDto {
                    format: "m4a".to_owned(),
                    bitrate: Some(320),
                    sample_rate: Some(44100),
                    channels: Some(2),
                },
                tags: BTreeMap::new(),
            })
        }
    }

    struct FakeStore { saved: Cell<usize> }
    impl Store for FakeStore {
        fn save(&self, _s: &SongDto, _d: &Path) -> Result<(), AppError> {
            self.saved.set(self.saved.get() + 1);
            Ok(())
        }
        fn save_record(&self, s: &SongDto, d: &Path) -> Result<(), AppError> {
            self.save(s, d)
        }
        fn reconcile_records(&self, _dir: &Path) -> Result<(usize, usize), AppError> {
            Ok((0, 0))
        }
    }

    fn request(artist: Option<&str>) -> GrabRequest {
        GrabRequest {
            query: SongQuery::new("星河万里", artist),
            dest: PathBuf::from("out.m4a"),
            quality: None,
            min_duration: None,
            max_duration: None,
        }
    }

    #[test]
    fn happy_path_uses_link_and_reaches_idle() {
        let flow = GrabFlow::new(
            FakeResolver { result: RefCell::new(Ok(vec![song("星河万里", "初漫时光", "1", "bili")])), calls: Cell::new(0) },
            FakeLinker { result: RefCell::new(Ok(good_link())), calls: Cell::new(0) },
            FakeDownloader { fail: None, calls: Cell::new(0), last_url: RefCell::new(String::new()) },
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let out = flow.run(&request(None)).expect("flow ok");
        assert_eq!(out.state, GrabState::Idle);
        assert!(out.metadata.is_some());
        assert!(out.notes.is_empty());
    }

    #[test]
    fn select_song_uses_pick_to_reject_backing_track() {
        // 判据真实能力：标题含"伴奏/纯音乐"的候选被过滤，选中完整版。
        let mut right = song("星河万里 ROM邢锐 官方完整版", "ROM邢锐", "2", "right");
        right.play = 816_000;
        let mut backing = song("星河万里 纯音乐伴奏", "某音乐", "1", "wrong");
        backing.play = 81_000;
        let candidates = [backing, right];
        let picked = select_song(&candidates, "星河万里", None, None, None).expect("picked");
        assert_eq!(picked.0.id, "2");
        assert_eq!(picked.1, SelectVia::Pick, "应经 L3 判据选出");
    }

    #[test]
    fn select_song_handwritten_artist_beats_pick() {
        // 手写作者硬匹配优先于判据（同名曲认错歌的绕行入口）。
        let mut wrong = song("星河万里", "初漫时光", "1", "wrong");
        wrong.play = 9_000_000;
        let right = song("星河万里", "ROM邢锐", "2", "right");
        let candidates = [wrong, right];
        let picked = select_song(&candidates, "星河万里", Some("ROM邢锐"), None, None).expect("picked");
        assert_eq!(picked.0.id, "2");
        assert_eq!(picked.1, SelectVia::HandwrittenArtist, "手写作者硬匹配不经判据");
    }

    #[test]
    fn select_song_distinguishes_fallback_from_handwritten_artist() {
        // 手写作者一个都不匹配、判据也选不出（时长全在门槛外）→ 兜底，不再记为手写命中。
        let mut first = song("星河万里", "初漫时光", "1", "a");
        first.duration = 10.0;
        let mut second = song("星河万里", "别的歌手", "2", "b");
        second.duration = 12.0;
        let candidates = [first, second];
        let picked = select_song(&candidates, "星河万里", Some("ROM邢锐"), None, None).expect("fallback");
        assert_eq!(picked.0.id, "1");
        assert_eq!(picked.1, SelectVia::Fallback);
    }

    #[test]
    fn select_song_honors_duration_bounds_from_settings() {
        let mut short = song("星河万里", "甲", "1", "a");
        short.duration = 30.0;
        short.play = 1000;
        let mut long = song("星河万里", "乙", "2", "b");
        long.duration = 600.0;
        long.play = 2000;
        let candidates = [short, long];
        let picked = select_song(&candidates, "星河万里", None, Some(100.0), Some(700.0)).expect("picked");
        assert_eq!(picked.0.id, "2");
        assert_eq!(picked.1, SelectVia::Pick);
    }

    #[test]
    fn handwritten_artist_wins_over_first_candidate() {
        let flow = GrabFlow::new(
            FakeResolver {
                result: RefCell::new(Ok(vec![
                    song("星河万里", "初漫时光", "1", "wrong-link"),
                    song("星河万里", "ROM邢锐", "2", "right-link"),
                ])),
                calls: Cell::new(0),
            },
            FakeLinker { result: RefCell::new(Ok(good_link())), calls: Cell::new(0) },
            FakeDownloader { fail: None, calls: Cell::new(0), last_url: RefCell::new(String::new()) },
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let out = flow.run(&request(Some("ROM邢锐"))).expect("flow ok");
        assert_eq!(out.song.artist, "ROM邢锐");
    }

    #[test]
    fn link_timeout_falls_back_to_candidate_link() {
        let downloader = FakeDownloader {
            fail: None,
            calls: Cell::new(0),
            last_url: RefCell::new(String::new()),
        };
        let flow = GrabFlow::new(
            FakeResolver { result: RefCell::new(Ok(vec![song("星河万里", "ROM邢锐", "2", "https://bili/BV1")])), calls: Cell::new(0) },
            FakeLinker {
                result: RefCell::new(Err(AppError::process(-1, "timeout"))),
                calls: Cell::new(0),
            },
            downloader,
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let out = flow.run(&request(None)).expect("fallback ok");
        assert_eq!(out.state, GrabState::Idle);
        assert!(out.notes.iter().any(|n| n.contains("回退候选链接")));
        assert_eq!(&*flow_downloader_url(&flow), "https://bili/BV1");
    }

    // 辅助：从 flow 借用 downloader 的 last_url（测试内，不进产品逻辑）。
    fn flow_downloader_url(
        flow: &GrabFlow<FakeResolver, FakeLinker, FakeDownloader, FakeReader, FakeStore>,
    ) -> std::cell::Ref<'_, String> {
        flow.downloader.last_url.borrow()
    }

    #[test]
    fn empty_url_registers_insufficient_without_retry() {
        let mut link = good_link();
        link.url.clear();
        let downloader = FakeDownloader { fail: None, calls: Cell::new(0), last_url: RefCell::new(String::new()) };
        let flow = GrabFlow::new(
            FakeResolver { result: RefCell::new(Ok(vec![song("星河万里", "ROM邢锐", "2", "bili")])), calls: Cell::new(0) },
            FakeLinker { result: RefCell::new(Ok(link)), calls: Cell::new(0) },
            downloader,
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let out = flow.run(&request(None)).expect("insufficient ok");
        assert!(out.metadata.is_none());
        assert_eq!(out.state, GrabState::Downloading); // 挂起、未执行
        assert_eq!(flow.linker.calls.get(), 1); // 未重试
        assert_eq!(flow.downloader.calls.get(), 0); // 未换路径
        assert!(out.notes.iter().any(|n| n.contains("空 URL")));
    }

    #[test]
    fn parse_error_propagates_not_swallowed() {
        let flow = GrabFlow::new(
            FakeResolver { result: RefCell::new(Ok(vec![song("星河万里", "ROM邢锐", "2", "bili")])), calls: Cell::new(0) },
            FakeLinker { result: RefCell::new(Err(AppError::sidecar(4, "parse fail"))), calls: Cell::new(0) },
            FakeDownloader { fail: None, calls: Cell::new(0), last_url: RefCell::new(String::new()) },
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let err = flow.run(&request(None)).expect_err("propagate");
        assert_eq!(err.code(), ErrorCode::Sidecar { code: 4 });
    }

    #[test]
    fn download_failure_propagates() {
        let flow = GrabFlow::new(
            FakeResolver { result: RefCell::new(Ok(vec![song("星河万里", "ROM邢锐", "2", "bili")])), calls: Cell::new(0) },
            FakeLinker { result: RefCell::new(Ok(good_link())), calls: Cell::new(0) },
            FakeDownloader {
                fail: Some(AppError::process(7, "download fail")),
                calls: Cell::new(0),
                last_url: RefCell::new(String::new()),
            },
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let err = flow.run(&request(None)).expect_err("download err");
        assert_eq!(err.code(), ErrorCode::Process { exit: 7 });
    }

    #[test]
    fn empty_candidates_is_not_found() {
        let flow = GrabFlow::new(
            FakeResolver { result: RefCell::new(Ok(vec![])), calls: Cell::new(0) },
            FakeLinker { result: RefCell::new(Ok(good_link())), calls: Cell::new(0) },
            FakeDownloader { fail: None, calls: Cell::new(0), last_url: RefCell::new(String::new()) },
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let err = flow.run(&request(None)).expect_err("no candidate");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }

    #[test]
    fn bili_bv_candidate_uses_link_resolver_audio_url() {
        let flow = GrabFlow::new(
            FakeResolver {
                result: RefCell::new(Ok(vec![song(
                    "星河万里 ROM邢锐 官方完整版",
                    "ROM邢锐",
                    "BV1xx411c7mD",
                    "https://www.bilibili.com/video/BV1xx411c7mD",
                )])),
                calls: Cell::new(0),
            },
            FakeLinker { result: RefCell::new(Ok(good_link())), calls: Cell::new(0) },
            FakeDownloader { fail: None, calls: Cell::new(0), last_url: RefCell::new(String::new()) },
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let out = flow.run(&request(None)).expect("flow ok");
        assert_eq!(out.state, GrabState::Idle);
        assert!(out.metadata.is_some());
        assert_eq!(flow.linker.calls.get(), 1, "B站 BV 也应走取链层（由路由分流到 B站解析）");
        assert_eq!(flow.downloader.calls.get(), 1);
        assert_eq!(&*flow_downloader_url(&flow), "https://audio/m4a");
        assert!(!out.notes.iter().any(|n| n.contains("取链跳过")));
    }

    #[test]
    fn numeric_netease_id_still_uses_linker() {
        let flow = GrabFlow::new(
            FakeResolver {
                result: RefCell::new(Ok(vec![song("星河万里", "ROM邢锐", "1234567", "bili")])),
                calls: Cell::new(0),
            },
            FakeLinker { result: RefCell::new(Ok(good_link())), calls: Cell::new(0) },
            FakeDownloader { fail: None, calls: Cell::new(0), last_url: RefCell::new(String::new()) },
            FakeReader,
            FakeStore { saved: Cell::new(0) },
        );
        let out = flow.run(&request(None)).expect("flow ok");
        assert_eq!(out.state, GrabState::Idle);
        assert_eq!(flow.linker.calls.get(), 1, "网易数字 id 仍调网易取链");
        assert_eq!(&*flow_downloader_url(&flow), "https://audio/m4a");
        assert!(out.notes.is_empty());
    }

    #[test]
    fn need_author_tsv_skips_success_and_keeps_six_columns() {
        use crate::l0::dto::{TrialItemDto, TrialResultDto};
        let item = |input: &str, state: &str, chosen: Option<SongDto>, note: &str| TrialItemDto {
            input: input.to_owned(),
            candidates: Vec::new(),
            chosen,
            via_pick: false,
            state: state.to_owned(),
            note: note.to_owned(),
        };
        let result = TrialResultDto {
            ok: true,
            total: 3,
            success: 1,
            pending: 1,
            failed: 1,
            items: vec![
                item("关山酒+等什么君", "success", Some(song("关山酒", "等什么君", "BV1", "b")), "ok"),
                item("星河万里+ROM邢锐", "pending", Some(song("星河万里", "初漫时光", "1", "")), "首候选兜底"),
                item("第三首", "failed", None, "搜索失败\t超时"),
            ],
            message: "试搜完成".to_owned(),
        };
        let (count, tsv) = need_author_tsv(&result);
        assert_eq!(count, 2);
        assert!(tsv.starts_with("song\tstage\tartist\treason\tbvid\tsuggest\n"));
        assert!(!tsv.contains("关山酒"));
        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1].split('\t').count(), 6);
        assert!(lines[1].contains("初漫时光"));
        assert!(lines[2].contains("搜索失败 超时"));
    }
}
