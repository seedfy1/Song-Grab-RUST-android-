#!/usr/bin/env python3
"""M3 并发 Range 分段预取的静态固化断言：锁实现形态与条件性边界，防回退/防瞎编。"""
import json
import os
import re
import sys

BASE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if os.path.basename(BASE) != os.path.basename(os.getcwd()):
    os.chdir(BASE)

PASS, FAIL = [], []


def read(p):
    with open(p, encoding='utf-8') as f:
        return f.read()


def check(name, cond, detail=''):
    (PASS if cond else FAIL).append(name)
    if not cond:
        print('FAIL', name, detail)


proxy = read('src-tauri/src/l1/stream_proxy.rs')
doc = read('docs/M3并发预取落地说明.md')
speed = read('docs/本地播放器提速研究.md')
cargo = read('src-tauri/Cargo.toml')

# ---- A 常量与实验 k=8 口径 ----
check('A1 并发度 k=8 与实验第一名一致', 'const PREFETCH_K: usize = 8;' in proxy)
check('A2 分段 256 KiB / 起播 4 段 / 单曲 16 段与成本模型一致',
      all(x in proxy for x in ('const SEGMENT_BYTES: u64 = 256 * 1024;',
                               'const START_SEGMENTS: usize = 4;',
                               'const PREFETCH_MAX_SEGMENTS: usize = 16;')))
check('A3 缓存与后台线程均有上限',
      all(x in proxy for x in ('const MAX_CACHED_SEGMENTS: usize = 64;',
                               'const MAX_INFLIGHT: usize = 8;',
                               'static INFLIGHT: AtomicUsize = AtomicUsize::new(0);')))
check('A4 MAX_CACHED_SEGMENTS 不小于单曲预取上限，MAX_INFLIGHT 不超过 k',
      'MAX_CACHED_SEGMENTS >= PREFETCH_MAX_SEGMENTS' in proxy
      and 'MAX_INFLIGHT <= PREFETCH_K' in proxy)
check('A5 零新增 crate 且 TLS 口径对齐 rustls（Δ-10：Android 交叉编译禁 openssl sysroot）',
      'ureq = { version = "2", features = ["tls"] }' in cargo
      # 只禁「依赖声明」，不禁注释里对旧口径的说明文字（避免注释误报，同 Q39 剥注释经验）
      and 'features = ["native-tls"]' not in cargo
      and 'openssl-sys = ' not in cargo
      and not any(x in cargo for x in ('rayon', 'tokio', 'crossbeam', 'dashmap', 'lru')))

# ---- B 开关与条件性有效 ----
check('B1 开关可关闭且默认启用，环境变量名固定',
      'SONGGRAB_M3_PREFETCH' in proxy and 'fn prefetch_enabled() -> bool' in proxy
      and 'Err(_) => true' in proxy and 'static M3_ENABLED: OnceLock<bool>' in proxy)
check('B2 文档明确「收益仅在 CDN 每连接限速时成立」与关闭方式',
      'CDN 限制每连接速率' in doc and 'SONGGRAB_M3_PREFETCH=0' in doc
      and 'aria2' in doc and '420.8' in doc)
check('B3 文档如实标注未编译/未实机/未抓包',
      all(x in doc for x in ('未编译', '未实机测速', '未抓包', '信息不足')))
check('B4 提速研究文档登记 P2 且撤回 M1/M2 候选',
      'P2 · M3 并发 Range 分段预取' in speed and '已由独立实验 M1 判定无收益' in speed
      and '已由独立实验 M2 判定负收益' in speed)

# ---- C 实现形态：并发、保序、缓存、退回 ----
check('C1 关键路径按连续窗口补齐起播段并逐段复核',
      'std::thread::scope(|s|' in proxy and 'for seg_idx in &critical' in proxy
      and 's.spawn(move ||' in proxy
      and '(first + 1..(first + START_SEGMENTS as u64).min(seg_count))' in proxy
      and '起播连续窗口未齐' in proxy)
