// Stands in for Orbit's preload: the same `window.orbit` surface the windows already call, carried over WebView2 messages.
(() => {
  const listeners = {};
  const pending = new Map();
  let next = 0;
  const on = (ch) => (cb) => {
    (listeners[ch] = listeners[ch] || []).push(cb);
  };
  const send = (ch, ...a) => window.ipc.postMessage(JSON.stringify({ ch, a }));
  const call = (ch, ...a) =>
    new Promise((resolve) => {
      const id = ++next;
      pending.set(id, resolve);
      window.ipc.postMessage(JSON.stringify({ ch, a, id }));
    });
  window.__emit = (ch, payload) => (listeners[ch] || []).forEach((f) => f(payload));
  window.__resolve = (id, value) => {
    const r = pending.get(id);
    pending.delete(id);
    if (r) r(value);
  };
  window.orbit = {
    onState: on("menu-state"),
    onPopup: on("popup-state"),
    onPopupPartial: on("popup-partial"),
    onPopupEdit: on("popup-edit"),
    popupCopy: () => send("popup-copy"),
    popupCancel: () => send("popup-cancel"),
    popupSettings: () => send("popup-settings"),
    popupAsk: () => send("popup-ask"),
    popupFollowUp: (q) => send("popup-followup", q),
    popupHover: (inside) => send("popup-hover", inside),
    popupExpand: (open) => send("popup-expand", open),
    popupSize: (h) => send("popup-size", h),
    getSettings: () => call("settings-get"),
    saveSettings: (s) => call("settings-save", s),
    setKey: (p, k) => call("settings-key-set", p, k),
    clearKey: (p) => call("settings-key-clear", p),
    testConnection: (p, m) => call("settings-test", p, m),
    speakTest: (v, r) => call("settings-speak-test", v, r),
    updateStatus: () => call("settings-update-status"),
    updateCheck: () => call("settings-update-check"),
    updateOpen: () => send("settings-update-open"),
    clearHistory: () => call("settings-history-clear"),
    listHistory: () => call("settings-history-list"),
    deleteHistory: (at) => call("settings-history-delete", at),
    showTutorial: () => send("tutorial-show"),
    onTutorial: on("tutorial-start"),
    onTutorialNext: on("tutorial-next"),
    tutorialDone: () => send("tutorial-done"),
    chatInfo: () => call("chat-info"),
    chatSend: (id, messages) => send("chat-send", id, messages),
    chatStop: () => send("chat-stop"),
    chatDictate: () => send("chat-dictate"),
    chatDictateStop: () => send("chat-dictate-stop"),
    chatDictateCancel: () => send("chat-dictate-cancel"),
    onChatDictation: on("chat-dictation"),
    chatCopy: (text) => send("chat-copy", text),
    chatClose: () => send("chat-close"),
    chatSettings: () => send("chat-settings"),
    onChatDelta: on("chat-delta"),
    onChatDone: on("chat-done"),
    onChatStopped: on("chat-stopped"),
    onChatError: on("chat-error"),
    onChatFocus: on("chat-focus"),
    onSpeech: on("speech-play"),
    onSpeechAudio: (cb) => on("speech-audio")((p) => {
      const bin = atob(p.data);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      cb({ data: bytes, last: p.last });
    }),
    onSpeechStop: on("speech-stop"),
    speechDone: (res) => send("speech-done", res),
    regionDone: (drag) => send("region-done", drag),
    regionCancel: () => send("region-cancel"),
    findSearch: (id, text) => send("find-search", id, text),
    findOpen: (id, confirm, folder, path) => call("find-open", id, !!confirm, !!folder, path || null),
    findReveal: (id) => call("find-reveal", id),
    findCopy: (id) => call("find-copy", id),
    findThumb: (id) => call("find-thumb", id),
    findPreview: (id, atMs) => call("find-preview", id, atMs == null ? null : atMs),
    findClose: () => send("find-close"),
    findSettings: () => send("find-settings"),
    findInfo: () => call("find-info"),
    onFindResults: on("find-results"),
    onFindFocus: on("find-focus"),
    onFindQuery: on("find-query"),
    onFindStatus: on("find-status"),
    barInfo: () => call("bar-info"),
    barFind: () => send("bar-find"),
    barChat: () => send("bar-chat"),
    barSettings: () => send("bar-settings"),
    barRect: (left, w, compact) => send("bar-rect", left, w, compact),
    barSettled: () => send("bar-settled"),
    barInteract: () => send("bar-interact"),
    barNetRefresh: () => send("bar-net-refresh"),
    barRadio: (kind, on) => send("bar-radio", kind, !!on),
    barWifiConnect: (ssid) => send("bar-wifi-connect", ssid),
    barBluetooth: () => send("bar-bluetooth"),
    barNavEnd: () => send("bar-nav-end"),
    onBarNav: on("bar-nav"),
    onBarNavKey: on("bar-nav-key"),
    onBarDrag: on("bar-drag"),
    onChatFiles: on("chat-files"),
    barOpen: () => send("bar-click-open"),
    barPanel: (h, left, width) => send("bar-panel", h, left, width),
    barApp: (key, act) => send("bar-app", key, act),
    barAppWindow: (hwnd) => send("bar-app-window", hwnd),
    barNotice: (act, tid) => send("bar-notice", act, tid),
    barTimer: (on) => send("bar-timer", on),
    barPinOrder: (keys) => send("bar-pin-order", keys),
    barStart: () => send("bar-start"),
    barStartApp: (id) => send("bar-start-app", id),
    barStartRefresh: () => send("bar-start-refresh"),
    barVolume: (l) => send("bar-volume", l),
    barMute: (on) => send("bar-mute", !!on),
    barWifi: () => send("bar-wifi"),
    barBattery: () => send("bar-battery"),
    barSound: () => send("bar-sound"),
    barMedia: (act, arg) => send("bar-media", act, arg),
    barToggle: (name) => send("bar-toggle", name),
    barClip: (act, id) => send("bar-clip", act, id),
    barTimerDone: () => send("bar-timer-done"),
    onBarSys: on("bar-sys"),
    barStatus: () => call("bar-status"),
    barRestore: () => call("bar-restore-taskbar"),
    barSelfTest: () => call("bar-selftest"),
    barSet: (patch) => call("bar-set", patch),
    onBarStats: on("bar-stats"),
    onBarConfig: on("bar-config"),
    onBarRing: on("bar-ring"),
    onBarRingMove: on("bar-ring-move"),
    onBarRingCancel: on("bar-ring-cancel"),
    onBarOpen: on("bar-open"),
    onBarPeek: on("bar-peek"),
    onBarVoice: on("bar-voice"),
    onBarStartOpen: on("bar-start-open"),
    onBarOsd: on("bar-osd"),
    onBarLaunch: on("bar-launch"),
    onWinEnter: on("win-enter"),
    onWinLeave: on("win-leave"),
    onBarClose: on("bar-close"),
    findOpenWindow: () => send("find-open-window"),
    findStatus: () => call("find-status"),
    findSet: (patch) => call("find-set", patch),
    findAddFolder: () => call("find-add-folder"),
    findRemoveFolder: (p) => call("find-remove-folder", p),
    findExclude: (p, on) => call("find-exclude", p, on),
    findPause: () => call("find-pause"),
    findResume: () => call("find-resume"),
    findRebuild: () => call("find-rebuild"),
    findClear: () => call("find-clear"),
    findDownloadModel: () => call("find-model-download"),
    findDownloadClip: () => call("find-clip-download"),
    submitManual: (t) => send("manual-submit", t),
    cancelManual: () => send("manual-cancel"),
  };

  // Interface translation, as Orbit's preload did it: exact English text first, then "{x}" patterns.
  // English (and anything unknown) is left exactly as written.
  const ui = window.__UI || { lang: "en", rtl: false, exact: [], patterns: [] };
  let tx = (text) => text;
  // For text a page builds itself: window.__t("Battery {n}%", { n: 5 }) translates the key, then fills the parts in.
  window.__tx = (text) => tx(text);
  window.__t = (key, vars) => window.__tx(key).replace(/\{(\w+)\}/g, (m, k) => (vars && k in vars ? String(vars[k]) : m));
  if (ui.lang !== "en") {
    const exact = new Map(ui.exact);
    const patterns = ui.patterns.map((p) => ({ re: new RegExp(p.src, "s"), to: p.to, slots: p.slots }));
    tx = (text) => {
      const t = text.trim();
      if (!t) return text;
      const hit = exact.get(t);
      if (hit !== undefined) return text.replace(t, hit);
      for (const p of patterns) {
        const m = p.re.exec(t);
        if (!m) continue;
        const got = {};
        p.slots.forEach((n, i) => (got[n] = tx(m[i + 1])));
        return text.replace(t, p.to.replace(/\{(\w+)\}/g, (_x, k) => got[k] ?? ""));
      }
      return text;
    };
    const ATTRS = ["placeholder", "aria-label", "title", "alt"];
    const SKIP = new Set(["SCRIPT", "STYLE", "TEXTAREA"]);
    const walk = (n) => {
      if (n.nodeType === Node.TEXT_NODE) {
        if (n.parentElement && n.parentElement.closest("[data-notr]")) return; // chat messages are content, never interface text
        const v = n.nodeValue || "";
        const out = tx(v);
        if (out !== v) n.nodeValue = out;
        return;
      }
      if (n.nodeType !== Node.ELEMENT_NODE) return;
      if (SKIP.has(n.tagName) || n.hasAttribute("data-notr")) return;
      for (const a of ATTRS) {
        const v = n.getAttribute(a);
        if (v) {
          const out = tx(v);
          if (out !== v) n.setAttribute(a, out);
        }
      }
      n.childNodes.forEach(walk);
    };
    document.addEventListener("DOMContentLoaded", () => {
      document.documentElement.lang = ui.lang;
      if (ui.rtl) document.documentElement.dir = "rtl";
      walk(document.documentElement);
      new MutationObserver((records) => {
        for (const r of records) {
          if (r.type === "childList") r.addedNodes.forEach(walk);
          else if (r.type === "characterData") walk(r.target);
          else if (r.target instanceof Element) walk(r.target);
        }
      }).observe(document.documentElement, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ATTRS });
    });
  }
})();
