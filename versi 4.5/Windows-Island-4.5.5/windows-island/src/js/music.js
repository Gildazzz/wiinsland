// Modul Media Player, Seek Interaktif, Lirik 1 baris, dan Kontrol Volume / Output Audio.
'use strict';

window.IslandMusic = (() => {
  const IDLE = {
    source: 'Aktivitas musik',
    title: 'Tidak ada lagu diputar',
    artist: 'Putar lagu di Spotify, YouTube, dll.',
  };

  function formatTime(secs) {
    const total = Math.max(0, Math.floor(secs || 0));
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    const s = total % 60;
    if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
    return `${m}:${String(s).padStart(2, '0')}`;
  }

  function create({ el, invoke, onThemeChange, isDynamicThemeEnabled, isLyricsEnabled }) {
    let currentMusic = null;
    let currentThumb = null;
    let currentLyric = null;
    let isSeeking = false;
    let seekDebounce = null;
    let volDebounce = null;
    let lyricFlip = false;
    let statusMsgTimer = null;

    // Pergantian judul <-> 1 baris lirik pada mode Kecil setiap 4 detik.
    setInterval(() => {
      if (currentMusic && currentMusic.playing && currentLyric && isLyricsEnabled()) {
        lyricFlip = !lyricFlip;
        renderCompactSlot();
      } else if (lyricFlip) {
        lyricFlip = false;
        renderCompactSlot();
      }
    }, 4000);

    function showNotice(text, isError = false) {
      if (!el.mediaNotice) return;
      el.mediaNotice.textContent = text;
      el.mediaNotice.classList.toggle('is-error', isError);
      el.mediaNotice.hidden = false;
      clearTimeout(statusMsgTimer);
      statusMsgTimer = setTimeout(() => {
        el.mediaNotice.hidden = true;
      }, 3200);
    }

    function renderCompactSlot() {
      if (!el.barCenter) return;
      if (currentMusic && currentMusic.playing && isLyricsEnabled() && currentLyric && lyricFlip) {
        el.barCenter.textContent = currentLyric;
        el.barCenter.classList.add('is-lyric');
        el.barCenter.classList.remove('is-date');
      } else if (currentMusic && currentMusic.playing) {
        el.barCenter.textContent = currentMusic.title;
        el.barCenter.classList.remove('is-lyric', 'is-date');
      } else {
        el.barCenter.textContent = el.barCenter.dataset.date || '--/--/----';
        el.barCenter.classList.add('is-date');
        el.barCenter.classList.remove('is-lyric');
      }
    }

    function clearThumbVisuals() {
      el.card.classList.remove('has-thumb', 'is-landscape');
      el.thumbImg.hidden = true;
      el.cardGlow.hidden = true;
      el.vinylArt.hidden = true;
      el.thumbImg.removeAttribute('src');
      el.cardGlow.removeAttribute('src');
      el.vinylArt.removeAttribute('src');
      onThemeChange(null);
    }

    function applyThumb() {
      const safe =
        currentMusic &&
        typeof currentThumb === 'string' &&
        currentThumb.startsWith('data:image/')
          ? currentThumb
          : null;
      if (!safe) {
        clearThumbVisuals();
        return;
      }
      if (el.thumbImg.getAttribute('src') !== safe) {
        el.thumbImg.src = safe;
        el.cardGlow.src = safe;
        el.vinylArt.src = safe;
      } else if (isDynamicThemeEnabled() && el.thumbImg.complete && el.thumbImg.naturalWidth > 0) {
        onThemeChange(el.thumbImg);
      }
    }

    el.thumbImg.addEventListener('load', () => {
      if (!currentMusic || !currentThumb) {
        clearThumbVisuals();
        return;
      }
      const { naturalWidth, naturalHeight } = el.thumbImg;
      const isLandscape = naturalHeight > 0 && naturalWidth / naturalHeight > 1.35;
      el.card.classList.add('has-thumb');
      el.card.classList.toggle('is-landscape', isLandscape);
      el.thumbImg.hidden = false;
      el.cardGlow.hidden = false;
      el.vinylArt.hidden = false;
      if (isDynamicThemeEnabled()) {
        onThemeChange(el.thumbImg);
      } else {
        onThemeChange(null);
      }
    });

    el.thumbImg.addEventListener('error', clearThumbVisuals);

    function renderMusic(music) {
      currentMusic = music || null;
      if (!music) {
        el.island.dataset.music = 'idle';
        el.source.textContent = IDLE.source;
        el.time.textContent = '';
        el.title.textContent = IDLE.title;
        el.artist.textContent = IDLE.artist;
        el.progressWrap.classList.add('is-disabled');
        el.progressFill.style.width = '0%';
        el.seekInput.disabled = true;
        el.seekInput.value = '0';
        el.btnPrev.disabled = true;
        el.btnPlay.disabled = true;
        el.btnNext.disabled = true;
        el.playIcon.hidden = false;
        el.pauseIcon.hidden = true;
        el.lyricLine.hidden = true;
        clearThumbVisuals();
        renderCompactSlot();
        return;
      }

      el.island.dataset.music = music.playing ? 'playing' : 'paused';
      el.source.textContent = `${music.source} \u00b7 ${music.status}`;
      el.title.textContent = music.title;
      el.artist.textContent = music.artist || music.source;
      el.playIcon.hidden = music.playing;
      el.pauseIcon.hidden = !music.playing;

      el.btnPrev.disabled = !music.can_previous;
      el.btnPlay.disabled = !music.can_play_pause;
      el.btnNext.disabled = !music.can_next;

      const hasDuration = music.duration_secs != null && music.duration_secs > 0;
      el.seekInput.disabled = !hasDuration || !music.can_seek;
      el.progressWrap.classList.toggle('is-disabled', !hasDuration);
      el.progressWrap.classList.toggle('is-seekable', hasDuration && music.can_seek);

      if (!isSeeking) {
        el.time.textContent = music.time ?? '';
        if (hasDuration && music.position_secs != null) {
          el.seekInput.max = String(music.duration_secs);
          el.seekInput.value = String(Math.min(music.position_secs, music.duration_secs));
          const pct = Math.max(0, Math.min(100, (music.position_secs / music.duration_secs) * 100));
          el.progressFill.style.width = `${pct.toFixed(1)}%`;
        } else {
          el.progressFill.style.width = '0%';
        }
      }

      renderLyricLine();
      applyThumb();
      renderCompactSlot();
    }

    function renderThumbnail(dataUrl) {
      currentThumb = dataUrl || null;
      applyThumb();
    }

    function renderLyricLine() {
      const show = Boolean(currentMusic && currentLyric && isLyricsEnabled());
      el.lyricLine.hidden = !show;
      if (show) {
        el.lyricLine.textContent = currentLyric;
      }
    }

    function renderLyric(line) {
      currentLyric = line || null;
      if (!currentLyric) lyricFlip = false;
      renderLyricLine();
      renderCompactSlot();
    }

    function renderAudio(audio) {
      if (!audio) return;
      el.audioDevice.textContent = audio.device_name || 'Output audio';
      el.audioDevice.title = audio.device_name || 'Output audio';
      el.audioRow.dataset.device = audio.device_kind || 'speaker';
      el.audioRow.dataset.muted = String(Boolean(audio.muted));
      el.volSlider.disabled = !audio.available;
      el.btnMute.disabled = !audio.available;
      if (document.activeElement !== el.volSlider) {
        el.volSlider.value = String(audio.volume ?? 0);
      }
      el.volPercent.textContent = audio.available ? `${audio.muted ? 0 : audio.volume}%` : '--';
      el.volFill.style.width = `${audio.available && !audio.muted ? audio.volume : 0}%`;
    }

    // ---------- Event kontrol media ----------

    for (const [btn, action] of [
      [el.btnPrev, 'previous'],
      [el.btnPlay, 'toggle'],
      [el.btnNext, 'next'],
    ]) {
      btn.addEventListener('click', () => {
        invoke('media_control', { action, seekSecs: null })
          .catch((err) => showNotice(String(err), true));
      });
    }

    el.seekInput.addEventListener('input', () => {
      if (!currentMusic || !currentMusic.duration_secs) return;
      isSeeking = true;
      const val = Number(el.seekInput.value);
      const pct = Math.max(0, Math.min(100, (val / currentMusic.duration_secs) * 100));
      el.progressFill.style.width = `${pct.toFixed(1)}%`;
      el.time.textContent = `${formatTime(val)} / ${formatTime(currentMusic.duration_secs)}`;
    });

    function commitSeek() {
      if (!isSeeking) return;
      const val = Number(el.seekInput.value);
      clearTimeout(seekDebounce);
      seekDebounce = setTimeout(() => {
        invoke('media_control', { action: 'seek', seekSecs: Math.floor(val) })
          .catch((err) => showNotice(String(err), true))
          .finally(() => {
            setTimeout(() => { isSeeking = false; }, 180);
          });
      }, 40);
    }

    el.seekInput.addEventListener('change', commitSeek);
    el.seekInput.addEventListener('pointerup', commitSeek);

    el.volSlider.addEventListener('input', () => {
      const percent = Number(el.volSlider.value);
      el.volFill.style.width = `${percent}%`;
      el.volPercent.textContent = `${percent}%`;
      el.audioRow.dataset.muted = String(percent === 0);
      clearTimeout(volDebounce);
      volDebounce = setTimeout(() => {
        invoke('audio_set_volume', { percent }).then(renderAudio).catch((err) => showNotice(String(err), true));
      }, 45);
    });

    el.btnMute.addEventListener('click', () => {
      invoke('audio_toggle_mute').then(renderAudio).catch((err) => showNotice(String(err), true));
    });

    return {
      renderMusic,
      renderThumbnail,
      renderLyric,
      renderAudio,
      refreshTheme: () => applyThumb(),
      refreshDateLabel: (dateStr) => {
        if (el.barCenter) {
          el.barCenter.dataset.date = dateStr;
          renderCompactSlot();
        }
      },
      refreshLyricsVisibility: () => {
        renderLyricLine();
        renderCompactSlot();
      },
      isPlaying: () => Boolean(currentMusic && currentMusic.playing),
    };
  }

  return { create };
})();
