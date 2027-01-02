//! L1 多源能力状态：Go 编译的 sidecar 已由 Rust 进程内实现取代。
//!
//! 重写前：把 Go 编译的 `music-dl-sidecar-x86_64-pc-windows-msvc.exe` 字节用 编译期字节注入宏
//! 编进主程序、运行期以临时文件原子改名方式自释放，随后经 `StdCommandRunner` 起子进程调用
//! （统一信封契约）。重写后：Go CLI 已由 `music-dl-sidecar-rs` 用 Rust 重写，生产装配走
//! `rust_sidecar_runner::InProcessRunner`，不再编译、不再释放、不再启动任何 Go 二进制；`MusicDlSidecar`
//! 的统一信封、退出码与「cookie 只传路径」契约逐字不变。
//!
//! 本模块只保留进程内装配标识与诊断文本。重写前的 `release_path` / `needs_write` /
//! `ensure_at` 释放 API 已删除，不保留永不调用的死代码伪装成兼容层。

/// 进程内实现标识：`InProcessRunner` 保留 program 入参以兼容旧调用契约，但不使用它。
pub const RUST_IN_PROCESS_PROGRAM: &str = "rust://music-dl-sidecar-rs";

/// Android 侧 Go 后端在 `nativeLibraryDir` 下的文件名（ADR-0009：包管理器解到只读可执行目录）。
#[cfg(target_os = "android")]
pub const GO_SIDECAR_FILE_NAME: &str = "libmusic-dl-sidecar.so";

/// Android 侧经 JNI/Context 读 `ApplicationInfo.nativeLibraryDir`。
///
/// 只读 `nativeLibraryDir`（只读可执行目录），不自释放、不写可写目录（W^X）；
/// 取不到时返回 None，由 `ensure_program` 回落进程内标识，不 panic、不伪造路径（INV-10）。
#[cfg(target_os = "android")]
pub fn android_native_library_dir() -> Option<String> {
    use tauri::tao::platform::android::prelude::{
        jni, main_android_context, JNIEnv, JObject, JString,
    };

    fn read_dir(env: &mut JNIEnv<'_>, activity: &JObject<'_>) -> Option<String> {
        let app_info = env
            .call_method(
                activity,
                "getApplicationInfo",
                "()Landroid/content/pm/ApplicationInfo;",
                &[],
            )
            .ok()?
            .l()
            .ok()?;
        let dir = env
            .get_field(&app_info, "nativeLibraryDir", "Ljava/lang/String;")
            .ok()?
            .l()
            .ok()?;
        let dir = JString::from(dir);
        let dir: String = env.get_string(&dir).ok()?.into();
        (!dir.is_empty()).then_some(dir)
    }

    let context = main_android_context()?;
    let vm = unsafe { jni::JavaVM::from_raw(context.java_vm.cast()) }.ok()?;
    let mut env = vm.attach_current_thread_as_daemon().ok()?;
    let activity = unsafe { JObject::from_raw(context.context_jobject.cast()) };
    read_dir(&mut env, &activity)
}

/// 装配入口：Android 上指向 `nativeLibraryDir/libmusic-dl-sidecar.so`（只读可执行），
/// 其余平台与取不到时回落进程内标识；不释放任何字节、不回落裸名、不依赖可写程序目录。
pub fn ensure_program() -> String {
    #[cfg(target_os = "android")]
    {
        if let Some(dir) = android_native_library_dir() {
            let candidate = std::path::Path::new(&dir).join(GO_SIDECAR_FILE_NAME);
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    RUST_IN_PROCESS_PROGRAM.to_owned()
}

/// 诊断用：如实说明多源能力已由 Rust 进程内实现，跨平台可用，不打印字节或敏感路径。
pub fn status_text() -> String {
    "多源能力：已内嵌主程序（Rust 进程内实现）".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_is_in_process_marker() {
        assert_eq!(ensure_program(), RUST_IN_PROCESS_PROGRAM);
        assert!(RUST_IN_PROCESS_PROGRAM.starts_with("rust://"));
    }

    #[test]
    fn status_text_is_honest_about_rust_implementation() {
        assert!(status_text().starts_with("多源能力："));
        assert!(status_text().contains("Rust 进程内实现"));
    }
}
