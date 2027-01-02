# S3/v1 · 同进程 Media3 播放层（唯一变量）

- 路线（不重辩）：Tauri 2 移动 + 系统 WebView 同一份前端 + 同进程 Media3 `MediaSessionService`；P1 才拆 `:playback` 独立进程。
- 唯一变量：新增 Android 播放层（Kotlin Service/Bridge + Manifest/Gradle 注入 + Rust JNI 桥 + 前端 `nativeAudio.js` 唯一遥控器），不改动 S2-GO/v6.4 的 cgo ELF 与 StdCommandRunner 装配。
- 不变项：cgo ELF `006b6aa6…`、StdCommandRunner 生产接线、三 tag ERROR 级、G10/G9/G8/G7、G0/G1/G4/G5（16/0/8）、`gen-contracts.sh --check`。

## 文件清单
| 文件 | 作用 |
| --- | --- |
| `android/playback/FeiyuPlaybackService.kt` | `MediaSessionService`；ExoPlayer `audioFocus=true`；`DefaultMediaNotificationProvider`；`setForegroundServiceTimeoutMs(600_000L)`；`onTaskRemoved` 未播放时 `pauseAllPlayersAndStopSelf()`；全 `Log.e("FeiyuPlayback", …)` 适配 HONOR logd |
| `android/playback/FeiyuPlaybackBridge.kt` | `@JvmStatic play/pause/resume/stop/seek` → Intent 投递 Service |
| `scripts/inject-android-playback.sh` | `tauri android init` 之后幂等注入 Kotlin 两文件、3 权限、`foregroundServiceType="mediaPlayback"` service 声明、Media3 1.6.1 两依赖 |
| `src-tauri/src/l6_android_playback.rs` | `feiyu_playback_command` + `webview.jni_handle().exec` + `catch_unwind`（INV-05）；只记 `FeiyuPlayback` ERROR 级日志 |
| `src-tauri/src/l0/android_log.rs` | `log_init` 播放层诊断文案更新为 `playback layer ready (S3); Media3 session pending` |
| `src-tauri/Cargo.toml` | `[target.'cfg(target_os = "android")'.dependencies] jni = "0.21"`（与 wry 同版本） |
| `src-tauri/src/lib.rs` | cfg(android) 注册 `l6_android_playback` 与 `feiyu_playback_command` |
| `src/nativeAudio.js` | `window.NativeAudio` 唯一遥控器（INV-03）：Android 走 `feiyu_playback_command`，桌面维持 `<audio>` |
| `src/index.html` | 在 `main.js` 之前引入 `nativeAudio.js` |
| `src/player.js` | 4 处最小分支：Android 播放/暂停/停止/跳转切到 `NativeAudio`，不启动 WebView `<audio>`（INV-01） |
| `scripts/gate-s3-playback.sh` | S3 18 项静态门禁（0 fail） |
| `.github/workflows/s3-playback.yml` | 复制 `go-apk-v6.yml` + S3 静态门禁 + init 后注入播放层；不覆盖 `go-apk-v6.yml` |

## 待真机开窗验收（S3 盲区）
1. 熄屏 ≥600000ms 不断音（F-07 / DEFAULT_FOREGROUND_SERVICE_TIMEOUT_MS）。
2. 通知/锁屏控件（播放/暂停/下一首/封面）与通知点击恢复。
3. 切应用返回、最近任务划掉（F-08 `pauseAllPlayersAndStopSelf` 语义）。
4. 音频焦点（导航降音量 / 永久丢失暂停）、蓝牙耳机按键。
5. 返回键层级、旋转/字体缩放/深色模式重建不白屏。
6. `FeiyuPlayback` ERROR 级真实事件与 `FeiyuCore`/`FeiyuBridge` 三 tag 共存；无 `FEIYU_JNI_PANIC_GUARD`。
