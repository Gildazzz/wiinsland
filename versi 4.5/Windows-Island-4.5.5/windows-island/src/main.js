// Orkestrator utama Windows Island v4.5.
// Mengelola perpindahan mode otomatis (Idle / Toast / Kecil / Sedang), arah pandang mata,
// popup status (Caps/Num/Wi-Fi/Bluetooth/Pomodoro/Jadwal), dan koneksi Tauri.
'use strict';

(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const BATTERY_FILL_WIDTH = 13;
  const LEAVE_DELAY_MS = 280;
  const TOAST_MS = 2300;
  const MODE_SIZE = { small: [58, 24], 'small-timer': [122, 26], toast: [268, 44], medium: [376, 46], large: [456, 352] };

  const TOAST_SVGS = {
    caps: '<svg viewBox="0 0 24 24"><path d="M12 4 4 12h4v6h8v-6h4z"/></svg>',
    num: '<svg viewBox="0 0 24 24"><path d="M5 9h14M5 15h14M9 5v14M15 5v14"/></svg>',
    wifi: '<svg viewBox="0 0 24 24"><path d="M5 12.5a10 10 0 0 1 14 0M8.5 16a5 5 0 0 1 7 0M2 9a15 15 0 0 1 20 0"/><circle cx="12" cy="19" r="1"/></svg>',
    bluetooth: '<svg viewBox="0 0 24 24"><path d="m7 7 10 10-5 4V3l5 4-10 10"/></svg>',
    pomodoro: '<svg viewBox="0 0 24 24"><circle cx="12" cy="13" r="8"/><path d="M12 9v4l2.5 2.5M9 2h6"/></svg>',
    reminder: '<svg viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="16" rx="2"/><path d="M16 3v4M8 3v4M3 10h18"/></svg>',
  };

  const $ = (id) => document.getElementById(id);
  const el = {
    island: $('island'),
    compact: $('compact'),
    idleTimerText: $('idle-timer-text'),
    toast: $('toast'),
    toastIcon: $('toast-icon'),
    toastLabel: $('toast-label'),
    toastState: $('toast-state'),
    bar: $('bar'),
    clock: $('clock'),
    barCenter: $('bar-center'),
    barTimerPill: $('bar-timer-pill'),
    barCalDot: $('bar-cal-dot'),
    batteryText: $('battery-text'),
    batteryLevel: $('battery-level'),
    btnSettings: $('btn-settings'),
    settingsView: $('settings-view'),
    btnSettingsClose: $('btn-settings-close'),
    inlineToast: $('inline-toast'),
    dropOverlay: $('drop-overlay'),

    tabMusic: $('tab-music'),
    tabSystem: $('tab-system'),
    tabUtil: $('tab-util'),
    tabTimer: $('tab-timer'),
    tabUtilBadge: $('tab-util-badge'),
    tabTimerBadge: $('tab-timer-badge'),
    viewMusic: $('view-music'),
    viewSystem: $('view-system'),
    viewUtil: $('view-util'),
    viewTimer: $('view-timer'),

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
    progressWrap: $('progress-wrap'),
    progressFill: $('progress-fill'),
    seekInput: $('seek-input'),
    btnPrev: $('btn-prev'),
    btnPlay: $('btn-play'),
    btnNext: $('btn-next'),
    playIcon: $('play-icon'),
    pauseIcon: $('pause-icon'),
    lyricLine: $('lyric-line'),
    mediaNotice: $('media-notice'),
    audioRow: $('audio-row'),
    btnMute: $('btn-mute'),
    volSlider: $('vol-slider'),
    volFill: $('vol-fill'),
    volPercent: $('vol-percent'),
    audioDevice: $('audio-device'),

    cpuVal: $('cpu-val'),
    cpuBar: $('cpu-bar'),
    ramVal: $('ram-val'),
    ramSub: $('ram-sub'),
    ramBar: $('ram-bar'),
    cpuTempCard: $('cpu-temp-card'),
    cpuTempVal: $('cpu-temp-val'),
    cpuTempSub: $('cpu-temp-sub'),
    cpuTempBar: $('cpu-temp-bar'),
    gpuTempCard: $('gpu-temp-card'),
    gpuTempVal: $('gpu-temp-val'),
    gpuTempSub: $('gpu-temp-sub'),
    gpuTempBar: $('gpu-temp-bar'),
    btnSysRefresh: $('btn-sys-refresh'),

    utilTabTray: $('util-tab-tray'),
    utilTabClip: $('util-tab-clip'),
    trayCount: $('tray-count'),
    clipCount: $('clip-count'),
    btnTrayClear: $('btn-tray-clear'),
    btnClipClear: $('btn-clip-clear'),
    paneTray: $('pane-tray'),
    paneClip: $('pane-clip'),
    trayList: $('tray-list'),
    clipList: $('clip-list'),

    prodTabPomo: $('prod-tab-pomo'),
    prodTabSw: $('prod-tab-sw'),
    prodTabCal: $('prod-tab-cal'),
    panePomo: $('pane-pomo'),
    paneSw: $('pane-sw'),
    paneCal: $('pane-cal'),
    pomoDone: $('pomo-done'),
    pomoPhaseFocus: $('pomo-phase-focus'),
    pomoPhaseShort: $('pomo-phase-short'),
    pomoPhaseLong: $('pomo-phase-long'),
    pomoPhaseLabel: $('pomo-phase-label'),
    pomoDisplay: $('pomo-display'),
    pomoBar: $('pomo-bar'),
    pomoToggle: $('pomo-toggle'),
    pomoReset: $('pomo-reset'),
    swDisplay: $('sw-display'),
    swToggle: $('sw-toggle'),
    swReset: $('sw-reset'),
    calForm: $('cal-form'),
    calTitle: $('cal-title'),
    calDate: $('cal-date'),
    calTime: $('cal-time'),
    calRemind: $('cal-remind'),
    btnCalImport: $('btn-cal-import'),
    calFileInput: $('cal-file-input'),
    calList: $('cal-list'),

    setClock12: $('set-clock-12'),
    setClock24: $('set-clock-24'),
    setIdleSmall: $('set-idle-small'),
    setIdleMedium: $('set-idle-medium'),
    togAutoHide: $('tog-auto-hide'),
    togDynamicTheme: $('tog-dynamic-theme'),
    togLyrics: $('tog-lyrics'),
    togClipboard: $('tog-clipboard'),
    togAutostart: $('tog-autostart'),
    autostartStatus: $('autostart-status'),
    btnQuit: $('btn-quit'),
  };

  let currentMode = 'small';
  let idleSize = 'small';
  let hasActiveTimer = false;
  let isHovered = false;
  let settingsOpen = false;
  let leaveTimer = null;
  let toastTimer = null;
  let inlineToastTimer = null;
  let transitionId = 0;
  let windowMode = null;
  let transitionQueue = Promise.resolve();

  function showInlineToast(text, isError = false) {
    el.inlineToast.textContent = text;
    el.inlineToast.classList.toggle('is-error', isError);
    el.inlineToast.hidden = false;
    clearTimeout(inlineToastTimer);
    inlineToastTimer = setTimeout(() => {
      el.inlineToast.hidden = true;
    }, 2200);
  }

  function restingMode() {
    if (idleSize === 'medium') return 'medium';
    return hasActiveTimer ? 'small-timer' : 'small';
  }

  // ---------- Modul fitur ----------

  const settingsMod = window.IslandSettings.create({
    el,
    invoke,
    onSettingsChange: (next) => {
      idleSize = next.idle_size === 'medium' ? 'medium' : 'small';
      musicMod.refreshTheme();
      musicMod.refreshLyricsVisibility();
      if (currentMode !== 'large') {
        setMode(isHovered ? 'medium' : restingMode()).catch(console.error);
      }
    },
    onClose: () => toggleSettings(false),
  });

  const musicMod = window.IslandMusic.create({
    el,
    invoke,
    onThemeChange: (img) => {
      if (img && settingsMod.getSettings().dynamic_theme) {
        window.IslandTheme.extractFromImage(img);
      } else {
        window.IslandTheme.reset();
      }
    },
    isDynamicThemeEnabled: () => Boolean(settingsMod.getSettings().dynamic_theme),
    isLyricsEnabled: () => Boolean(settingsMod.getSettings().show_lyrics),
  });

  const systemMod = window.IslandSystem.create({
    el,
    invoke,
    onNotice: showInlineToast,
  });

  const prodMod = window.IslandProductivity.create({
    el,
    invoke,
    onNotice: showInlineToast,
    onCompactChange: ({ hasTimer }) => {
      hasActiveTimer = hasTimer;
      if (currentMode === 'small' || currentMode === 'small-timer') {
        setMode(restingMode()).catch(console.error);
      }
    },
  });

  // ---------- Sinkronisasi tombol Clear di sub-tab Utilitas ----------
  const origSetUtilSubTab = systemMod.setUtilSubTab;
  el.utilTabTray.addEventListener('click', () => {
    el.btnTrayClear.hidden = false;
    el.btnClipClear.hidden = true;
  });
  el.utilTabClip.addEventListener('click', () => {
    el.btnTrayClear.hidden = true;
    el.btnClipClear.hidden = false;
  });

  // ---------- Tabs & Settings ----------

  function setTab(tab) {
    el.island.dataset.tab = tab;
    const map = [
      [el.tabMusic, el.viewMusic, 'music'],
      [el.tabSystem, el.viewSystem, 'system'],
      [el.tabUtil, el.viewUtil, 'util'],
      [el.tabTimer, el.viewTimer, 'timer'],
    ];
    for (const [btn, view, key] of map) {
      const active = key === tab;
      btn.setAttribute('aria-selected', String(active));
      view.hidden = !active;
    }
    if (settingsOpen) toggleSettings(false);
    if (tab === 'system') {
      invoke('sysmon_refresh').then(systemMod.renderSysmon).catch(console.error);
    } else if (tab === 'music') {
      invoke('audio_refresh').then(musicMod.renderAudio).catch(console.error);
    }
  }

  el.tabMusic.addEventListener('click', () => setTab('music'));
  el.tabSystem.addEventListener('click', () => setTab('system'));
  el.tabUtil.addEventListener('click', () => setTab('util'));
  el.tabTimer.addEventListener('click', () => setTab('timer'));

  function toggleSettings(open) {
    settingsOpen = open;
    el.settingsView.hidden = !open;
    el.btnSettings.setAttribute('aria-expanded', String(open));
  }

  el.btnSettings.addEventListener('click', () => toggleSettings(!settingsOpen));

  // ---------- Render Jam & Baterai ----------

  function renderClock(clock) {
    el.clock.textContent = clock.time;
    el.weekday.textContent = clock.weekday;
    el.powerDescription.textContent = clock.power.description;
    el.batteryText.textContent = clock.power.text;
    el.island.dataset.tone = clock.power.tone;
    const fill = clock.power.percent == null
      ? 0
      : Math.ceil((BATTERY_FILL_WIDTH * clock.power.percent) / 100);
    el.batteryLevel.style.width = `${fill}px`;
    musicMod.refreshDateLabel(clock.date);
    el.setClock12.setAttribute('aria-pressed', String(clock.mode === 12));
    el.setClock24.setAttribute('aria-pressed', String(clock.mode === 24));
  }

  // ---------- Transisi Mode (Idle / Toast / Kecil / Sedang) ----------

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
    if (idleSize !== 'small' || currentMode !== 'medium' || isHovered) return;
    leaveTimer = setTimeout(() => {
      leaveTimer = null;
      if (idleSize === 'small' && currentMode === 'medium' && !isHovered) {
        setMode(restingMode()).catch(console.error);
      }
    }, LEAVE_DELAY_MS);
  }

  // Serialize native resizes. A newer request cancels any pending visual collapse.
  function setMode(next, force = false) {
    if (!force && next === currentMode) return transitionQueue;
    currentMode = next;
    const id = ++transitionId;
    el.bar.setAttribute('aria-expanded', String(next === 'large'));

    const task = transitionQueue.then(async () => {
      if (id !== transitionId) return;
      const target = MODE_SIZE[next];
      const previous = windowMode && MODE_SIZE[windowMode];
      const grow = !previous || target[0] > previous[0] || target[1] > previous[1];

      if (grow && windowMode !== next) {
        await invoke('set_mode', { mode: next });
        windowMode = next;
        if (id !== transitionId) return;
      }

      el.island.dataset.mode = next;
      if (windowMode !== next) {
        await wait(animationMs() + 45);
        if (id !== transitionId) return;
        await invoke('set_mode', { mode: next });
        windowMode = next;
      }
      if (id === transitionId && next === 'medium' && !isHovered) {
        scheduleCollapseIfNeeded();
      }
    });
    // A failed native call must not block later interactions.
    transitionQueue = task.catch(() => {});
    return task;
  }

  // ---------- Pop-up Status (Caps / Num / Wi-Fi / BT / Pomodoro / Reminder) ----------

  function showStatusPopup(popup) {
    if (!popup) return;
    if (popup.kind === 'pomodoro' || popup.kind === 'reminder') {
      prodMod.playChime();
    }
    if (currentMode === 'large') {
      showInlineToast(`${popup.label} \u00b7 ${popup.state_text}`);
      return;
    }
    el.toastIcon.innerHTML = TOAST_SVGS[popup.kind] || TOAST_SVGS.caps;
    el.toastLabel.textContent = popup.label;
    el.toastState.textContent = popup.state_text;
    el.toast.dataset.active = String(Boolean(popup.active));
    clearTimeout(toastTimer);
    setMode('toast').catch(console.error);
    toastTimer = setTimeout(() => {
      toastTimer = null;
      if (currentMode === 'toast') {
        setMode(isHovered ? 'medium' : restingMode()).catch(console.error);
      }
    }, TOAST_MS);
  }

  // ---------- Interaksi Hover & Klik ----------

  el.island.addEventListener('pointerenter', () => {
    isHovered = true;
    clearLeaveTimer();
    if (currentMode === 'small' || currentMode === 'small-timer') {
      setMode('medium').catch(console.error);
    }
  });

  el.island.addEventListener('pointerleave', () => {
    isHovered = false;
    scheduleCollapseIfNeeded();
  });

  // Ignore controls, including clicks retargeted after a slider drag.
  const controlSelector = 'button, input, select, textarea, a, label, [role="button"], [draggable="true"], .settings-view';
  let pressedControl = false;
  el.island.addEventListener('pointerdown', (event) => {
    pressedControl = Boolean(event.target.closest(controlSelector));
  }, true);
  el.island.addEventListener('click', (event) => {
    if (event.button !== 0) return;
    const target = event.target;
    const toggle = target.closest('#compact, #toast, #bar');
    const fromControl = pressedControl || Boolean(target.closest(controlSelector));
    pressedControl = false;
    // The three toggle surfaces are buttons themselves.
    if (!toggle && (fromControl || (target !== el.island && currentMode !== 'large'))) return;
    clearLeaveTimer();
    clearTimeout(toastTimer);
    toastTimer = null;
    if (currentMode === 'large') {
      toggleSettings(false);
      setMode(isHovered ? 'medium' : restingMode()).catch(console.error);
      scheduleCollapseIfNeeded();
    } else {
      setMode('large').catch(console.error);
    }
  });

  window.addEventListener('contextmenu', (event) => event.preventDefault());

  // ---------- Mulai ----------

  async function start() {
    await listen('clock-update', (e) => renderClock(e.payload));
    await listen('music-update', (e) => musicMod.renderMusic(e.payload));
    await listen('thumbnail-update', (e) => musicMod.renderThumbnail(e.payload));
    await listen('lyric-update', (e) => musicMod.renderLyric(e.payload));
    await listen('audio-update', (e) => musicMod.renderAudio(e.payload));
    await listen('sysmon-update', (e) => systemMod.renderSysmon(e.payload));
    await listen('clipboard-update', (e) => systemMod.renderClipboard(e.payload));
    await listen('tray-update', (e) => systemMod.renderTray(e.payload));
    await listen('productivity-update', (e) => prodMod.render(e.payload));
    await listen('status-popup', (e) => showStatusPopup(e.payload));
    await listen('settings-update', (e) => settingsMod.renderSettings(e.payload));
    await listen('eye-look', (e) => {
      document.documentElement.style.setProperty('--look-x', String(e.payload.x));
      document.documentElement.style.setProperty('--look-y', String(e.payload.y));
    });
    await listen('tray-drag-state', (e) => {
      const dragging = Boolean(e.payload);
      el.dropOverlay.hidden = !dragging;
      if (dragging && currentMode !== 'large') {
        setMode('large').then(() => {
          setTab('util');
          origSetUtilSubTab('tray');
          el.btnTrayClear.hidden = false;
          el.btnClipClear.hidden = true;
        }).catch(console.error);
      }
    });
    await listen('force-leave-hover', () => {
      isHovered = false;
      clearLeaveTimer();
      if (idleSize === 'small' && currentMode === 'medium') {
        setMode(restingMode()).catch(console.error);
      }
    });

    const state = await invoke('get_state');
    settingsMod.renderSettings(state.settings);
    settingsMod.renderAutostart(state.autostart);
    idleSize = state.settings.idle_size === 'medium' ? 'medium' : 'small';

    renderClock(state.clock);
    musicMod.renderAudio(state.audio);
    musicMod.renderMusic(state.music);
    musicMod.renderThumbnail(state.thumbnail);
    musicMod.renderLyric(state.lyric);
    systemMod.renderSysmon(state.sysmon);
    systemMod.renderClipboard(state.clipboard);
    systemMod.renderTray(state.tray);
    prodMod.render(state.productivity);

    // Ketika dijalankan melalui autostart Windows, selalu mulai dalam mode Idle tanpa membuka kartu.
    const initialMode = state.launched_via_autostart ? 'small' : restingMode();
    await setMode(initialMode, true);
    await invoke('ready');
  }

  start().catch((error) => {
    console.error(error);
    el.island.dataset.mode = 'medium';
    el.clock.textContent = 'Error';
    invoke('ready').catch(() => {});
  });
})();
