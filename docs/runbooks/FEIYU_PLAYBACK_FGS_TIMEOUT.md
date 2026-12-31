# FEIYU_PLAYBACK_FGS_TIMEOUT

1. **Metadata**：severity=warn / 层=Kotlin / `INV-01`、`C-04` / 步骤 S3、S5
2. **Summary**：Media3 前台态 600000 ms 窗口异常，播放服务被回收。
3. **Impact**：锁屏/切后台后停播；属**开窗验收盲区**，静态断言挡不住。
4. **Prerequisites**：`FeiyuPlayback:*` logcat、`adb bugreport`、`fgs.state` 事件、`Perfetto` 轨迹。
5. **Triage**：看 `fgs.state` 与 `DEFAULT_FOREGROUND_SERVICE_TIMEOUT_MS=600000`；Media3 1.6.0-beta01 起暂停后**额外保持前台态 10 分钟**，`player.pause()` 不能再用于 `onTaskRemoved`，须 `pauseAllPlayersAndStopSelf()`；用 `am_anr` / `/data/anr` 排除 ANR。
6. **Mitigation**：让 `MediaSessionService` 自管前台态与通知，App 不调 `startForegroundService`；P1 的 `:playback` 独立进程规避 wry #1901。
7. **Verification**：熄屏 ≥600000 ms 不断音、通知/锁屏控件可用、切应用返回不断音（G3 打勾）。
8. **Rollback**：关 `native_queue` 等 flag；必要时回退插件 vendor 版（`nativeAudio.ts` 保证前端不受波及）。
9. **Escalation**：伴随渲染进程被杀 → S5 独立进程工单。
10. **Related**：`ADR-0004`、`v4 F-07/F-08`、`S12` 上游跟进。
11. **Changelog**：S0 登记；状态 ⏳ 待 S3 真机开窗验收。

## Detect 类行动项
S3 埋 `fgs.state` / `focus.change` / `media.button` / `svc.*`；G3 加熄屏时长打勾；真机 diag bundle 强制采集。
