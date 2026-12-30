/* UI preferences: theme, scale, danmaku, sound, playback rate, private browsing, language,
   and danmaku size. Stored in a cookie (st_prefs) and applied before first render to avoid a
   flash; signed-in users also sync a copy to the server (/api/prefs). */
(function () {
  "use strict";

  const COOKIE = "st_prefs";
  const MAXAGE = 60 * 60 * 24 * 365;
  const DEFAULTS = {
    theme: "system",   // system | light | dark
    scale: 1.15,       // 0.95 ~ 1.35
    danmaku: true,
    sound: true,
    rate: 1,           // 0.5 ~ 3
    incognito: false,
    lang: "system",    // system | zh | en
    dmSize: "small",   // small | large
    loop: true,        // loop the active video; off = go to the next one when it ends
    immersive: false,  // fullscreen / hide browser chrome
  };

  const mq = window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null;

  function readCookie() {
    try {
      const m = document.cookie.match(/(?:^|;\s*)st_prefs=([^;]*)/);
      if (!m) return {};
      return JSON.parse(decodeURIComponent(m[1])) || {};
    } catch (e) {
      return {};
    }
  }

  function normalize(p) {
    p = p || {};
    const theme = p.theme === "light" || p.theme === "dark" || p.theme === "system" ? p.theme : DEFAULTS.theme;
    const scale = Number(p.scale) > 0 ? Math.min(1.35, Math.max(0.95, Number(p.scale))) : DEFAULTS.scale;
    const rate = Number(p.rate) >= 0.5 ? Math.min(3, Math.max(0.5, Number(p.rate))) : DEFAULTS.rate;
    const lang = p.lang === "zh" || p.lang === "en" || p.lang === "system" ? p.lang : DEFAULTS.lang;
    return {
      theme: theme,
      scale: scale,
      danmaku: p.danmaku !== false,
      sound: p.sound !== false,
      rate: rate,
      incognito: p.incognito === true,
      lang: lang,
      dmSize: p.dmSize === "large" ? "large" : "small",
      loop: p.loop !== false,
      immersive: p.immersive === true,
      v: 4,
    };
  }

  /* Versions before v2 persisted sound=false when autoplay was blocked, causing a stuck mute.
     v2 resets that stale state once; v3 only adds the language preference and leaves sound alone. */
  function migrate(raw) {
    const next = Object.assign({}, raw || {});
    if (!raw || Number(raw.v) < 2) next.sound = true;
    if (Number(raw.v) < 4) {
      if (raw.loop === undefined) next.loop = true;
      if (raw.immersive === undefined) next.immersive = false;
    }
    next.v = 4;
    return next;
  }

  const hadCookie = (function () {
    try { return /(?:^|;\s*)st_prefs=/.test(document.cookie); } catch (e) { return false; }
  })();
  let saved = hadCookie;
  const rawPrefs = readCookie();
  const prefsNeedMigrate = rawPrefs.v !== 4;
  let prefs = normalize(migrate(rawPrefs));

  function writeCookie() {
    try {
      document.cookie = COOKIE + "=" + encodeURIComponent(JSON.stringify(prefs)) +
        "; Path=/; Max-Age=" + MAXAGE + "; SameSite=Lax";
    } catch (e) { /* ignore in private mode */ }
  }

  function resolvedTheme() {
    if (prefs.theme === "system") return mq && mq.matches ? "light" : "dark";
    return prefs.theme;
  }

  function apply() {
    const root = document.documentElement;
    const t = resolvedTheme();
    root.setAttribute("data-theme", t);
    root.setAttribute("data-theme-pref", prefs.theme);
    root.style.setProperty("--ui-scale", String(prefs.scale));
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute("content", t === "light" ? "#ffffff" : "#0d1117");
    if (mq) mq.onchange = function () { if (prefs.theme === "system") apply(); };
  }

  function emit() {
    window.dispatchEvent(new CustomEvent("st:prefs", { detail: prefs }));
  }

  window.STPrefs = {
    get: function () { return prefs; },
    set: function (patch) {
      prefs = normalize(Object.assign({}, prefs, patch));
      saved = true;
      apply();
      writeCookie();
      emit();
    },
    /* Whether preferences have been saved (cookie present or changed this session). */
    hasSaved: function () { return saved; },
    /* Merge with server-saved preferences (server values take precedence). */
    merge: function (obj) {
      if (!obj || typeof obj !== "object") return;
      if (Number(obj.v) < 2) obj = Object.assign({}, obj, { sound: true, v: 2 });
      prefs = normalize(Object.assign({}, prefs, obj));
      saved = true;
      apply();
      writeCookie();
      emit();
    },
    apply: apply,
    resolvedTheme: resolvedTheme,
  };

  if (prefsNeedMigrate && hadCookie) writeCookie();
  apply();
})();
