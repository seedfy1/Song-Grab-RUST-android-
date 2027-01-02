//! L3 · Android Media3 播放层 JNI 薄适配（S3/v1）。
//! INV-05：panic 不过 JNI；所有 JNI 调用在 catch_unwind 内执行，错误只记
//! FeiyuPlayback ERROR 级日志并返回可分类结果，不向 Java 抛异常。

use jni::objects::{JObject, JValue};
use jni::JNIEnv;
use tauri::{AppHandle, Manager, Wry};

fn load_bridge_class<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject<'local>,
) -> Result<jni::objects::JClass<'local>, String> {
    let act_cls = env
        .get_object_class(activity)
        .map_err(|e| format!("get_object_class: {e}"))?;
    let loader = env
        .call_method(&act_cls, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .map_err(|e| {
            let _ = env.exception_clear();
            format!("getClassLoader: {e}")
        })?
        .l()
        .map_err(|e| format!("getClassLoader l: {e}"))?;
    let cname = env
        .new_string("com.songgrab.app.FeiyuPlaybackBridge")
        .map_err(|e| format!("new_string class: {e}"))?;
    let cls_obj = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&cname)],
        )
        .map_err(|e| {
            let _ = env.exception_clear();
            format!("loadClass: {e}")
        })?
        .l()
        .map_err(|e| format!("loadClass l: {e}"))?;
    Ok(jni::objects::JClass::from(cls_obj))
}

fn call_bridge<'a>(
    env: &mut JNIEnv<'a>,
    activity: &JObject<'a>,
    action: &str,
    url: &str,
    title: &str,
    artist: &str,
    art: &str,
    position_ms: i64,
) -> Result<(), String> {
    // wry 原生线程的 JNIEnv 走系统类加载器，FindClass 找不到应用类；
    // 改由 Activity 的 ClassLoader.loadClass 取引用（ActivityClassLoader 修复）。
    let cls = load_bridge_class(env, activity)?;
    let s_title = env.new_string(title).map_err(|e| format!("new_string title: {e}"))?;
    let s_artist = env.new_string(artist).map_err(|e| format!("new_string artist: {e}"))?;
    let s_art = env.new_string(art).map_err(|e| format!("new_string art: {e}"))?;
    let (method, sig, extra): (&str, &str, Option<(jni::objects::JString, jni::objects::JString)>) =
        match action {
            "play" => {
                let s_url = env.new_string(url).map_err(|e| format!("new_string url: {e}"))?;
                (
                    "play",
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
                    Some((s_url, s_title)),
                )
            }
            "pause" => ("pause", "(Landroid/content/Context;)V", None),
            "resume" => ("resume", "(Landroid/content/Context;)V", None),
            "stop" => ("stop", "(Landroid/content/Context;)V", None),
            "seek" => ("seek", "(Landroid/content/Context;J)V", None),
            other => return Err(format!("unknown action: {other}")),
        };
    match extra {
        Some((s_url, s_title)) => {
            let args = [
                JValue::Object(activity),
                JValue::Object(&s_url),
                JValue::Object(&s_title),
                JValue::Object(&s_artist),
                JValue::Object(&s_art),
            ];
            env.call_static_method(cls, method, sig, &args)
                .map_err(|e| format!("call_static_method {method}: {e}"))?;
        }
        None if action == "seek" => {
            let args = [JValue::Object(activity), JValue::Long(position_ms)];
            env.call_static_method(cls, method, sig, &args)
                .map_err(|e| format!("call_static_method {method}: {e}"))?;
        }
        None => {
            let args = [JValue::Object(activity)];
            env.call_static_method(cls, method, sig, &args)
                .map_err(|e| format!("call_static_method {method}: {e}"))?;
        }
    }
    Ok(())
}

/// 异步把播放指令投递到 WebView 主线程的 JNI 环境，立即返回不阻塞 UI。
pub fn dispatch(
    app: &AppHandle<Wry>,
    action: String,
    url: String,
    title: String,
    artist: String,
    art: String,
    position_ms: i64,
) -> Result<(), String> {
    let webview = app
        .webview_windows()
        .values()
        .next()
        .ok_or_else(|| "no webview window available".to_string())?
        .clone();
    let action_tag = action.clone();
    webview
        .with_webview(move |w| {
            w.jni_handle().exec(move |env, activity, _webview| {
                let guarded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Err(e) = call_bridge(
                        env,
                        activity,
                        &action,
                        &url,
                        &title,
                        &artist,
                        &art,
                        position_ms,
                    ) {
                        crate::android_log::playback(&format!("jni {action} failed: {e}"));
                    } else {
                        crate::android_log::playback(&format!("jni {action} dispatched"));
                    }
                }));
                if guarded.is_err() {
                    crate::android_log::playback(&format!("jni {action} panic caught (INV-05)"));
                }
            });
        })
        .map_err(|e| format!("with_webview: {e}"))?;
    crate::android_log::playback(&format!("dispatch {action_tag} queued"));
    Ok(())
}

/// 前端唯一遥控器 `src/nativeAudio.js` 的原生入口（INV-03 / E-01）。
/// 只接受本地文件/直链 URL，状态权威在 Media3 ExoPlayer / MediaSession，本命令只返回投递结果。
#[cfg(target_os = "android")]
#[tauri::command]
pub fn feiyu_playback_command(
    app: tauri::AppHandle<Wry>,
    action: String,
    url: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    art: Option<String>,
    position_ms: Option<i64>,
) -> Result<(), String> {
    dispatch(
        &app,
        action,
        url.unwrap_or_default(),
        title.unwrap_or_default(),
        artist.unwrap_or_default(),
        art.unwrap_or_default(),
        position_ms.unwrap_or(0),
    )
}