check('C11 缓存键绑定源站总长度，不放无 total 的段进缓存',
      'HashMap<(String, u64, u64), std::sync::Arc<Vec<u8>>>' in proxy
      and 'fn get(&self, url: &str, idx: u64, total: u64)' in proxy
      and 'fn put(&self, url: &str, idx: u64, total: u64, data: Vec<u8>)' in proxy)
check('C12 fetch_segment 校验应得长度，读错误上抛不进缓存',
      'let expect = (last - first + 1) as usize' in proxy and 'data.len() != expect' in proxy
      and '分段长度与源站声明不符' in proxy
      and 'Ok(0) => break' in proxy and '分段传输中断，不缓存' in proxy
      and 'Ok(0) | Err(_) => break' not in proxy[proxy.index('fn fetch_segment('):proxy.index('/// 按 compare_exchange')])
check('C13 serve_cached 校验区间不越界且段长与 total 一致',
      all(x in proxy for x in ('if start >= total || seg.is_empty()', 'let expect = (total - start).min(SEGMENT_BYTES) as usize',
                               'seg.len() != expect || start + seg.len() as u64 > total')))
check('C14 INFLIGHT 用 compare_exchange 申请名额，无「先加后判」',
      'fn try_acquire_inflight() -> bool' in proxy
      and 'INFLIGHT.compare_exchange(cur, cur + 1' in proxy
      and 'try_acquire_inflight()' in proxy
      and 'INFLIGHT.fetch_add' not in proxy.split('#[cfg(test)]')[0])
check('C2 后续段后台线程不阻塞首播且失败回收计数',
      'std::thread::Builder::new().spawn(move ||' in proxy
      and 'INFLIGHT.fetch_sub(1, Ordering::SeqCst)' in proxy
      and 'INFLIGHT.fetch_add(1, Ordering::SeqCst)' in proxy)
check('C3 缓存为进程级 OnceLock + Mutex + LRU，锁中毒取回 guard 而非静默丢弃',
      'static CACHE: OnceLock<SegmentCache>' in proxy
      and 'fn lock_state(&self) -> std::sync::MutexGuard' in proxy
      and 'Err(p) => p.into_inner()' in proxy
      and 'st.order.pop_front()' in proxy)
check('C4 并发线程复用共享 ureq Agent，全文件仅 1 处构造 AgentBuilder（另 1 处在注释）',
      proxy.count('let agent = agent();') == 2
      and proxy.count('ureq::AgentBuilder::new()') == 1
      and proxy.count('AgentBuilder::new()') == 2
      and proxy.count('let agent = ureq::AgentBuilder') == 0)
check('C5 fetch_segment 只接受 206 且解析完整 Content-Range，失败上抛',
      'if resp.status() != 206' in proxy and '源站不支持 Range，退回单连接' in proxy
      and '分段响应缺少有效 Content-Range' in proxy
      and 'pub fn content_range(' in proxy and 'pub fn content_range_total' in proxy)
check('C15 区间起点/终点/总长度三重绑定，防错段缓存',
      all(x in proxy for x in ('if last < first || total <= last || total == 0',
                               'if first != a || last > b || last < a',
                               '分段响应区间与请求不符',
                               'let expect = (last - first + 1) as usize',
                               '分段响应超出单段上限')))
check('C6 serve_cached 返回 false 前不写任何响应字节（可安全退回）',
      'fn serve_cached(' in proxy and '-> bool' in proxy
      and proxy[proxy.index('fn serve_cached('):proxy.index('fn serve(mut stream')].count('write_status(') == 1)
check('C7 仅单段对齐 Range 进入并发路径',
      ('if start % SEGMENT_BYTES != 0' in proxy or 'if !start.is_multiple_of(SEGMENT_BYTES)' in proxy)
      and 'let single = match end' in proxy and 'Some(e) => e == start + SEGMENT_BYTES - 1' in proxy
      and 'if single && serve_cached(' in proxy)
check('C8 命中后响应头含正确的 206 / Content-Range / Content-Length',
      all(x in proxy for x in ('write_status(stream, 206, "Partial Content", &extra)',
                               '("Content-Range", format!("bytes {start}-{end}/{total}"))',
                               '("Content-Length", seg.len().to_string())',
                               '("Accept-Ranges", "bytes".to_owned())')))
