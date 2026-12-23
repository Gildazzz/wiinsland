// Tampilan Windows Island. Semua data (jam, baterai, lagu) datang dari backend Rust:
//   - command `get_state` memberi kondisi awal,
//   - event `clock-update` dan `music-update` memberi pembaruan,
//   - command `set_clock_mode`, `set_expanded`, `quit_app`, `ready` mengirim perintah balik.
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
  // Lebar bilah kemajuan di kartu musik (px logis); lihat .progress di style.css.
  const PROGRESS_WIDTH = 348;
  const BATTERY_FILL_WIDTH = 15;

  const $ = (id) => document.getElementById(id);
  const el = {
    island: $('island'),
    bar: $('bar'),
    clock: $('clock'),
    date: $('date'),
    batteryText: $('battery-text'),
    batteryLevel: $('battery-level'),
    weekday: $('weekday'),
    powerDescription: $('power-description'),
    source: $('source'),
    time: $('time'),
    title: $('title'),
    artist: $('artist'),
    progress: $('progress'),
    progressFill: $('progress-fill'),
    mode12: $('mode-12'),
    mode24: $('mode-24'),
    quit: $('quit'),
  };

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

  function renderMusic(music) {
    if (!music) {
      el.island.dataset.music = 'idle';
      el.source.textContent = IDLE.source;
      el.time.textContent = '';
      el.title.textContent = IDLE.title;
      el.artist.textContent = IDLE.artist;
      el.progress.hidden = true;
      return;
    }
    el.island.dataset.music = music.playing ? 'playing' : 'paused';
    el.source.textContent = `${music.source} \u00b7 ${music.status}`;
    el.time.textContent = music.time ?? '';
    el.title.textContent = music.title;
    el.artist.textContent = music.artist;
    // Tanpa durasi (misalnya siaran langsung) bilah kemajuan disembunyikan.
    const width = music.progress == null ? 0 : Math.round(PROGRESS_WIDTH * music.progress);
    el.progress.hidden = music.progress == null;
    el.progressFill.style.width = `${width}px`;
    el.progressFill.hidden = width < 3;
  }

  // ---------- Membuka dan menutup panel ----------

  function animationMs() {
    const value = getComputedStyle(document.documentElement).getPropertyValue('--animation-ms');
    return Number.parseFloat(value) || 0;
  }

  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  let expanded = false;
  let toggleId = 0;

  // Jendela dibesarkan dulu baru isinya dianimasikan melebar; saat menutup, jendela
  // dikecilkan setelah animasinya selesai. Klik cepat berulang membatalkan langkah lama.
  async function setExpanded(next) {
    expanded = next;
    const id = ++toggleId;
    el.bar.setAttribute('aria-expanded', String(next));
    if (next) {
      await invoke('set_expanded', { expanded: true });
      if (id !== toggleId) return;
      el.island.classList.add('expanded');
    } else {
      el.island.classList.remove('expanded');
      await wait(animationMs() + 40);
      if (id !== toggleId) return;
      await invoke('set_expanded', { expanded: false });
    }
  }

  // ---------- Tombol ----------

  el.bar.addEventListener('click', () => {
    setExpanded(!expanded).catch(console.error);
  });

  for (const [button, hours] of [[el.mode12, 12], [el.mode24, 24]]) {
    button.addEventListener('click', () => {
      invoke('set_clock_mode', { hours }).then(renderClock).catch(console.error);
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
    const state = await invoke('get_state');
    renderClock(state.clock);
    renderMusic(state.music);
    // Baru sekarang jendela ditampilkan.
    await invoke('ready');
  }

  start().catch((error) => {
    console.error(error);
    el.clock.textContent = 'Error';
    invoke('ready').catch(() => {});
  });
})();
