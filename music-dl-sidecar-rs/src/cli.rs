//! 对齐 Go `cmd/music-dl-sidecar/main.go`：flag、cookie、分发、退出码、stdout 信封。
//!
//! command 必须是第一个参数（标准库 flag 在非 flag 参数处停止解析）；
//! stdout 严格一行 JSON，stderr 只写诊断/flag 报错文本，进程退出码与 error.exit 一致。

use crate::commands::{self, CookieStore, Options};
use crate::contract;
use crate::providers;
use crate::search_server;

/// 一次 CLI 调用的可捕获结果，供 Rust 进程内 runner（无子进程）复用。
#[derive(Debug, Clone, Default)]
pub struct CliOutcome {
    pub stdout: String,
    pub stderr: String,
    pub exit: i32,
}

impl CliOutcome {
    fn from_envelope(env: &contract::Envelope, stderr: String, exit: i32) -> Self {
        Self { stdout: contract::write(env), stderr, exit }
    }
}

pub fn usage_text() -> String {
    format!(
        "music-dl-sidecar <command> [flags]  (command must be the first argument)\n\
         commands: {}\n\
         flags: --source --keyword --id --quality --link --cookie-file --song --key --category --limit --page --available --version\n",
        commands::command_list().join(", ")
    )
}

/// Go `flag` 包口径：单横线 `-name` 与双横线 `--name` 等价，
/// `-name value` / `-name=value` / bool flag 均支持；遇到非 flag 参数停止。
pub fn parse_flags(args: &[String]) -> Result<Options, String> {
    let mut opt = Options { page: 1, ..Options::default() };
    let mut i = 0usize;
    while i < args.len() {
        let arg = &args[i];
        if !arg.starts_with('-') || arg == "-" {
            break; // flag 在非 flag 参数处停止解析，与 Go 标准库一致
        }
        // Go flag 剥 1~2 个前导横线后取 name。
        let body = arg.strip_prefix("--").unwrap_or_else(|| &arg[1..]);
        let (name, inline) = match body.split_once('=') {
            Some((n, v)) => (n, Some(v.to_owned())),
            None => (body, None),
        };
        let bool_flag = matches!(name, "available" | "version");
        let value = if bool_flag {
            match inline.as_deref() {
                Some(v) => v.to_owned(),
                None => "true".to_owned(),
            }
        } else {
            match inline {
                Some(v) => v,
                None => {
                    i += 1;
                    if i >= args.len() {
                        return Err(format!("flag needs an argument: -{name}"));
                    }
                    args[i].clone()
                }
            }
        };
        match name {
            "source" => opt.source = value,
            "keyword" => opt.keyword = value,
            "id" => opt.id = value,
            "quality" => opt.quality = value,
            "link" => opt.link = value,
            "cookie-file" => opt.cookie_file = value,
            "song" => opt.song_json = value,
            "key" => opt.key = value,
            "category" => opt.category = value,
            "limit" => opt.limit = parse_go_int(name, &value)?,
            "page" => opt.page = parse_go_int(name, &value)?,
            "available" => opt.available = parse_go_bool(name, &value)?,
            "version" => opt.show_ver = parse_go_bool(name, &value)?,
            _ => return Err(format!("flag provided but not defined: -{name}")),
        }
        i += 1;
    }
    Ok(opt)
}

/// 当前进制数字判定（Go `underscoreOK` 用同一套 base 约束）。
fn is_digit_of(c: u8, base: u32) -> bool {
    let v = match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'a'..=b'z' => (c - b'a') as u32 + 10,
        b'A'..=b'Z' => (c - b'A') as u32 + 10,
        _ => return false,
    };
    v < base
}

/// 对齐 Go `flag.intValue.Set` → `strconv.ParseInt(s, 0, strconv.IntSize)`：
/// base 0（0x/0o/0b 前缀、前导 0 八进制）、64 位范围、base0 才允许下划线。
/// 错误文本对齐 Go `flag.failf` 包装的 `*strconv.NumError.Error()`。
fn parse_go_int(name: &str, value: &str) -> Result<i64, String> {
    go_parse_int(value).map_err(|reason| format!(
        "invalid value \"{value}\" for flag -{name}: strconv.ParseInt: parsing \"{value}\": {reason}"
    ))
}

