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
    onBadge: on("badge-show"),
    badgeOpen: () => send("badge-open"),
    badgeRun: () => send("badge-run"),
    badgeHover: (inside) => send("badge-hover", inside),
    onPopup: on("popup-state"),
    onPopupPartial: on("popup-partial"),
    onPopupEdit: on("popup-edit"),
    popupCopy: () => send("popup-copy"),
    popupCancel: () => send("popup-cancel"),
    popupSend: () => send("popup-send"),
    popupSettings: () => send("popup-settings"),
    popupAsk: () => send("popup-ask"),
    popupFollowUp: (q) => send("popup-followup", q),
    popupHover: (inside) => send("popup-hover", inside),
    popupExpand: (open) => send("popup-expand", open),
    popupSize: (h) => send("popup-size", h),
    popupStyle: (s) => send("popup-style", s),
    getSettings: () => call("settings-get"),
    saveSettings: (s) => call("settings-save", s),
    setKey: (p, k) => call("settings-key-set", p, k),
    clearKey: (p) => call("settings-key-clear", p),
    testConnection: (p, m) => call("settings-test", p, m),
    ollamaStatus: () => call("ollama-status"),
    ollamaPull: (m) => send("ollama-pull", m),
    ollamaPullCancel: () => send("ollama-pull-cancel"),
    listModels: (u) => call("settings-models", u),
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
      cb({ data: bytes, last: p.last, hz: p.hz });
    }),
    onSpeechStop: on("speech-stop"),
    speechDone: (res) => send("speech-done", res),
    regionDone: (drag) => send("region-done", drag),
    regionCancel: () => send("region-cancel"),
    submitManual: (t) => send("manual-submit", t),
    cancelManual: () => send("manual-cancel"),
    ringHover: (index) => send("ring-hover", index),
    ringPick: (index) => send("ring-pick", index),
    ringDismiss: () => send("ring-dismiss"),
    onRelease: on("ring-release"),
  };

  // Bundled Vazirmatn font: injected only for the Persian (`fa`) interface.
  const injectFont = () => {
    const b64 = window.__ORBIT_FONT_B64;
    if (!b64 || !document.head || document.getElementById("orbit-font")) return;
    const src = 'url("data:font/woff2;base64,' + b64 + '") format("woff2")';
    const css =
      '@font-face{font-family:"OrbitVazirmatn";src:' + src + ';font-weight:100 900;font-style:normal;font-display:swap;}' +
      ':root[lang="fa"]{--font:"OrbitVazirmatn","Vazirmatn","Segoe UI Variable Text","Segoe UI Variable","Segoe UI",system-ui,sans-serif;}';
    const style = document.createElement("style");
    style.id = "orbit-font";
    style.textContent = css;
    document.head.appendChild(style);
  };

  document.addEventListener("DOMContentLoaded", () => {
    const badge = document.getElementById("orbit-badge");
    if (!badge) return;
    // Split badge: the mark opens the menu; the label half (and a right-click anywhere on it) runs the action Rust picked
    // for the selection (word: Translate, sentence: Explain, paragraph: Summarize).
    const go = document.getElementById("orbit-badge-go");
    document.getElementById("orbit-badge-btn").addEventListener("click", () => window.orbit.badgeOpen());
    go.addEventListener("click", () => window.orbit.badgeRun());
    badge.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      window.orbit.badgeRun();
    });
    badge.addEventListener("mouseenter", () => window.orbit.badgeHover(true));
    badge.addEventListener("mouseleave", () => window.orbit.badgeHover(false));
    document.addEventListener("contextmenu", (e) => e.preventDefault());
    window.orbit.onBadge((p) => {
      if (p && p.label) go.textContent = p.label;
      badge.classList.remove("in");
      badge.getBoundingClientRect();
      badge.classList.add("in");
    });
  });

  // Interface translation, as Orbit's preload did it: exact English text first, then "{x}" patterns.
  // English (and anything unknown) is left exactly as written; on Linux it has a few entries for texts that name Windows.
  const ui = window.__UI || { lang: "en", rtl: false, exact: [], patterns: [] };
  if (ui.lang !== "en" || ui.exact.length) {
    const exact = new Map(ui.exact);
    const patterns = ui.patterns.map((p) => ({ re: new RegExp(p.src, "s"), to: p.to, slots: p.slots }));
    const tx = (text) => {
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
      if (n.hasAttribute("data-notr")) return;
      for (const a of ATTRS) {
        const v = n.getAttribute(a);
        if (v) {
          const out = tx(v);
          if (out !== v) n.setAttribute(a, out);
        }
      }
      if (!SKIP.has(n.tagName)) n.childNodes.forEach(walk); // a textarea's text is the user's, its placeholder is interface
    };
    document.addEventListener("DOMContentLoaded", () => {
      document.documentElement.lang = ui.lang;
      if (ui.rtl) document.documentElement.dir = "rtl";
      if (ui.lang === "fa") injectFont();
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
