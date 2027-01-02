// S3 · Android 唯一遥控器（INV-03 / E-01）：
// 前端所有播放控制经 window.NativeAudio 透传到 Rust `feiyu_playback_command` → JNI →
// Media3 ExoPlayer / MediaSession。桌面维持原 WebView <audio> 输出，不改变桌面行为。
(function () {
  var invoke =
    (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) || null;
  var ua = String(navigator.userAgent || '');
  var isAndroid = ua.indexOf('Android') >= 0 || ua.indexOf('Linux;') >= 0;

  function send(action, extra) {
    if (!invoke) return Promise.resolve({ ok: false, error: 'TAURI core.invoke 不可用' });
    var args = Object.assign({ action: action }, extra || {});
    return invoke('feiyu_playback_command', args)
      .then(function () { return { ok: true, action: action }; })
      .catch(function (e) {
        console.error('[NativeAudio] ' + action + ' failed', e);
        return { ok: false, action: action, error: String(e && e.message ? e.message : e) };
      });
  }

  window.NativeAudio = {
    isNative: Boolean(isAndroid && invoke),
    engine: isAndroid ? 'Media3' : 'WebView',
    authority: isAndroid ? 'Media3 MediaSession' : 'HTMLMediaElement',
    play: function (info) {
      var x = info || {};
      return send('play', {
        url: String(x.url || ''),
        title: String(x.title || ''),
        artist: String(x.artist || ''),
        art: String(x.art || ''),
        position_ms: Number(x.positionMs || 0),
      });
    },
    pause: function () { return send('pause'); },
    resume: function () { return send('resume'); },
    stop: function () { return send('stop'); },
    seek: function (positionMs) { return send('seek', { position_ms: Math.max(0, Number(positionMs) || 0) }); },
    getState: function () {
      return { engine: this.engine, authority: this.authority, isNative: this.isNative };
    },
  };
})();
