"""Builds the README pictures in media/readme: the animated banner, its still, the buttons,
the chat window and the action icons.

The ring and the answer card are the app's own pages (src/ui), driven through the real src/ui/bridge.js,
so they always match what Orbit shows. Needs Python Playwright, Pillow and Microsoft Edge.
Usage (from the repo root): python scripts/readme_art.py
"""
import io, pathlib
from PIL import Image
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "media" / "readme"
FPS = 30
W, H = 1280, 480
PX, PY = 766, 244  # where the pointer stops, so where the ring opens
EN, FR, TYPO = "AI at your|cursor.", "L'IA à votre|curseur.", "AI at yuor|cursor."  # | is the line break
# Default ring order, as in results/linux-parity/windows/dark-en/list.png.
ACTIONS = [("translate", "Translate"), ("rewrite", "Rewrite"), ("simplify", "Simplify"), ("explain", "Explain"),
           ("fix", "Fix"), ("examples", "Examples"), ("synonyms", "Synonyms"), ("summarize", "Summarize"),
           ("screenshot", "Screenshot"), ("ocr", "Screen text")]
MARK = (OUT / "mark.svg").read_text(encoding="utf-8")
# The card reports its height the way it does in the app; here the banner page resizes it.
STUB = """window.ipc = { postMessage(m) { const { ch, a } = JSON.parse(m); if (ch === 'popup-size') parent.postMessage(a[0], '*'); } };
""" + (ROOT / "src/ui/bridge.js").read_text(encoding="utf-8")

BANNER = f"""<!doctype html><html><head><meta charset="utf-8"><style>
  html, body {{ margin: 0; background: transparent; }}
  #b {{ position: relative; width: {W}px; height: {H}px; overflow: hidden; border-radius: 20px; background: #0a0a0a; color: #fff;
        font-family: "Segoe UI Variable Display", "Segoe UI", sans-serif; }}
  #b::after {{ content: ""; position: absolute; inset: 0; border-radius: 20px; box-shadow: inset 0 0 0 1.5px rgba(255,255,255,.13); }}  /* an edge on GitHub's dark page */
  #brand {{ position: absolute; left: 72px; top: 50px; display: flex; align-items: center; gap: 12px; font-size: 30px; font-weight: 650; letter-spacing: -0.02em; }}
  #brand svg {{ width: 40px; height: 40px; }}
  #h {{ position: absolute; left: 68px; top: 120px; font-size: 116px; font-weight: 700; line-height: 120px; letter-spacing: -0.045em; white-space: pre; }}
  #h span {{ position: relative; display: block; width: fit-content; height: 120px; }}  /* line by line, so a highlight never covers the line above */
  #h span:first-child {{ z-index: 1; }}
  #h .s {{ background: linear-gradient(#2a62d0, #2a62d0) 0 0 / 100% 120px no-repeat; }}
  #h i {{ display: inline-block; width: 4px; height: 92px; margin-left: 6px; background: #fff; vertical-align: -12px; }}
  #keys {{ position: absolute; left: 72px; top: 394px; display: flex; gap: 8px; }}
  #keys b {{ padding: 0 14px; height: 38px; border-radius: 9px; font: 600 18px/38px "Segoe UI Variable Text", "Segoe UI", sans-serif; color: rgba(255,255,255,.62);
             box-shadow: inset 0 0 0 1px rgba(255,255,255,.24); }}
  #keys.down b {{ background: #fff; color: #0a0a0a; box-shadow: none; }}
  iframe {{ position: absolute; border: 0; visibility: hidden; transform-origin: 0 0; }}
  #ring {{ left: {PX - 160 * 1.4}px; top: {PY - 160 * 1.4}px; width: 320px; height: 364px; transform: scale(1.4); }}
  #card {{ left: {PX - 4}px; top: {PY - 50}px; width: 448px; height: 229px; transform: scale(1.15); }}
  #cur {{ position: absolute; left: 0; top: 0; width: 24px; }}
</style></head><body><div id="b">
  <div id="brand">{MARK}Orbit</div><div id="h"></div><div id="keys"></div>
  <iframe id="ring" src="{(ROOT / 'src/ui/radial-menu/menu.html').as_uri()}"></iframe>
  <iframe id="card" src="{(ROOT / 'src/ui/result-popup/result.html').as_uri()}"></iframe>
  <svg id="cur" viewBox="0 0 22 34"><path d="M1 1v27l6.5-6 4.4 10.2 4.6-2-4.4-10H21z" fill="#111" stroke="#fff" stroke-width="1.8" stroke-linejoin="round"/></svg>
</div><script>
  const $ = (id) => document.getElementById(id);
  addEventListener('message', (e) => {{ $('card').style.height = e.data + 48 + 'px'; }});
  const span = (t, on) => {{ const s = document.createElement('span'); s.textContent = t; if (on) s.className = 's'; return s; }};
  window.head = (text, sel, caret) => {{
    const h = $('h'); h.replaceChildren();
    text.split('|').forEach((line) => h.append(span(line, sel)));
    if (caret) h.lastChild.append(document.createElement('i'));
  }};
  window.keys = (names, down) => {{ $('keys').replaceChildren(...names.map((n) => Object.assign(document.createElement('b'), {{ textContent: n }}))); $('keys').classList.toggle('down', down); }};
  window.show = (id, on) => {{ $(id).style.visibility = on ? 'visible' : 'hidden'; }};
  window.cur = (x, y) => {{ $('cur').style.transform = `translate(${{x}}px, ${{y}}px)`; }};
</script></body></html>"""

