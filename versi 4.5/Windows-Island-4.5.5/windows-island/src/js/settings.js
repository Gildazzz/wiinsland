// Modul Pengaturan (menu ikon gerigi di pojok kartu) termasuk Autostart Windows & Keluar.
'use strict';

window.IslandSettings = (() => {
  function create({ el, invoke, onSettingsChange, onClose }) {
    let settings = {
      clock_mode: 'h24',
      idle_size: 'small',
      auto_hide_fullscreen: true,
      dynamic_theme: true,
      show_lyrics: true,
      clipboard_enabled: true,
      autostart_desired: false,
    };

    function renderSettings(next) {
      if (!next) return;
      settings = { ...settings, ...next };
      el.setClock12.setAttribute('aria-pressed', String(settings.clock_mode === 'h12'));
      el.setClock24.setAttribute('aria-pressed', String(settings.clock_mode === 'h24'));
      el.setIdleSmall.setAttribute('aria-pressed', String(settings.idle_size === 'small'));
      el.setIdleMedium.setAttribute('aria-pressed', String(settings.idle_size === 'medium'));
      el.togAutoHide.checked = Boolean(settings.auto_hide_fullscreen);
      el.togDynamicTheme.checked = Boolean(settings.dynamic_theme);
      el.togLyrics.checked = Boolean(settings.show_lyrics);
      el.togClipboard.checked = Boolean(settings.clipboard_enabled);
    }

    function renderAutostart(status) {
      if (!status) return;
      el.togAutostart.checked = Boolean(status.enabled);
      if (status.error) {
        el.autostartStatus.textContent = status.error;
        el.autostartStatus.classList.add('is-error');
      } else {
        el.autostartStatus.textContent = status.message || (status.enabled ? 'Aktif.' : 'Nonaktif.');
        el.autostartStatus.classList.toggle('is-error', status.enabled && !status.matches_exe);
      }
    }

    function patch(fields) {
      invoke('update_settings', { patch: fields })
        .then((updated) => {
          renderSettings(updated);
          if (onSettingsChange) onSettingsChange(updated);
        })
        .catch(console.error);
    }

    el.btnSettingsClose.addEventListener('click', () => onClose && onClose());
    el.setClock12.addEventListener('click', () => patch({ clock_mode: 12 }));
    el.setClock24.addEventListener('click', () => patch({ clock_mode: 24 }));
    el.setIdleSmall.addEventListener('click', () => patch({ idle_size: 'small' }));
    el.setIdleMedium.addEventListener('click', () => patch({ idle_size: 'medium' }));
    el.togAutoHide.addEventListener('change', () => patch({ auto_hide_fullscreen: el.togAutoHide.checked }));
    el.togDynamicTheme.addEventListener('change', () => patch({ dynamic_theme: el.togDynamicTheme.checked }));
    el.togLyrics.addEventListener('change', () => patch({ show_lyrics: el.togLyrics.checked }));
    el.togClipboard.addEventListener('change', () => patch({ clipboard_enabled: el.togClipboard.checked }));

    el.togAutostart.addEventListener('change', () => {
      const desired = el.togAutostart.checked;
      el.autostartStatus.textContent = 'Menyimpan…';
      el.autostartStatus.classList.remove('is-error');
      invoke('set_autostart', { enabled: desired })
        .then(renderAutostart)
        .catch((err) => {
          el.togAutostart.checked = !desired;
          el.autostartStatus.textContent = String(err);
          el.autostartStatus.classList.add('is-error');
        });
    });

    el.btnQuit.addEventListener('click', () => {
      invoke('quit_app').catch(console.error);
    });

    return {
      renderSettings,
      renderAutostart,
      getSettings: () => settings,
    };
  }

  return { create };
})();
