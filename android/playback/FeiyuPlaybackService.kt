package com.songgrab.app

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

/**
 * S3 同进程 Media3 播放层（INV-01：Media3 是播放状态唯一权威源）。
 * 日志统一走 ERROR 级以适配 HONOR/Android 17 logd 只放行 ERROR 的现场约束（v6.4 实测）。
 */
class FeiyuPlaybackService : MediaSessionService() {
  companion object {
    private const val TAG = "FeiyuPlayback"
    private const val NOTIFICATION_ID = 2027
    private const val CHANNEL_ID = "feiyu_playback"
    const val ACTION_PLAY = "com.songgrab.app.playback.PLAY"
    const val ACTION_PAUSE = "com.songgrab.app.playback.PAUSE"
    const val ACTION_RESUME = "com.songgrab.app.playback.RESUME"
    const val ACTION_STOP = "com.songgrab.app.playback.STOP"
    const val ACTION_SEEK = "com.songgrab.app.playback.SEEK"
    const val EXTRA_URL = "url"
    const val EXTRA_TITLE = "title"
    const val EXTRA_ARTIST = "artist"
    const val EXTRA_ART = "art"
    const val EXTRA_POSITION_MS = "position_ms"
    const val CMD_SEEK_TO = "FEIYU_SEEK_TO"

    fun log(msg: String) {
      Log.e(TAG, msg)
    }
  }

  private var player: ExoPlayer? = null
  private var session: MediaSession? = null

  override fun onCreate() {
    super.onCreate()
    val provider = DefaultMediaNotificationProvider.Builder(this)
      .setChannelId(CHANNEL_ID)
      .setNotificationId(NOTIFICATION_ID)
      .build()
    provider.setSmallIcon(android.R.drawable.ic_media_play)
    setMediaNotificationProvider(provider)
    setForegroundServiceTimeoutMs(600_000L)

    val p = ExoPlayer.Builder(this)
      .setAudioAttributes(
        AudioAttributes.Builder()
          .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
          .setUsage(C.USAGE_MEDIA)
          .build(),
        true, // audio focus：导航 ducking / 永久丢失自动暂停
      )
      .build()
    player = p
    p.addListener(object : Player.Listener {
      override fun onPlaybackStateChanged(playbackState: Int) {
        log("playbackState=$playbackState isPlaying=${p.isPlaying} positionMs=${p.currentPosition}")
      }

      override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
        log("mediaItemTransition title=${mediaItem?.mediaMetadata?.title} reason=$reason")
      }

      override fun onPlayerError(error: PlaybackException) {
        log("playerError code=${error.errorCode} cause=${error.cause?.message}")
      }
    })

    val pi = PendingIntent.getActivity(
      this,
      0,
      Intent(this, MainActivity::class.java),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    val s = MediaSession.Builder(this, p)
      .setSessionActivity(pi)
      .setCallback(object : MediaSession.Callback {
        override fun onConnect(
          session: MediaSession,
          controller: MediaSession.ControllerInfo,
        ): MediaSession.ConnectionResult {
          val custom = SessionCommand(CMD_SEEK_TO, Bundle.EMPTY)
          return MediaSession.ConnectionResult.accept(
            MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS.buildUpon()
              .add(custom)
              .build(),
            MediaSession.ConnectionResult.DEFAULT_PLAYER_COMMANDS,
          )
        }

        override fun onCustomCommand(
          session: MediaSession,
          controller: MediaSession.ControllerInfo,
          command: SessionCommand,
          args: Bundle,
        ): ListenableFuture<SessionResult> {
          if (command.customAction == CMD_SEEK_TO) {
            val pos = args.getLong(EXTRA_POSITION_MS, 0L)
            p.seekTo(pos)
            log("customCommand seekTo=$pos")
            return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
          }
          return super.onCustomCommand(session, controller, command, args)
        }
      })
      .build()
    session = s
    // 显式把 session 加入 service：本服务由自定义 Intent（startForegroundService）启动，
    // 没有外部 MediaController 先连接；不 addSession 则 MediaNotificationManager 不会
    // 建立内部控制器/通知，30s 后触发 ForegroundServiceDidNotStartInTimeException。
    addSession(s)
    log("service onCreate audioFocus=true fgTimeoutMs=600000 sessionAdded=true")
  }

  override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val action = intent?.action
    log("onStartCommand action=$action")
    val p = player
    when (action) {
      ACTION_PLAY -> {
        val url = intent?.getStringExtra(EXTRA_URL).orEmpty()
        if (url.isNotBlank() && p != null) {
          val meta = MediaMetadata.Builder()
            .setTitle(intent?.getStringExtra(EXTRA_TITLE))
            .setArtist(intent?.getStringExtra(EXTRA_ARTIST))
            .setArtworkUri(intent?.getStringExtra(EXTRA_ART)?.let { android.net.Uri.parse(it) })
            .build()
          val item = MediaItem.Builder().setUri(url).setMediaMetadata(meta).build()
          p.setMediaItem(item)
          p.prepare()
          intent?.getLongExtra(EXTRA_POSITION_MS, 0L)?.takeIf { it > 0 }?.let { p.seekTo(it) }
          p.play()
          log("play host=${android.net.Uri.parse(url).host} title=${intent?.getStringExtra(EXTRA_TITLE)}")
        } else {
          log("play rejected empty_url=${url.isBlank()} playerReady=${p != null}")
        }
      }
      ACTION_PAUSE -> {
        p?.pause()
        log("pause isPlaying=${p?.isPlaying}")
      }
      ACTION_RESUME -> {
        p?.play()
        log("resume isPlaying=${p?.isPlaying}")
      }
      ACTION_STOP -> {
        p?.stop()
        p?.clearMediaItems()
        log("stop")
      }
      ACTION_SEEK -> {
        val pos = intent?.getLongExtra(EXTRA_POSITION_MS, 0L) ?: 0L
        p?.seekTo(pos)
        log("seekTo=$pos")
      }
    }
    return super.onStartCommand(intent, flags, startId)
  }

  override fun onTaskRemoved(rootIntent: Intent?) {
    val p = player
    if (p != null && !p.isPlaying) {
      log("onTaskRemoved pauseAllPlayersAndStopSelf (not playing)")
      pauseAllPlayersAndStopSelf()
    } else {
      log("onTaskRemoved keep foreground (playing=${p?.isPlaying}, F-08)")
    }
    super.onTaskRemoved(rootIntent)
  }

  override fun onDestroy() {
    log("onDestroy")
    session?.release()
    player?.release()
    player = null
    session = null
    super.onDestroy()
  }
}
