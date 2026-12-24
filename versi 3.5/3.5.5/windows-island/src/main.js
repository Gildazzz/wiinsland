// Tampilan Windows Island. Semua data (jam, baterai, lagu, thumbnail, ukuran idle)
// datang dari backend Rust:
//   - command `get_state` memberi kondisi awal,
//   - event `clock-update`, `music-update`, `thumbnail-update`, `force-leave-hover`
//     memberi pembaruan,
//   - command `set_clock_mode`, `set_idle_size`, `set_mode`, `quit_app`, `ready`
//     mengirim perintah balik.
// Bentuk datanya didefinisikan di src-tauri/src/view.rs.
'use strict';

(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const IDLE = {
    source: 'Aktivitas musik',
    title: 'Tidak ada lagu diputar',
    artist: 'Putar lagu di Spotify, YouTube, dll.',
  };
  const BATTERY_FILL_WIDTH = 15;
  const LEAVE_DELAY_MS = 260;

  const $ = (id) => document.getElementById(id);
  const el = {
    island: $('island'),
    compact: $('compact'),
    bar: $('bar'),
    clock: $('clock'),
    date: $('date'),
    batteryText: $('battery-text'),
    batteryLevel: $('battery-level'),
    weekday: $('weekday'),
    powerDescription: $('power-description'),
    card: $('card'),
    cardGlow: $('card-glow'),
    thumbImg: $('thumb-img'),
    vinylArt: $('vinyl-art'),
    source: $('source'),
    time: $('time'),
    title: $('title'),
    artist: $('artist'),
    progress: $('progress'),
    progressFill: $('progress-fill'),
    mode12: $('mode-12'),
    mode24: $('mode-24'),
    idleSmall: $('idle-small'),
    idleMedium: $('idle-medium'),
    returnIdle: $('return-idle'),
    quit: $('quit'),
  };

  const MODE_RANK = { small: 0, medium: 1, large: 2 };

  let currentMode = 'small';
  let idleSize = 'small';
  let hasMusic = false;
  let currentThumbnail = null;
  let isHovered = false;
  let waitForPointerLeave = false;
  let leaveTimer = null;
  let transitionId = 0;

  // ---------- Menggambar ----------

  // Hanya textContent yang dipakai: judul lagu berasal dari aplikasi lain dan tidak
  // boleh ditafsirkan sebagai HTML.
  function renderClock(clock) {
    el.clock.textContent = clock.time;
    el.date.textContent = clock.date;
    el.weekday.textContent = clock.weekday;
    el.powerDescription.textContent = clock.power.description;
    el.batteryText.textContent = clock.power.text;
    el.island.dataset.tone = clock.power.tone;
    const fill = clock.power.percent == null
      ? 0
      : Math.ceil((BATTERY_FILL_WIDTH * clock.power.percent) / 100);
    el.batteryLevel.style.width = `${fill}px`;
    el.mode12.setAttribute('aria-pressed', String(clock.mode === 12));
    el.mode24.setAttribute('aria-pressed', String(clock.mode === 24));
  }

  function renderIdleSize(size) {
    idleSize = size === 'medium' ? 'medium' : 'small';
    el.idleSmall.setAttribute('aria-pressed', String(idleSize === 'small'));
    el.idleMedium.setAttribute('aria-pressed', String(idleSize === 'medium'));
  }

  function clearThumbnailVisuals() {
    el.card.classList.remove('has-thumb', 'is-landscape');
    el.thumbImg.hidden = true;
    el.cardGlow.hidden = true;
    el.vinylArt.hidden = true;
    el.thumbImg.removeAttribute('src');
    el.cardGlow.removeAttribute('src');
    el.vinylArt.removeAttribute('src');
  }

  function applyThumbnail() {
    const safeUrl =
      hasMusic &&
      typeof currentThumbnail === 'string' &&
      currentThumbnail.startsWith('data:image/')
        ? currentThumbnail
        : null;
    if (!safeUrl) {
      clearThumbnailVisuals();
      return;
    }
    if (el.thumbImg.getAttribute('src') !== safeUrl) {
      el.thumbImg.src = safeUrl;
      el.cardGlow.src = safeUrl;
      el.vinylArt.src = safeUrl;
    }
  }

  el.thumbImg.addEventListener('load', () => {
    if (!hasMusic || !currentThumbnail) {
      clearThumbnailVisuals();
      return;
    }
    const { naturalWidth, naturalHeight } = el.thumbImg;
    const isLandscape = naturalHeight > 0 && naturalWidth / naturalHeight > 1.35;
    el.card.classList.add('has-thumb');
    el.card.classList.toggle('is-landscape', isLandscape);
    el.thumbImg.hidden = false;
    el.cardGlow.hidden = false;
    el.vinylArt.hidden = false;
  });

  el.thumbImg.addEventListener('error', () => {
    clearThumbnailVisuals();
  });

  function renderThumbnail(dataUrl) {
    currentThumbnail = dataUrl || null;
    applyThumbnail();
  }

  function renderMusic(music) {
    if (!music) {
      hasMusic = false;
      el.island.dataset.music = 'idle';
      el.source.textContent = IDLE.source;
      el.time.textContent = '';
      el.title.textContent = IDLE.title;
      el.artist.textContent = IDLE.artist;
      el.progress.hidden = true;
      el.progressFill.style.width = '0%';
      clearThumbnailVisuals();
      return;
    }
    hasMusic = true;
    el.island.dataset.music = music.playing ? 'playing' : 'paused';
    el.source.textContent = `${music.source} \u00b7 ${music.status}`;
    el.time.textContent = music.time ?? '';
    el.title.textContent = music.title;
    el.artist.textContent = music.artist;
    // Tanpa durasi (misalnya siaran langsung) bilah kemajuan disembunyikan.
    if (music.progress == null) {
      el.progress.hidden = true;
      el.progressFill.style.width = '0%';
    } else {
      const pct = Math.max(0, Math.min(100, music.progress * 100));
      el.progress.hidden = false;
      el.progressFill.style.width = `${pct.toFixed(1)}%`;
    }
    applyThumbnail();
  }

  // ---------- Transisi ukuran (kecil / sedang / besar) ----------

  function animationMs() {
    const value = getComputedStyle(document.documentElement).getPropertyValue('--animation-ms');
    return Number.parseFloat(value) || 0;
  }

  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  function clearLeaveTimer() {
    if (leaveTimer != null) {
      clearTimeout(leaveTimer);
      leaveTimer = null;
    }
  }

  function scheduleCollapseIfNeeded() {
    clearLeaveTimer();
    if (idleSize !== 'small' || currentMode !== 'medium' || isHovered) {
      return;
    }
    leaveTimer = setTimeout(() => {
      leaveTimer = null;
      if (idleSize === 'small' && currentMode === 'medium' && !isHovered) {
        setMode('small').catch(console.error);
      }
    }, LEAVE_DELAY_MS);
  }

  // Saat membesar, jendela OS dibesarkan dulu baru CSS menganimasikan isinya;
  // saat mengecil, urutannya dibalik supaya animasi tidak terpotong tepi jendela.
  async function setMode(next) {
    if (next === currentMode) return;
    const prev = currentMode;
    currentMode = next;
    const id = ++transitionId;
    el.bar.setAttribute('aria-expanded', String(next === 'large'));

    const growing = MODE_RANK[next] > MODE_RANK[prev];
    if (growing) {
      await invoke('set_mode', { mode: next });
      if (id !== transitionId) return;
      el.island.dataset.mode = next;
      // Jika kursor sudah sempat keluar saat jendela sedang membesar, jadwalkan tutup.
      if (next === 'medium' && !isHovered && idleSize === 'small') {
        scheduleCollapseIfNeeded();
      }
    } else {
      el.island.dataset.mode = next;
      await wait(animationMs() + 45);
      if (id !== transitionId) return;
      await invoke('set_mode', { mode: next });
    }
  }

  // ---------- Interaksi mouse & tombol ----------

  el.island.addEventListener('pointerenter', () => {
    isHovered = true;
    clearLeaveTimer();
    if (currentMode === 'small' && !waitForPointerLeave) {
      setMode('medium').catch(console.error);
    }
  });

  el.island.addEventListener('pointerleave', () => {
    isHovered = false;
    waitForPointerLeave = false;
    scheduleCollapseIfNeeded();
  });

  // Tombol ini selalu kembali ke titik, termasuk saat idle disetel ke Sedang.
  // Tunggu kursor keluar agar titik tidak langsung membesar lagi.
  el.returnIdle.addEventListener('click', () => {
    clearLeaveTimer();
    waitForPointerLeave = true;
    setMode('small').catch(console.error);
  });

  // Klik kiri pada titik kecil langsung membuka mode besar.
  el.compact.addEventListener('click', (event) => {
    if (event.button !== 0) return;
    clearLeaveTimer();
    setMode('large').catch(console.error);
  });

  // Klik kiri pada baris atas beralih antara mode sedang dan mode besar.
  el.bar.addEventListener('click', (event) => {
    if (event.button !== 0) return;
    clearLeaveTimer();
    if (currentMode === 'large') {
      setMode('medium').catch(console.error);
      scheduleCollapseIfNeeded();
    } else {
      setMode('large').catch(console.error);
    }
  });

  for (const [button, hours] of [[el.mode12, 12], [el.mode24, 24]]) {
    button.addEventListener('click', () => {
      invoke('set_clock_mode', { hours }).then(renderClock).catch(console.error);
    });
  }

  for (const [button, size] of [[el.idleSmall, 'small'], [el.idleMedium, 'medium']]) {
    button.addEventListener('click', () => {
      invoke('set_idle_size', { size })
        .then((saved) => {
          renderIdleSize(saved);
          // Jika sedang di mode besar, tetap terbuka sampai pengguna menutupnya.
          if (currentMode !== 'large') {
            setMode(saved === 'medium' ? 'medium' : (isHovered ? 'medium' : 'small'))
              .catch(console.error);
          }
        })
        .catch(console.error);
    });
  }

  el.quit.addEventListener('click', () => {
    invoke('quit_app').catch(console.error);
  });

  // Aplikasi ini tidak memakai menu klik kanan bawaan browser.
  window.addEventListener('contextmenu', (event) => event.preventDefault());

  // ---------- Mulai ----------

  async function start() {
    // Pendengar dipasang sebelum meminta kondisi awal supaya tidak ada pembaruan yang terlewat.
    await listen('clock-update', (event) => renderClock(event.payload));
    await listen('music-update', (event) => renderMusic(event.payload));
    await listen('thumbnail-update', (event) => renderThumbnail(event.payload));
    await listen('force-leave-hover', () => {
      isHovered = false;
      clearLeaveTimer();
      if (idleSize === 'small' && currentMode === 'medium') {
        setMode('small').catch(console.error);
      }
    });

    const state = await invoke('get_state');
    renderIdleSize(state.idle_size);
    currentMode = idleSize === 'medium' ? 'medium' : 'small';
    el.island.dataset.mode = currentMode;
    el.bar.setAttribute('aria-expanded', 'false');

    renderClock(state.clock);
    renderMusic(state.music);
    renderThumbnail(state.thumbnail);

    // Baru sekarang jendela ditampilkan.
    await invoke('ready');
  }

  start().catch((error) => {
    console.error(error);
    el.island.dataset.mode = 'medium';
    el.clock.textContent = 'Error';
    invoke('ready').catch(() => {});
  });
})();
