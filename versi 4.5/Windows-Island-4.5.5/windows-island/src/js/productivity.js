// Modul Produktivitas: Pomodoro Timer, Stopwatch, dan Kalender/Pengingat Jadwal.
'use strict';

window.IslandProductivity = (() => {
  function playChime() {
    try {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) return;
      const ctx = new AudioCtx();
      const notes = [587.33, 880.0];
      notes.forEach((freq, i) => {
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = 'sine';
        osc.frequency.value = freq;
        gain.gain.setValueAtTime(0.001, ctx.currentTime + i * 0.16);
        gain.gain.exponentialRampToValueAtTime(0.14, ctx.currentTime + i * 0.16 + 0.02);
        gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + i * 0.16 + 0.45);
        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.start(ctx.currentTime + i * 0.16);
        osc.stop(ctx.currentTime + i * 0.16 + 0.48);
      });
      setTimeout(() => ctx.close().catch(() => {}), 900);
    } catch {
      // Abaikan jika Web Audio diblokir.
    }
  }

  function todayIso() {
    const d = new Date();
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
  }

  function formatMinutesUntil(mins) {
    if (mins == null) return '';
    if (mins < 0) return 'Lewat';
    if (mins === 0) return 'Sekarang';
    if (mins < 60) return `${mins} mnt lagi`;
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    if (h < 24) return m > 0 ? `${h}j ${m}m lagi` : `${h}j lagi`;
    return `${Math.floor(h / 24)} hari lagi`;
  }

  function create({ el, invoke, onCompactChange, onNotice }) {
    let subTab = 'pomo';
    let lastData = null;

    function setSubTab(tab) {
      subTab = tab;
      el.prodTabPomo.setAttribute('aria-selected', String(tab === 'pomo'));
      el.prodTabSw.setAttribute('aria-selected', String(tab === 'sw'));
      el.prodTabCal.setAttribute('aria-selected', String(tab === 'cal'));
      el.panePomo.hidden = tab !== 'pomo';
      el.paneSw.hidden = tab !== 'sw';
      el.paneCal.hidden = tab !== 'cal';
    }

    el.prodTabPomo.addEventListener('click', () => setSubTab('pomo'));
    el.prodTabSw.addEventListener('click', () => setSubTab('sw'));
    el.prodTabCal.addEventListener('click', () => setSubTab('cal'));

    // Isi tanggal default pada form tambah jadwal.
    el.calDate.value = todayIso();

    function render(data) {
      if (!data) return;
      lastData = data;

      // Pomodoro
      const p = data.pomodoro;
      el.pomoDisplay.textContent = p.display;
      el.pomoPhaseLabel.textContent = p.phase_label;
      el.pomoDone.textContent = `${p.completed_focus} sesi`;
      const pct = p.total_secs > 0
        ? Math.max(0, Math.min(100, ((p.total_secs - p.remaining_secs) / p.total_secs) * 100))
        : 0;
      el.pomoBar.style.width = `${pct.toFixed(1)}%`;
      for (const [btn, key] of [
        [el.pomoPhaseFocus, 'focus'],
        [el.pomoPhaseShort, 'short_break'],
        [el.pomoPhaseLong, 'long_break'],
      ]) {
        btn.setAttribute('aria-pressed', String(p.phase === key));
      }
      if (p.running) {
        el.pomoToggle.textContent = 'Jeda';
        el.pomoToggle.dataset.action = 'pause';
      } else if (p.remaining_secs < p.total_secs) {
        el.pomoToggle.textContent = 'Lanjutkan';
        el.pomoToggle.dataset.action = 'resume';
      } else {
        el.pomoToggle.textContent = 'Mulai';
        el.pomoToggle.dataset.action = 'start';
      }

      // Stopwatch
      const s = data.stopwatch;
      el.swDisplay.textContent = s.display;
      if (s.running) {
        el.swToggle.textContent = 'Jeda';
        el.swToggle.dataset.action = 'pause';
      } else if (s.elapsed_ms > 0) {
        el.swToggle.textContent = 'Lanjutkan';
        el.swToggle.dataset.action = 'resume';
      } else {
        el.swToggle.textContent = 'Mulai';
        el.swToggle.dataset.action = 'start';
      }

      // Indikator di tab Timer & mode Kecil/Idle
      const hasTimer = Boolean(data.compact_timer_text);
      const hasSoon = Boolean(data.next_event && data.next_event.soon);
      el.tabTimerBadge.hidden = !(p.running || s.running || hasSoon);
      el.idleTimerText.textContent = data.compact_timer_text || '';
      el.idleTimerText.hidden = !hasTimer;
      el.barTimerPill.hidden = !hasTimer;
      if (hasTimer) {
        el.barTimerPill.textContent = data.compact_timer_text;
        el.barTimerPill.dataset.kind = data.compact_timer_kind || 'pomodoro';
      }
      el.barCalDot.hidden = !hasSoon;
      if (hasSoon) {
        el.barCalDot.title = `${data.next_event.title} (${formatMinutesUntil(data.next_event.minutes_until)})`;
      }

      // Kalender / Jadwal
      el.calList.textContent = '';
      if (!data.events || data.events.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'empty-state';
        empty.textContent = 'Belum ada jadwal. Tambah atau impor file .ics.';
        el.calList.appendChild(empty);
      } else {
        for (const ev of data.events) {
          const row = document.createElement('div');
          row.className = ev.soon ? 'list-row is-soon' : 'list-row';
          const body = document.createElement('div');
          body.className = 'row-body';
          const title = document.createElement('span');
          title.className = 'row-title';
          title.textContent = ev.title;
          const sub = document.createElement('span');
          sub.className = 'row-sub';
          const eta = formatMinutesUntil(ev.minutes_until);
          sub.textContent = `${ev.date} ${ev.time}${eta ? ` \u00b7 ${eta}` : ''}`;
          body.append(title, sub);

          const btnDel = document.createElement('button');
          btnDel.type = 'button';
          btnDel.className = 'mini-btn is-danger';
          btnDel.textContent = '×';
          btnDel.title = 'Hapus jadwal';
          btnDel.addEventListener('click', () => {
            invoke('calendar_delete', { id: ev.id }).then(render).catch(console.error);
          });

          row.append(body, btnDel);
          el.calList.appendChild(row);
        }
      }

      if (onCompactChange) {
        onCompactChange({
          hasTimer,
          running: p.running || s.running,
          timerText: data.compact_timer_text,
          hasSoon,
        });
      }
    }

    el.pomoToggle.addEventListener('click', () => {
      const action = el.pomoToggle.dataset.action || 'start';
      invoke('pomo_control', { action, phase: null }).then(render).catch(console.error);
    });

    el.pomoReset.addEventListener('click', () => {
      invoke('pomo_control', { action: 'reset', phase: null }).then(render).catch(console.error);
    });

    for (const [btn, phase] of [
      [el.pomoPhaseFocus, 'focus'],
      [el.pomoPhaseShort, 'short_break'],
      [el.pomoPhaseLong, 'long_break'],
    ]) {
      btn.addEventListener('click', () => {
        invoke('pomo_control', { action: 'phase', phase }).then(render).catch(console.error);
      });
    }

    el.swToggle.addEventListener('click', () => {
      const action = el.swToggle.dataset.action || 'start';
      invoke('stopwatch_control', { action }).then(render).catch(console.error);
    });

    el.swReset.addEventListener('click', () => {
      invoke('stopwatch_control', { action: 'reset' }).then(render).catch(console.error);
    });

    el.calForm.addEventListener('submit', (e) => {
      e.preventDefault();
      const title = el.calTitle.value.trim();
      const date = el.calDate.value || todayIso();
      const time = el.calTime.value || '09:00';
      const remindMins = Number(el.calRemind.value) || 10;
      invoke('calendar_add', { title, date, time, remindMins })
        .then((next) => {
          el.calTitle.value = '';
          render(next);
          if (onNotice) onNotice('Jadwal ditambahkan');
        })
        .catch((err) => onNotice && onNotice(String(err), true));
    });

    el.btnCalImport.addEventListener('click', () => el.calFileInput.click());
    el.calFileInput.addEventListener('change', () => {
      const file = el.calFileInput.files && el.calFileInput.files[0];
      if (!file) return;
      file.text().then((content) => {
        invoke('calendar_import_ics', { content })
          .then(([added, view]) => {
            render(view);
            if (onNotice) onNotice(`${added} jadwal diimpor dari .ics`);
          })
          .catch((err) => onNotice && onNotice(String(err), true));
      });
      el.calFileInput.value = '';
    });

    setSubTab('pomo');

    return {
      render,
      playChime,
      setSubTab,
      hasRunningTimer: () => Boolean(lastData && (lastData.pomodoro.running || lastData.stopwatch.running)),
      hasAnyTimer: () => Boolean(lastData && lastData.compact_timer_text),
    };
  }

  return { create };
})();
