# contracts/ 单一事实源（Δ-06）

`feiyu.toml` 是**唯一真相**。`generated/` 下所有文件由 `scripts/gen-contracts.sh` 派生，**禁止手改**。

派生关系：

| 真相 | 生成物 | 消费方 |
|---|---|---|
| `[[commands]]` | `generated/command_whitelist.json`（desktop / android 双白名单） | `l5/commands.rs` 与 `android.rs`（S2/S8 接入）、INV-04 |
| `[[capabilities]]` | `generated/capabilities.android.json` | `src-tauri/capabilities/android.json`（S1）、C-06 |
| `[[errors]]` | `generated/error_codes.md` | `docs/error-codes.md`、`G5-5` 字典闭环 |
| `[[events]]` | `generated/event_names.txt` | `docs/event-schema.md`、G5-1 事件覆盖 |
| `[[dtos]]` | `generated/bindings/feiyu.ts` | `nativeAudio.ts` / `platform.ts`（ts-rs 正式接入前先用生成声明）、C-02 |
| 全部 | `generated/contracts.snap` | insta 快照基线、`gate.sh G1` 漂移检查 |

**工作流**：改 `feiyu.toml` → `bash scripts/gen-contracts.sh` → `bash scripts/gate.sh G1`（内含 `--check`）→ 提交。
任何"改了代码没改生成物"或反之，G1 都会以 `CONTRACT_DRIFT` 失败。

`[U]` 标记项在 `docs/version-pins.md` 与 S2/S8 工单里逐步消掉，不阻塞 S0 出包。
