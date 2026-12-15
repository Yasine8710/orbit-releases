// Linux: WebKitGTK is built without speech synthesis, so the pages' speechSynthesis is served by Speech Dispatcher
// through Orbit. Same surface the pages use: getVoices, voiceschanged, speak with onend/onerror, cancel.
if (!("speechSynthesis" in window)) (() => {
  let voices = [], current = null, next = 0;
  const events = new EventTarget();
  const post = (ch, ...a) => window.ipc.postMessage(JSON.stringify({ ch, a }));
  window.__ttsVoices = (list) => {
    voices = list.map(([name, lang]) => ({ name, lang, voiceURI: name, localService: true, default: false }));
    events.dispatchEvent(new Event("voiceschanged"));
  };
  window.__ttsEnd = (id, error) => {
    if (!current || current.id !== id) return;
    const u = current.u;
    current = null;
    if (error) u.onerror && u.onerror({ error });
    else u.onend && u.onend({});
  };
  window.SpeechSynthesisUtterance = class {
    constructor(text) { Object.assign(this, { text, voice: null, lang: "", rate: 1, onend: null, onerror: null }); }
  };
  window.speechSynthesis = {
    getVoices: () => voices.slice(),
    speak(u) {
      this.cancel();
      current = { id: ++next, u };
      post("tts-speak", current.id, u.text, u.voice ? u.voice.name : null, u.lang || null, u.rate);
    },
    cancel() {
      if (!current) return;
      const u = current.u;
      current = null;
      post("tts-cancel");
      u.onerror && u.onerror({ error: "canceled" });
    },
    addEventListener: (t, f) => events.addEventListener(t, f),
    removeEventListener: (t, f) => events.removeEventListener(t, f),
  };
  document.addEventListener("DOMContentLoaded", () => post("tts-voices")); // answered into the loaded page, not the blank one before it
})();