check('C9 原单连接路径完整保留并可被退回调用',
      'fn serve_direct_with(' in proxy and 'serve_direct_with(&mut stream, &url, &cookie, range)' in proxy
      and 'write_status(stream, 502, "Bad Gateway", &[])' in proxy
      and 'let code: u16 = if status == 206 { 206 } else { 200 };' in proxy)
check('C10 既有安全约束未被破坏：408、MAX_CONNS、LIVE 配对、无生产 unwrap/expect',
      all(x in proxy for x in ('408, "Request Timeout"', 'const MAX_CONNS: usize = 32',
                               'LIVE.fetch_add(1, Ordering::SeqCst)', 'LIVE.fetch_sub(1, Ordering::SeqCst)'))
      and not re.search(r'(?<!// )(?<!\w)\.unwrap\(\)', proxy.split('#[cfg(test)]')[0])
      and '.expect(' not in proxy.split('#[cfg(test)]')[0])

# ---- D 单测与文档/脚本自洽 ----
tests = proxy.split('#[cfg(test)]', 1)[1] if '#[cfg(test)]' in proxy else ''
check('D1 新增 4 个 M3 单测覆盖解析/常量/LRU/计数',
      all(x in tests for x in ('content_range_total_parses_strictly', 'prefetch_constants_match_experiment_k8',
                               'segment_cache_is_lru_and_bounded', 'inflight_counter_is_balanced')))
check('D2 原有 stream_proxy 单测未被删改',
      all(x in tests for x in ('target_parsing_is_strict', 'percent_decode_handles_utf8_and_bad_escape',
                               'range_parsing', 'origin_headers_inject_referer_only_for_known_cdn',
                               'mime_is_explicit', 'conn_limit_is_positive_and_bounded',
                               'live_counter_starts_at_zero')))
check('D3 文档写明 MAX_CONNS 与 MAX_INFLIGHT 是两层计数、未实现自适应降档',
      '两层计数' in doc and '未实现自适应降档' in doc)
check('D4 文档不与既有 P0/P1 重复计收益',
      'P0' in doc and 'P1' in doc and '不重复计入收益' in doc)

# ---- E 包内其它事实未被改动 ----
conf = json.loads(read('src-tauri/tauri.conf.json'))
check('E1 配置与命令面未因 M3 改动', conf['app']['windows'][0]['label'] == 'main'
      and 'externalBin' not in json.dumps(conf))
check('E2 前端未改（M3 纯 Rust 侧）',
      'function prefetchNext(' in read('src/player.js')
      and 'SONGGRAB_M3_PREFETCH' not in read('src/player.js')
      and 'SONGGRAB_M3_PREFETCH' not in read('src/main.js'))

# ---- F 逻辑属性核验（非字符串匹配；用 Python 复刻数值不变量，不冒充执行 Rust） ----
SEG = 256 * 1024
def rust_expect(total, start):
    return min(total - start, SEG) if start < total else -1

cases = [(300000, 0), (300000, SEG), (1234567, 0), (1234567, 4 * SEG),
         (SEG, 0), (SEG * 16, SEG * 15), (SEG * 16 - 1, SEG * 15)]
check('F1 所有采样点：应得长度恒为正且不超过单段上限',
      all(0 < rust_expect(t, s) <= SEG for t, s in cases))
check('F2 所有采样点：按应得长度构造的 Content-Range 不越界',
      all(s + rust_expect(t, s) <= t for t, s in cases))
check('F3 越界/短段缓存必被长度校验挡下',
      all((lambda e: e <= 0 or s + e > t or e != rust_expect(t, s))(v)
          for t, s in cases for v in (0, 1, rust_expect(t, s) + 1, SEG + 1)))
check('F4 连续窗口与候选窗口的段数上界自洽',
      (4 + 8 <= 16) and all((s // SEG) < (t + SEG - 1) // SEG for t, s in cases))

print(f'\nM3 静态断言: {len(PASS)} PASS / {len(FAIL)} FAIL')
print('注：F 组为数值不变量的 Python 复刻，不等于执行 Rust 单测或真机行为验证')
for f in FAIL:
    print('  -', f)
sys.exit(1 if FAIL else 0)