fn go_parse_int(s: &str) -> Result<i64, &'static str> {
    if s.is_empty() {
        return Err("invalid syntax");
    }
    let (neg, mut body) = match s.as_bytes()[0] {
        b'+' => (false, &s[1..]),
        b'-' => (true, &s[1..]),
        _ => (false, s),
    };
    if body.is_empty() {
        return Err("invalid syntax");
    }
    let mut base = 10u32;
    // Go `underscoreOK`：`_` 只允许出现在「base 前缀之后」或「两个当前进制数字之间」。
    // 剥掉 0x/0o/0b 前缀后要记住 had_prefix，否则会把 `_1` 误当成 `0x_1` 接受。
    let mut had_prefix = false;
    if body.starts_with('0') && body.len() >= 2 {
        match body.as_bytes()[1] {
            b'x' | b'X' => { base = 16; body = &body[2..]; had_prefix = true; }
            b'o' | b'O' => { base = 8; body = &body[2..]; had_prefix = true; }
            b'b' | b'B' => { base = 2; body = &body[2..]; had_prefix = true; }
            _ => { base = 8; }
        }
    }
    let cleaned;
    let digits = if body.contains('_') {
        let bs = body.as_bytes();
        for (i, &c) in bs.iter().enumerate() {
            if c != b'_' { continue; }
            // 后一字符必须是当前进制数字；前一字符必须是数字，或 i==0 且刚剥过前缀。
            if i + 1 >= bs.len() || !is_digit_of(bs[i + 1], base) { return Err("invalid syntax"); }
            if i == 0 {
                if !had_prefix { return Err("invalid syntax"); }
            } else if !is_digit_of(bs[i - 1], base) {
                return Err("invalid syntax");
            }
        }
        cleaned = body.replace('_', "");
        if cleaned.is_empty()
            || cleaned.bytes().any(|c| !is_digit_of(c, base)) {
            return Err("invalid syntax");
        }
        cleaned.as_str()
    } else { body };
    let un = u64::from_str_radix(digits, base).map_err(|e| match e.kind() {
        std::num::IntErrorKind::PosOverflow | std::num::IntErrorKind::NegOverflow => "value out of range",
        _ => "invalid syntax",
    })?;
    // Go ParseInt bitSize=64：cutoff = 1<<63，负号端可取到 i64::MIN。
    let cutoff: u64 = 1u64 << 63;
    if (!neg && un >= cutoff) || (neg && un > cutoff) {
        return Err("value out of range");
    }
    if neg {
        if un == cutoff { Ok(i64::MIN) } else { Ok(-(un as i64)) }
    } else {
        Ok(un as i64)
    }
}

/// 对齐 Go `strconv.ParseBool`（flag 包 bool 值）：只认
/// 1/t/T/TRUE/true/True 与 0/f/F/FALSE/false/False，其它值报解析错误。
fn parse_go_bool(name: &str, value: &str) -> Result<bool, String> {
    match value {
        "1" | "t" | "T" | "TRUE" | "true" | "True" => Ok(true),
        "0" | "f" | "F" | "FALSE" | "false" | "False" => Ok(false),
        _ => Err(format!("invalid boolean value \"{value}\" for flag -{name}: parse error")),
    }
}

fn envelope_outcome(cmd: &str, source: &str, code: &str, message: &str, exit: i32, stderr: String) -> CliOutcome {
    CliOutcome::from_envelope(&contract::err(cmd, source, code, message, exit), stderr, exit)
}

/// 把自研音源实现装进 `providers::PROVIDER_FACTORY`（OnceLock::set 幂等）。
/// 只实现 trait 不注入不生效：`make_client` 优先读该工厂，否则回落基线 `MusicLibClient`。
fn install_providers() {
    providers::set_provider_factory(providers::qq::factory);
}

