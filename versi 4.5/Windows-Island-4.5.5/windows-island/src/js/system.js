// Modul System Monitor (CPU/RAM/Suhu), Clipboard History, dan File Tray (Drag In & Out).
'use strict';

window.IslandSystem = (() => {
  function formatBytes(bytes) {
    if (!bytes) return '';
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  function formatAgo(epochSecs) {
    const diff = Math.max(0, Math.floor(Date.now() / 1000) - (epochSecs || 0));
    if (diff < 60) return 'Baru saja';
    if (diff < 3600) return `${Math.floor(diff / 60)}m lalu`;
    if (diff < 86400) return `${Math.floor(diff / 3600)}j lalu`;
    return `${Math.floor(diff / 86400)}h lalu`;
  }

  function tempBarPct(temp) {
    if (temp == null) return 0;
    return Math.max(5, Math.min(100, ((temp - 20) / 80) * 100));
  }

  function tempTone(temp) {
    if (temp == null) return 'muted';
    if (temp >= 82) return 'hot';
    if (temp >= 68) return 'warm';
    return 'cool';
  }

  function create({ el, invoke, onNotice }) {
    let utilSubTab = 'tray';
    let trayItems = [];
    let clipItems = [];

    function setUtilSubTab(tab) {
      utilSubTab = tab === 'clipboard' ? 'clipboard' : 'tray';
      el.utilTabTray.setAttribute('aria-selected', String(utilSubTab === 'tray'));
      el.utilTabClip.setAttribute('aria-selected', String(utilSubTab === 'clipboard'));
      el.paneTray.hidden = utilSubTab !== 'tray';
      el.paneClip.hidden = utilSubTab !== 'clipboard';
    }

    el.utilTabTray.addEventListener('click', () => setUtilSubTab('tray'));
    el.utilTabClip.addEventListener('click', () => setUtilSubTab('clipboard'));

    // ---------- System Monitor ----------

    function renderSysmon(stats) {
      if (!stats) return;
      el.cpuVal.textContent = `${stats.cpu_percent}%`;
      el.cpuBar.style.width = `${stats.cpu_percent}%`;
      el.ramVal.textContent = `${stats.ram_percent}%`;
      el.ramSub.textContent = `${stats.ram_used_gb.toFixed(1)} / ${stats.ram_total_gb.toFixed(1)} GB`;
      el.ramBar.style.width = `${stats.ram_percent}%`;

      if (stats.cpu_temp_c != null) {
        el.cpuTempVal.textContent = `${Math.round(stats.cpu_temp_c)}°C`;
        el.cpuTempSub.textContent = 'Thermal zone';
        el.cpuTempSub.title = '';
        el.cpuTempBar.style.width = `${tempBarPct(stats.cpu_temp_c)}%`;
      } else {
        el.cpuTempVal.textContent = 'N/A';
        el.cpuTempSub.textContent = 'Sensor tak tersedia';
        el.cpuTempSub.title = stats.cpu_temp_note || 'Sensor suhu CPU memerlukan driver tambahan.';
        el.cpuTempBar.style.width = '0%';
      }
      el.cpuTempCard.dataset.temp = tempTone(stats.cpu_temp_c);

      if (stats.gpu_temp_c != null) {
        el.gpuTempVal.textContent = `${Math.round(stats.gpu_temp_c)}°C`;
        const shortName = (stats.gpu_name || 'GPU').replace(/^NVIDIA GeForce\s+/i, '');
        const utilText = stats.gpu_util_percent != null ? ` \u00b7 ${stats.gpu_util_percent}%` : '';
        el.gpuTempSub.textContent = `${shortName}${utilText}`;
        el.gpuTempSub.title = stats.gpu_name || '';
        el.gpuTempBar.style.width = `${tempBarPct(stats.gpu_temp_c)}%`;
      } else {
        el.gpuTempVal.textContent = 'N/A';
        el.gpuTempSub.textContent = 'Sensor tak tersedia';
        el.gpuTempSub.title = stats.gpu_note || '';
        el.gpuTempBar.style.width = '0%';
      }
      el.gpuTempCard.dataset.temp = tempTone(stats.gpu_temp_c);
    }

    el.btnSysRefresh.addEventListener('click', () => {
      invoke('sysmon_refresh').then(renderSysmon).catch(console.error);
    });

    // ---------- Clipboard History ----------

    function renderClipboard(items) {
      clipItems = Array.isArray(items) ? items : [];
      el.clipCount.textContent = String(clipItems.length);
      el.btnClipClear.disabled = clipItems.length === 0;
      el.clipList.textContent = '';

      if (clipItems.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'empty-state';
        empty.textContent = 'Belum ada riwayat salinan teks.';
        el.clipList.appendChild(empty);
        return;
      }

      for (const item of clipItems) {
        const row = document.createElement('div');
        row.className = 'list-row';

        const body = document.createElement('div');
        body.className = 'row-body';
        const preview = document.createElement('span');
        preview.className = 'row-title';
        preview.textContent = item.text.replace(/\s+/g, ' ').trim();
        preview.title = item.text;
        const meta = document.createElement('span');
        meta.className = 'row-sub';
        meta.textContent = formatAgo(item.timestamp_secs);
        body.append(preview, meta);

        const actions = document.createElement('div');
        actions.className = 'row-actions';

        const btnCopy = document.createElement('button');
        btnCopy.type = 'button';
        btnCopy.className = 'mini-btn';
        btnCopy.textContent = 'Salin';
        btnCopy.title = 'Salin ulang ke clipboard';
        btnCopy.addEventListener('click', () => {
          invoke('clipboard_copy', { id: item.id })
            .then((next) => {
              renderClipboard(next);
              if (onNotice) onNotice('Teks disalin ulang');
            })
            .catch((e) => onNotice && onNotice(String(e), true));
        });

        const btnDel = document.createElement('button');
        btnDel.type = 'button';
        btnDel.className = 'mini-btn is-danger';
        btnDel.textContent = '×';
        btnDel.title = 'Hapus item';
        btnDel.addEventListener('click', () => {
          invoke('clipboard_delete', { id: item.id }).then(renderClipboard).catch(console.error);
        });

        actions.append(btnCopy, btnDel);
        row.append(body, actions);
        el.clipList.appendChild(row);
      }
    }

    el.btnClipClear.addEventListener('click', () => {
      invoke('clipboard_clear').then(renderClipboard).catch(console.error);
    });

    // ---------- File Tray (Drop Zone + Drag Out Native OLE) ----------

    function attachDragOut(row, path) {
      let startX = 0;
      let startY = 0;
      let dragging = false;
      let armed = false;

      row.addEventListener('pointerdown', (e) => {
        if (e.button !== 0 || e.target.closest('button')) return;
        armed = true;
        dragging = false;
        startX = e.clientX;
        startY = e.clientY;
      });

      row.addEventListener('pointermove', (e) => {
        if (!armed || dragging) return;
        if (Math.hypot(e.clientX - startX, e.clientY - startY) >= 6) {
          dragging = true;
          armed = false;
          invoke('start_tray_drag', { paths: [path] })
            .catch((err) => onNotice && onNotice(String(err), true));
        }
      });

      const reset = () => {
        armed = false;
        dragging = false;
      };
      row.addEventListener('pointerup', reset);
      row.addEventListener('pointercancel', reset);
    }

    function renderTray(items) {
      trayItems = Array.isArray(items) ? items : [];
      el.trayCount.textContent = String(trayItems.length);
      el.tabUtilBadge.hidden = trayItems.length === 0;
      el.btnTrayClear.disabled = trayItems.length === 0;
      el.trayList.textContent = '';

      if (trayItems.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'drop-hint';
        empty.textContent = 'Seret berkas atau folder ke Dynamic Island untuk menampung sementara.';
        el.trayList.appendChild(empty);
        return;
      }

      for (const item of trayItems) {
        const row = document.createElement('div');
        row.className = 'list-row is-draggable';
        row.title = `Seret ke Explorer/aplikasi lain • ${item.path}`;
        attachDragOut(row, item.path);

        const badge = document.createElement('span');
        badge.className = 'file-ext';
        badge.textContent = (item.is_dir ? 'DIR' : (item.ext || 'FILE')).slice(0, 4).toUpperCase();

        const body = document.createElement('div');
        body.className = 'row-body';
        const name = document.createElement('span');
        name.className = 'row-title';
        name.textContent = item.name;
        const sub = document.createElement('span');
        sub.className = 'row-sub';
        sub.textContent = item.is_dir ? 'Folder • seret keluar' : `${formatBytes(item.size_bytes)} • seret keluar`;
        body.append(name, sub);

        const actions = document.createElement('div');
        actions.className = 'row-actions';

        const btnOpen = document.createElement('button');
        btnOpen.type = 'button';
        btnOpen.className = 'mini-btn';
        btnOpen.textContent = 'Buka';
        btnOpen.addEventListener('click', () => {
          invoke('tray_open', { path: item.path }).catch((e) => onNotice && onNotice(String(e), true));
        });

        const btnDir = document.createElement('button');
        btnDir.type = 'button';
        btnDir.className = 'mini-btn';
        btnDir.textContent = 'Folder';
        btnDir.title = 'Tampilkan di File Explorer';
        btnDir.addEventListener('click', () => {
          invoke('tray_reveal', { path: item.path }).catch((e) => onNotice && onNotice(String(e), true));
        });

        const btnCopy = document.createElement('button');
        btnCopy.type = 'button';
        btnCopy.className = 'mini-btn';
        btnCopy.textContent = 'Salin';
        btnCopy.title = 'Salin berkas untuk Ctrl+V di Explorer';
        btnCopy.addEventListener('click', () => {
          invoke('tray_copy_files', { paths: [item.path] })
            .then(() => onNotice && onNotice('Berkas disalin ke clipboard'))
            .catch((e) => onNotice && onNotice(String(e), true));
        });

        const btnDel = document.createElement('button');
        btnDel.type = 'button';
        btnDel.className = 'mini-btn is-danger';
        btnDel.textContent = '×';
        btnDel.title = 'Hapus dari File Tray (berkas asli tetap aman)';
        btnDel.addEventListener('click', () => {
          invoke('tray_remove', { path: item.path }).then(renderTray).catch(console.error);
        });

        actions.append(btnOpen, btnDir, btnCopy, btnDel);
        row.append(badge, body, actions);
        el.trayList.appendChild(row);
      }
    }

    el.btnTrayClear.addEventListener('click', () => {
      invoke('tray_clear').then(renderTray).catch(console.error);
    });

    setUtilSubTab('tray');

    return {
      renderSysmon,
      renderClipboard,
      renderTray,
      setUtilSubTab,
    };
  }

  return { create };
})();
