// The hidden recorder page gets only this: start/stop from the app, and its own reports back.
(() => {
  const listeners = {};
  const on = (ch) => (cb) => { (listeners[ch] = listeners[ch] || []).push(cb); };
  window.__emit = (ch, p) => (listeners[ch] || []).forEach((f) => f(p));
  const send = (ch, ...a) => window.ipc.postMessage(JSON.stringify({ ch, a }));
  const b64 = (u8) => {
    let s = "";
    const n = 0x8000;
    for (let i = 0; i < u8.length; i += n) s += String.fromCharCode.apply(null, u8.subarray(i, i + n));
    return btoa(s);
  };
  window.rec = {
    onStart: on("voice-rec-start"),
    onStop: on("voice-rec-stop"),
    ready: (id) => send("voice-rec-ready", id),
    level: (id, level) => send("voice-rec-level", id, level),
    audio: (id, wavBytes) => send("voice-rec-audio", id, b64(wavBytes)),
    fail: (id, reason) => send("voice-rec-fail", id, reason),
  };
})();
