// Ekstraksi warna dominan sampul album untuk tema aksen dinamis Dynamic Island.
'use strict';

window.IslandTheme = (() => {
  const DEFAULT_ACCENT = [110, 178, 255]; // #6eb2ff

  function rgbToHsl(r, g, b) {
    r /= 255; g /= 255; b /= 255;
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    let h = 0;
    let s = 0;
    const l = (max + min) / 2;
    if (max !== min) {
      const d = max - min;
      s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
      switch (max) {
        case r: h = (g - b) / d + (g < b ? 6 : 0); break;
        case g: h = (b - r) / d + 2; break;
        default: h = (r - g) / d + 4; break;
      }
      h /= 6;
    }
    return [h, s, l];
  }

  function hslToRgb(h, s, l) {
    if (s === 0) {
      const v = Math.round(l * 255);
      return [v, v, v];
    }
    const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
    const p = 2 * l - q;
    const hue2rgb = (t) => {
      if (t < 0) t += 1;
      if (t > 1) t -= 1;
      if (t < 1 / 6) return p + (q - p) * 6 * t;
      if (t < 1 / 2) return q;
      if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
      return p;
    };
    return [
      Math.round(hue2rgb(h + 1 / 3) * 255),
      Math.round(hue2rgb(h) * 255),
      Math.round(hue2rgb(h - 1 / 3) * 255),
    ];
  }

  function applyRgb([r, g, b]) {
    const root = document.documentElement.style;
    root.setProperty('--accent', `rgb(${r}, ${g}, ${b})`);
    root.setProperty('--accent-soft', `rgba(${r}, ${g}, ${b}, 0.16)`);
    root.setProperty('--accent-border', `rgba(${r}, ${g}, ${b}, 0.38)`);
    root.setProperty('--accent-glow', `rgba(${r}, ${g}, ${b}, 0.52)`);
    root.setProperty('--selected', `rgba(${r}, ${g}, ${b}, 0.25)`);
  }

  function reset() {
    applyRgb(DEFAULT_ACCENT);
  }

  function extractFromImage(img) {
    try {
      const size = 24;
      const canvas = document.createElement('canvas');
      canvas.width = size;
      canvas.height = size;
      const ctx = canvas.getContext('2d', { willReadFrequently: true });
      if (!ctx) return reset();
      ctx.drawImage(img, 0, 0, size, size);
      const data = ctx.getImageData(0, 0, size, size).data;

      // Bucket warna berdasarkan hue agar warna aksen hidup menang atas latar abu/hitam.
      const buckets = Array.from({ length: 12 }, () => ({ w: 0, r: 0, g: 0, b: 0 }));
      for (let i = 0; i < data.length; i += 4) {
        const r = data[i];
        const g = data[i + 1];
        const b = data[i + 2];
        const a = data[i + 3];
        if (a < 120) continue;
        const [h, s, l] = rgbToHsl(r, g, b);
        if (l < 0.12 || l > 0.90 || s < 0.15) continue;
        const weight = s * (1 - Math.abs(l - 0.52));
        const idx = Math.min(11, Math.floor(h * 12));
        buckets[idx].w += weight;
        buckets[idx].r += r * weight;
        buckets[idx].g += g * weight;
        buckets[idx].b += b * weight;
      }

      let best = buckets[0];
      for (const bucket of buckets) {
        if (bucket.w > best.w) best = bucket;
      }
      if (!best || best.w <= 0.2) {
        reset();
        return;
      }
      const avgR = best.r / best.w;
      const avgG = best.g / best.w;
      const avgB = best.b / best.w;
      const [h, s, l] = rgbToHsl(avgR, avgG, avgB);
      // Pastikan kontras teks & keterbacaan tetap tinggi pada latar gelap.
      const tunedS = Math.max(0.55, Math.min(0.88, s * 1.15));
      const tunedL = Math.max(0.58, Math.min(0.72, l < 0.55 ? 0.64 : l));
      applyRgb(hslToRgb(h, tunedS, tunedL));
    } catch {
      reset();
    }
  }

  return { applyRgb, reset, extractFromImage };
})();