/// 进程内分发：覆盖 23 个信封命令；`search-server` 是常驻命令，只在 CLI 二进制形态提供。
pub fn run_in_process(argv: &[String]) -> CliOutcome {
    install_providers();
    // 与 Go `run(argv)` 同序：空命令先报 usage，不读 cookie 文件。
    if argv.is_empty() {
        let stderr = usage_text();
        return envelope_outcome("", "", contract::CODE_USAGE, "missing command", contract::EXIT_USAGE, stderr);
    }
    let mut cmd = argv[0].trim().to_lowercase();
    let opt = match parse_flags(&argv[1..]) {
        Ok(o) => o,
        Err(e) => return envelope_outcome(&cmd, "", contract::CODE_USAGE, &e, contract::EXIT_USAGE, format!("{e}\n")),
    };
    if opt.show_ver {
        cmd = "version".to_owned();
    }
    let store = match CookieStore::load(&opt.cookie_file) {
        Ok(s) => s,
        Err(e) => return envelope_outcome(&cmd, &opt.source, contract::CODE_USAGE, &e, contract::EXIT_USAGE, String::new()),
    };
    // 常驻本地 HTTP sidecar：进程内 runner 不提供（与 Go 由父进程单独启动的形态一致）。
    if cmd == "search-server" {
        return CliOutcome {
            stdout: String::new(),
            stderr: "search-server requires a standalone process\n".to_owned(),
            exit: contract::EXIT_GENERIC,
        };
    }
    let env = commands::execute(&cmd, &opt, &store);
    let exit = env.error.as_ref().map(|e| e.exit).unwrap_or(contract::EXIT_OK);
    CliOutcome::from_envelope(&env, String::new(), exit)
}

/// CLI 二进制形态：完整 24 命令（含常驻 `search-server`）。
pub fn run(argv: &[String]) -> CliOutcome {
    install_providers();
    if argv.first().map(|s| s.trim().to_lowercase()).as_deref() != Some("search-server") {
        return run_in_process(argv);
    }
    let opt = match parse_flags(&argv[1..]) {
        Ok(o) => o,
        Err(e) => return envelope_outcome("search-server", "", contract::CODE_USAGE, &e, contract::EXIT_USAGE, format!("{e}\n")),
    };
    let store = match CookieStore::load(&opt.cookie_file) {
        Ok(s) => s,
        Err(e) => return envelope_outcome("search-server", &opt.source, contract::CODE_USAGE, &e, contract::EXIT_USAGE, String::new()),
    };
    match search_server::serve(&store) {
        Ok(()) => CliOutcome { stdout: String::new(), stderr: String::new(), exit: contract::EXIT_OK },
        Err(e) => CliOutcome {
            stdout: String::new(),
            stderr: format!("{e}\n"),
            exit: contract::EXIT_GENERIC,
        },
    }
}

