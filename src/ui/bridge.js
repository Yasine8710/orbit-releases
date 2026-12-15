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
    ringHover: (index) => send("ring-hover", index),
    ringPick: (index) => send("ring-pick", index),
    ringDismiss: () => send("ring-dismiss"),
    onBadge: on("badge-show"),
    badgeOpen: () => send("badge-open"),
    badgeTranslate: () => send("badge-translate"),
    badgeHover: (inside) => send("badge-hover", inside),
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
    popupStyle: (style) => send("popup-style", style),
    getSettings: () => call("settings-get"),
    saveSettings: (s) => call("settings-save", s),
    setKey: (p, k) => call("settings-key-set", p, k),
    clearKey: (p) => call("settings-key-clear", p),
    testConnection: (p, m) => call("settings-test", p, m),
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
      cb({ data: bytes, last: p.last });
    }),
    onSpeechStop: on("speech-stop"),
    speechDone: (res) => send("speech-done", res),
    regionDone: (drag) => send("region-done", drag),
    regionCancel: () => send("region-cancel"),
    submitManual: (t) => send("manual-submit", t),
    cancelManual: () => send("manual-cancel"),
  };

  // Interface translation, as Orbit's preload did it: exact English text first, then "{x}" patterns.
  // English (and anything unknown) is left exactly as written.
  const ui = window.__UI || { lang: "en", rtl: false, exact: [], patterns: [] };
  if (ui.lang !== "en") {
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
  document.addEventListener("DOMContentLoaded", () => {
    const badgeBtn = document.getElementById("orbit-badge-btn");
    if (!badgeBtn) return;
    badgeBtn.addEventListener("click", () => window.orbit.badgeOpen());
    badgeBtn.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      window.orbit.badgeTranslate();
    });
    badgeBtn.addEventListener("mouseenter", () => window.orbit.badgeHover(true));
    badgeBtn.addEventListener("mouseleave", () => window.orbit.badgeHover(false));
    document.addEventListener("contextmenu", (e) => e.preventDefault());
    window.orbit.onBadge(() => {
      badgeBtn.classList.remove("in");
      badgeBtn.getBoundingClientRect();
      badgeBtn.classList.add("in");
    });
  });
})();