# Steps every CSS animation and transition by hand, so each frame is exact however slow the capture is.
TICK = """(dt) => { for (const a of document.getAnimations()) {
  if (!a.__t) { a.pause(); a.__t = 1; a.currentTime = 0; }
  const t = a.currentTime + dt, end = a.effect.getComputedTiming().endTime;
  if (t >= end) a.finish(); else a.currentTime = t; } }"""


class Film:
    def __init__(self, pg):
        self.pg, self.shots, self.at = pg, [], (PX, PY)
        self.ring = next(f for f in pg.frames if f.url.endswith("menu.html"))
        self.card = next(f for f in pg.frames if f.url.endswith("result.html"))

    def js(self, code, *args):
        self.pg.evaluate(f"(a) => {code}(...a)", list(args))

    def roll(self, seconds):
        for _ in range(max(1, round(seconds * FPS))):
            for f in (self.ring, self.card):
                f.evaluate(TICK, 1000 / FPS)
            self.shots.append(self.pg.locator("#b").screenshot(omit_background=True))

    def move(self, x, y, seconds, each=None):
        (x0, y0), n = self.at, round(seconds * FPS)
        for i in range(1, n + 1):
            k = i / n
            k = k * k * (3 - 2 * k)
            self.js("cur", x0 + (x - x0) * k, y0 + (y - y0) * k)
            if each:
                each(k)
            self.roll(1 / FPS)
        self.at = (x, y)

    def press(self, names):
        self.js("keys", names, True)
        self.roll(0.3)
        self.js("keys", names, False)

    def menu(self, index, reveal=False):
        state = {"actions": [{"id": i, "label": l} for i, l in ACTIONS], "index": index, "reveal": reveal}
        self.ring.evaluate("s => window.__emit('menu-state', s)", state)

    def select(self, text):
        self.js("keys", ["Ctrl", "Alt", "Space"], False)
        self.move(66, 150, 0.55)
        self.move(PX, PY, 0.6, lambda k: self.js("head", text, k > 0.35))
        self.roll(0.25)

    def open_ring(self):
        self.press(["Ctrl", "Alt", "Space"])
        self.menu(0, reveal=True)
        self.js("show", "ring", True)
        self.roll(0.7)

    def answer(self, index, old, new):
        for i in range(1, index + 1):
            self.menu(i)
            self.roll(0.17)
        self.roll(0.6)
        self.js("show", "ring", False)
        name, text = ACTIONS[index][1], new.replace("|", " ")
        pop = lambda s: self.card.evaluate("s => window.__emit('popup-state', s)", {"action": name, "provider": "Google Gemini", "fixedHeight": 400, **s})
        pop({"kind": "loading"})
        self.pg.wait_for_timeout(120)  # the card measures itself on the next real frame
        self.js("show", "card", True)
        self.roll(0.75)
        words = text.split(" ")
        for i in range(1, len(words) + 1):
            self.card.evaluate("t => window.__emit('popup-partial', t)", " ".join(words[:i]))
            self.roll(0.1)
        pop({"kind": "result", "text": text, "canReplace": True})
        self.pg.wait_for_timeout(120)
        self.js("keys", ["Ctrl", "Alt", "V"], False)
        self.roll(1.1)
        self.press(["Ctrl", "Alt", "V"])
        self.js("show", "card", False)
        self.js("head", new, False)
        self.roll(1.3)

    def type(self, text):
        self.js("keys", ["Ctrl", "Alt", "Space"], False)
        for i in range(len(text) + 1):
            self.js("head", text[:i], False, True)
            self.roll(0.06)
        self.roll(0.3)
        self.js("head", text, False)


def film(b):
    page_file = OUT / "banner.build.html"
    page_file.write_text(BANNER, encoding="utf-8")
    try:
        ctx = b.new_context(viewport={"width": W, "height": H}, device_scale_factor=1.3, color_scheme="dark", bypass_csp=True)
        ctx.add_init_script(STUB)
        pg = ctx.new_page()
        pg.goto(page_file.as_uri())
        f = Film(pg)
        f.ring.add_style_tag(content="#hint { display: none }")  # too small to read at README width
        f.js("head", EN, True)
        f.js("cur", PX, PY)
        f.open_ring()
        assert f.ring.evaluate("document.getElementById('clabel').textContent") == "Translate"
        f.shots.clear()  # the loop starts with the ring open, so the first frame already shows Orbit
        f.roll(0.5)
        f.answer(0, EN, FR)
        f.type(TYPO)
        f.select(TYPO)
        f.open_ring()
        f.answer(4, TYPO, EN)
        f.select(EN)
        f.open_ring()
        ctx.close()
    finally:
        page_file.unlink()
    frames, times = [], []
    for i, s in enumerate(f.shots):
        ms = round((i + 1) * 1000 / FPS) - round(i * 1000 / FPS)
        if i and s == f.shots[i - 1]:
            times[-1] += ms
        else:
            frames.append(Image.open(io.BytesIO(s)).convert("RGBA"))
            times.append(ms)
    frames[0].save(OUT / "banner-still.png", optimize=True)
    frames[0].save(OUT / "banner.webp", save_all=True, append_images=frames[1:], duration=times, loop=0, lossless=True, quality=60, method=4, minimize_size=True)
    print("banner", len(frames), "frames", sum(times) / 1000, "s", (OUT / "banner.webp").stat().st_size, "bytes")


