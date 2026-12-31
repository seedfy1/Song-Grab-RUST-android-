# Rust 工程规则文件（L0 起，P2–P5 复用同一张验收表）

> 依据：`SongGrab_后端分层重写指导.md` §8.1「规则文件 + clippy 是有效缓解，不是可选项」、§8.2 七类失败模式、§10 验证清单。
> 性质：工程纪律的落盘载体。每次 `cargo clippy` 之后按本表逐条过一遍，不能只看 Exit Code。

## 一、分层依赖（硬约束）

| 层 | 允许依赖 | 禁止 |
|---|---|---|
| L0 基础设施 | 标准库 + serde + serde_json | `tauri::`、`reqwest`、`Command::new` 实际调用、领域规则、trait |
| L2 端口 | L0 | 具体实现、外部进程 |
| L3 领域 | L0 + L2 trait | `tauri::`、`Command::new`、`reqwest`、`unwrap()` |
| L1 适配 | L0 + L2 | 领域规则 |
| L4/L5/L6 | 向内依赖 | 反向依赖、跨层直连 |

依赖只向内：下层不得引用上层。

## 二、§8.2 七类失败模式逐条

1. **clone 税**：只读参数用 `&str` / `&[T]`；禁止为「先编译过」到处 `.clone()`。需要所有权时用 `into()` 明确表达。
2. **生命周期**：P1 无跨层异步、无 `'static` 需求；不滥用 `'a`、不 `Box::leak`。确有时必须写清理由。
3. **错误处理**：手写 `Display` + `Error` + `From` 实现 thiserror 风格；非测试代码禁 `unwrap()` / `expect()`；不引入 `anyhow` 丢类型；L3 以上不解析原始 stderr。
4. **async / trait**：P1 不定义 trait、不 `tokio::spawn`、不跨 `.await` 持 `Mutex`；不以 `Box<dyn>` 掩盖泛型选择。
5. **unsafe / 可见性**：L0 禁 `unsafe`（确需必须写 `// SAFETY:` 说明）；无谓 `pub` 不出现；模块私有边界保持最小。
6. **层次污染**：L0 无 `tauri::` / `Command::new` / `reqwest`；层间不传裸 `serde_json::Value`（用具体 DTO / 具名 `Map` 类型）。
7. **测试**：每条实现配纯逻辑单测（错误码映射、DTO serde 往返、遮罩、配置读取、子进程结果）；无理由不加 crate；开窗/联网测试单列、不进默认 `cargo test`。

## 三、逐条 clippy 配置

- 基线：加 L0 之前现场实测 `cargo clippy --offline` = Exit 0 / warning 0。
- 判据：每阶段之后 warning 数不得高于基线；出现新 warning 按上表归类逐条判定，不许用 `#[allow]` 掩盖。
- 命令统一带 `--offline`；TMP/TEMP/TMPDIR 设到 `_toolchain/tmp`，避免 `LINK : fatal error LNK1104`（系统临时目录占用，非代码问题）。

## 四、环境（Windows 现场事实，与指导 §0 并列登记）

```
CARGO_HOME  = D:/DSH work/_toolchain/cargo
RUSTUP_HOME = D:/DSH work/_toolchain/rustup
PATH       += D:/DSH work/_toolchain/rustup/toolchains/stable-x86_64-pc-windows-msvc/bin
TMP/TEMP/TMPDIR = D:/DSH work/_toolchain/tmp
```

MSYS 路径 `/d/DSH work/...` 当 `CARGO_HOME` 会报 `could not create home directory ... os error 5`。