/// 真实进程入口：stdout/stderr 落盘后返回退出码（与 Go `os.Exit(run(os.Args[1:]))` 一致）。
pub fn main_entry(argv: &[String]) -> i32 {
    let out = run(argv);
    if !out.stdout.is_empty() {
        print!("{}", out.stdout);
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
    if !out.stderr.is_empty() {
        eprint!("{}", out.stderr);
    }
    out.exit
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> { v.iter().map(|s| (*s).to_owned()).collect() }

    #[test]
    fn missing_command_is_reported_before_cookie_load() {
        // 空 argv 时不读 cookie 文件：usage 的 message 恒为 missing command。
        let out = run_in_process(&args(&[]));
        let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
        assert_eq!(out.exit, 2);
        assert_eq!(v["error"]["message"], "missing command");
        assert!(!out.stderr.contains("read cookie file"));
        assert!(out.stderr.contains("--cookie-file"));
        // 首参被当命令名时，flag 解析在此之前停止；不会去读不存在的 cookie 文件。
        let out = run_in_process(&args(&["--cookie-file", "/nonexistent/cookies.json"]));
        let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
        assert_eq!(out.exit, 2);
        assert_eq!(v["error"]["message"], "missing --source");
    }

    #[test]
    fn missing_command_is_usage_2() {
        let out = run_in_process(&args(&[]));
        assert_eq!(out.exit, 2);
        assert!(out.stderr.contains("command must be the first argument"));
        let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
        assert_eq!(v["error"]["code"], "usage");
    }

    #[test]
    fn command_must_be_first_arg() {
        let out = run_in_process(&args(&["--source", "netease", "search"]));
        assert_eq!(out.exit, 2, "Go flag 在非 flag 参数处停止解析");
    }

    #[test]
    fn version_flag_equals_version_command() {
        let a = run_in_process(&args(&["version"]));
        let b = run_in_process(&args(&["help", "--version"]));
        assert_eq!(a.exit, 0);
        assert_eq!(serde_json::from_str::<serde_json::Value>(a.stdout.trim()).unwrap_or_default()["data"]["version"],
                   serde_json::from_str::<serde_json::Value>(b.stdout.trim()).unwrap_or_default()["data"]["version"]);
    }

    #[test]
    fn flags_parse_inline_and_separate() {
        let o = parse_flags(&args(&["--source=qq", "--keyword", "晴天", "--limit", "3", "--available"])).unwrap_or_default();
        assert_eq!(o.source, "qq");
        assert_eq!(o.keyword, "晴天");
        assert_eq!(o.limit, 3);
        assert_eq!(o.page, 1);
        assert!(o.available);
    }

    #[test]
    fn single_dash_flags_match_go_flag_package() {
        let out = run_in_process(&args(&["help", "-version"]));
        assert_eq!(out.exit, 0);
        let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
        assert_eq!(v["data"]["version"], "0.1.0");
        let o = parse_flags(&args(&["-source=qq", "-keyword", "晴天", "-limit", "3"])).unwrap_or_default();
        assert_eq!(o.source, "qq");
        assert_eq!(o.keyword, "晴天");
        assert_eq!(o.limit, 3);
    }

    #[test]
    fn bool_flag_rejects_values_go_would_reject() {
        assert!(parse_flags(&args(&["--available=yes"])).is_err());
        assert!(parse_flags(&args(&["--available=maybe"])).is_err());
        assert!(parse_flags(&args(&["--available=T"])).unwrap_or_default().available);
        assert!(!parse_flags(&args(&["--version=False"])).unwrap_or_default().show_ver);
    }

    #[test]
    fn bad_flag_is_usage_2_with_stderr_diagnostic() {
        let out = run_in_process(&args(&["search", "--limit", "x"]));
        assert_eq!(out.exit, 2);
        assert!(!out.stderr.is_empty());
        assert_eq!(serde_json::from_str::<serde_json::Value>(out.stdout.trim()).unwrap_or_default()["error"]["exit"], 2);
    }

    #[test]
    fn int_flags_match_go_strconv_parse_int_base0_64bit() {
        // Go `strconv.Atoi` == `ParseInt(s, 10, 0)`，而 flag 包 int 用 base 0、IntSize=64。
        assert_eq!(parse_go_int("limit", "3").unwrap_or_default(), 3);
        assert_eq!(parse_go_int("limit", "0x10").unwrap_or_default(), 16);
        assert_eq!(parse_go_int("limit", "010").unwrap_or_default(), 8);
        assert_eq!(parse_go_int("limit", "1_000").unwrap_or_default(), 1000);
        assert_eq!(parse_go_int("limit", "2147483648").unwrap_or_default(), 2147483648);
        assert_eq!(parse_go_int("limit", "-9223372036854775808").unwrap_or(i64::MAX), i64::MIN);
        assert!(parse_go_int("limit", "9223372036854775808").unwrap_err().contains("value out of range"));
        assert!(parse_go_int("limit", "x").unwrap_err().contains("strconv.ParseInt: parsing"));
    }

    #[test]
    fn underscores_match_go_underscore_ok() {
        // Go base0 合法：数字之间、或 base 前缀之后；非法：前导、尾部、连续、非当前进制。
        assert_eq!(parse_go_int("limit", "1_000").unwrap_or_default(), 1000);
        assert_eq!(parse_go_int("limit", "0x_10").unwrap_or_default(), 16);
        assert_eq!(parse_go_int("limit", "0_10").unwrap_or_default(), 8);
        for bad in ["_1", "+_1", "-_1", "1_", "1__0", "_", "0x_", "0x_g", "1_0z"] {
            assert!(parse_go_int("limit", bad).is_err(), "Go 应拒绝 {bad}");
        }
    }

    #[test]
    fn stdout_is_exactly_one_json_line() {
        let out = run_in_process(&args(&["sources"]));
        assert!(out.stdout.ends_with('\n'));
        assert_eq!(out.stdout.matches('\n').count(), 1);
        assert_eq!(out.exit, 0);
    }
}