ARROWS = {"download": '<path d="M12 4v11m-5-5 5 5 5-5M5 20h14"/>', "website": '<path d="M7 17 17 7M9 7h8v8"/>'}


def button(b, name, title, sub, theme):
    light = theme == "light"
    ink, paper = ("#fff", "#0a0a0a") if light else ("#0a0a0a", "#fff")
    if name == "website":  # the quiet one: outline only
        ink, paper = paper, "transparent"
    pg = b.new_page(device_scale_factor=3)
    pg.set_content(f"""<style>body{{margin:0;background:transparent}}
      a{{display:inline-flex;align-items:center;gap:14px;box-sizing:border-box;height:68px;padding:0 22px 0 18px;border-radius:14px;background:{paper};color:{ink};
         border:1.5px solid {'#0a0a0a' if light else '#fff'};font:650 19px/1.2 "Segoe UI Variable Display","Segoe UI";letter-spacing:-.01em;white-space:nowrap}}
      small{{display:block;font:400 13px/1.35 "Segoe UI Variable Text","Segoe UI";letter-spacing:0;opacity:.72}}
      svg{{width:38px;height:38px}} .go{{width:24px;height:24px;margin-left:10px;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}}</style>
      <a>{MARK if name == 'download' else ''}<span>{title}<small>{sub}</small></span><svg class="go" viewBox="0 0 24 24">{ARROWS[name]}</svg></a>""")
    pg.locator("a").screenshot(path=str(OUT / f"{name}-{theme}.png"), omit_background=True)
    pg.close()


QUESTION = "Give me three tips to remember new words in a foreign language."
# The answer Orbit gave in media/screenshots/chat.webp.
ANSWER = """Here are three practical tips to help you remember new words in a foreign language:

1. Learn words in context. Instead of memorizing isolated terms, write down full sentences or phrases. This helps your brain understand how the word is actually used in conversation.

2. Use spaced repetition. Review new vocabulary at increasing intervals (such as one day later, three days later, and then a week later). Apps like Anki can automate this process to move words into your long-term memory.

3. Connect words to images or your native language. Create a mental picture of the object or action, or find a funny connection between the new sound and a word you already know."""


def chat(b, theme):
    ctx = b.new_context(viewport={"width": 830, "height": 570}, device_scale_factor=2, color_scheme=theme, bypass_csp=True)
    ctx.add_init_script("""window.ipc = { postMessage(m) { const { ch, a, id } = JSON.parse(m);
      if (ch === 'chat-info') setTimeout(() => window.__resolve(id, { provider: 'Google Gemini', model: 'gemini-flash-lite-latest' }));
      if (ch === 'chat-send') window.__sent = a[0]; } };\n""" + STUB.split("\n", 1)[1])
    pg = ctx.new_page()
    pg.goto((ROOT / "src/ui/chat/chat.html").as_uri())
    pg.fill("#input", QUESTION)
    pg.click("#send")
    pg.evaluate("t => { __emit('chat-delta', { id: __sent, text: t }); __emit('chat-done', { id: __sent, text: t }); }", ANSWER)
    pg.evaluate("document.activeElement.blur()")
    pg.wait_for_timeout(600)
    pg.evaluate("document.getElementById('log').scrollTop = 0")
    pg.screenshot(path=str(OUT / f"chat-{theme}.png"))
    ctx.close()


def icons(b):
    pg = b.new_context(bypass_csp=True).new_page()
    pg.add_init_script(STUB)
    pg.goto((ROOT / "src/ui/radial-menu/menu.html").as_uri())
    for name, path in pg.evaluate("ICONS").items():
        (OUT / f"icon-{name}.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#4d82ea" '
                                              f'stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{path}</svg>\n', encoding="utf-8", newline="\n")
    pg.close()


def main():
    with sync_playwright() as p:
        b = p.chromium.launch(channel="msedge")
        for theme in ("light", "dark"):
            button(b, "download", "Download for Windows", "Free, for Windows 10 and 11", theme)
            button(b, "website", "Visit the website", "See every feature in action", theme)
            chat(b, theme)
        icons(b)
        film(b)
        b.close()


if __name__ == "__main__":
    main()
