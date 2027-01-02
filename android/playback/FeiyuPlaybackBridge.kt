package com.songgrab.app

import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log

/**
 * JNI 薄适配入口（INV-05：panic 不过 JNI；Rust 侧所有 JNI 调用均 catch_unwind 包裹）。
 * 同进程播放层：只向 FeiyuPlaybackService 投递 Intent，Media3 ExoPlayer / MediaSession
 * 是播放状态唯一权威源（INV-01）。
 */
object FeiyuPlaybackBridge {
  private const val TAG = "FeiyuPlayback"

  private fun send(context: Context, intent: Intent) {
    intent.setClass(context, FeiyuPlaybackService::class.java)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      context.startForegroundService(intent)
    } else {
      context.startService(intent)
    }
  }

  @JvmStatic
  fun play(context: Context, url: String, title: String, artist: String, art: String) {
    val host = try { android.net.Uri.parse(url).host.orEmpty() } catch (_: Exception) { "<invalid>" }
    Log.e(TAG, "bridge play host=$host title=$title")
    val intent = Intent(FeiyuPlaybackService.ACTION_PLAY)
      .putExtra(FeiyuPlaybackService.EXTRA_URL, url)
      .putExtra(FeiyuPlaybackService.EXTRA_TITLE, title)
      .putExtra(FeiyuPlaybackService.EXTRA_ARTIST, artist)
      .putExtra(FeiyuPlaybackService.EXTRA_ART, art)
    send(context, intent)
  }

  @JvmStatic
  fun pause(context: Context) {
    Log.e(TAG, "bridge pause")
    send(context, Intent(FeiyuPlaybackService.ACTION_PAUSE))
  }

  @JvmStatic
  fun resume(context: Context) {
    Log.e(TAG, "bridge resume")
    send(context, Intent(FeiyuPlaybackService.ACTION_RESUME))
  }

  @JvmStatic
  fun stop(context: Context) {
    Log.e(TAG, "bridge stop")
    send(context, Intent(FeiyuPlaybackService.ACTION_STOP))
  }

  @JvmStatic
  fun seek(context: Context, positionMs: Long) {
    Log.e(TAG, "bridge seekTo=$positionMs")
    send(context, Intent(FeiyuPlaybackService.ACTION_SEEK).putExtra(FeiyuPlaybackService.EXTRA_POSITION_MS, positionMs))
  }
}
