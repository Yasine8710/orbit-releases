"""Builds media/readme/banner.png: the README top banner.

The ring is the app's own src/ui/radial-menu/menu.html, driven through the real src/ui/bridge.js,
so it always matches what Orbit shows. Needs Python Playwright and Microsoft Edge.
Usage (from the repo root): python scripts/readme_banner.py
"""
import json, pathlib
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "media" / "readme" / "banner.png"
# Default ring order, as in media/screenshots/step-ring.webp.
ACTIONS = [("translate", "Translate"), ("rewrite", "Rewrite"), ("simplify", "Simplify"), ("explain", "Explain"),
           ("fix", "Fix"), ("examples", "Examples"), ("synonyms", "Synonyms"), ("summarize", "Summarize")]
SELECTED = 0
W, H = 1280, 480
RING_SCALE = 1.12

STUB = "window.ipc = { postMessage() {} };\n" + (ROOT / "src/ui/bridge.js").read_text(encoding="utf-8")

PAGE = f"""<!doctype html><html><head><meta charset="utf-8"><style>
  html, body {{ margin: 0; width: {W}px; height: {H}px; overflow: hidden; }}
  .frame {{ position: absolute; inset: 0; overflow: hidden; background: radial-gradient(120% 140% at 70% 50%, #F3F6FC 0%, #E6ECF7 60%, #DCE4F3 100%);
         font-family: "Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif; color: #12151c; border-radius: 28px; }}
  .brand {{ position: absolute; left: 76px; top: 104px; width: 470px; }}
  .brand img {{ width: 92px; height: 92px; display: block; filter: drop-shadow(0 10px 18px rgba(12, 22, 52, 0.22)); }}
  h1 {{ margin: 22px 0 0; font-size: 72px; font-weight: 700; letter-spacing: -0.03em; line-height: 1; }}
  .tag {{ margin: 16px 0 0; font-size: 27px; font-weight: 600; letter-spacing: -0.01em; line-height: 1.25; }}
  .sub {{ margin: 12px 0 0; font: 400 19px/1.45 "Segoe UI Variable Text", "Segoe UI", sans-serif; color: rgba(18, 21, 28, 0.62); }}
  .doc {{ position: absolute; left: 610px; top: 46px; width: 640px; height: 400px; border-radius: 22px; background: #F8F9F4;
         box-shadow: 0 0 0 1px rgba(14, 24, 56, 0.08), 0 30px 60px -24px rgba(12, 22, 52, 0.35); overflow: hidden; }}
  .doc .k {{ margin: 38px 0 0 48px; font: 700 12px/1 "Segoe UI", sans-serif; letter-spacing: 0.12em; color: #2a62d0; }}
  .doc h2 {{ width: 360px; margin: 12px 48px 0; font-size: 30px; line-height: 1.15; font-weight: 700; letter-spacing: -0.015em; }}
  .doc .by {{ margin: 10px 48px 0; font: 400 13px/1 "Segoe UI", sans-serif; color: rgba(18, 21, 28, 0.5); }}
  .doc p {{ width: 316px; margin: 22px 48px 0; font: 400 22px/1.62 "Segoe UI Variable Text", "Segoe UI", sans-serif; color: #1f2328; }}
  .sel {{ background: rgb(197, 209, 235); }}
  #ring {{ position: absolute; width: 320px; height: 364px; border: 0; background: transparent;
          transform: scale({RING_SCALE}); transform-origin: 160px 160px; }}
  .cursor {{ position: absolute; width: 22px; z-index: 5; }}
</style></head><body><div class="frame">
  <div class="brand">
    <img src="{(ROOT / 'media/icon.png').as_uri()}" alt="">
    <h1>Orbit</h1>
    <p class="tag">An AI helper that lives at your cursor.</p>
    <p class="sub">Select text in any Windows app, press Ctrl+Alt+Space,<br>and pick what to do with it.</p>
  </div>
  <div class="doc">
    <div class="k">TECH · 3 MIN READ</div>
    <h2>Your next laptop will run AI on its own</h2>
    <div class="by">By the Tech Desk · Updated today</div>
    <p>Chip designers are adding dedicated AI engines to everyday laptops. <span class="sel">These chips run language models on the device, so answers arrive faster.</span></p>
  </div>
  <iframe id="ring" src="{(ROOT / 'src/ui/radial-menu/menu.html').as_uri()}"></iframe>
  <svg class="cursor" viewBox="0 0 22 34"><path d="M1 1v27l6.5-6 4.4 10.2 4.6-2-4.4-10H21z" fill="#111" stroke="#fff" stroke-width="1.8" stroke-linejoin="round"/></svg>
</div></body></html>"""


def main():
    page_file = OUT.with_suffix(".build.html")
    page_file.write_text(PAGE, encoding="utf-8")
    try:
        with sync_playwright() as p:
            b = p.chromium.launch(channel="msedge")
            ctx = b.new_context(viewport={"width": W, "height": H}, device_scale_factor=2, color_scheme="light", bypass_csp=True)
            ctx.add_init_script(STUB)
            pg = ctx.new_page()
            pg.goto(page_file.as_uri())
            # The ring opens centred on the pointer, beside the selected text.
            pg.evaluate("""() => {
              const x = 1088, y = 262;
              Object.assign(document.getElementById('ring').style, { left: (x - 160) + 'px', top: (y - 160) + 'px' });
              Object.assign(document.querySelector('.cursor').style, { left: (x + 2) + 'px', top: (y + 22) + 'px' });
            }""")
            ring = pg.frame_locator("#ring").locator("#stage")  # waits for the frame
            ring.wait_for()
            frame = next(f for f in pg.frames if f.url.endswith("menu.html"))
            state = {"actions": [{"id": i, "label": l} for i, l in ACTIONS], "index": SELECTED, "reveal": True}
            frame.evaluate("s => window.__emit('menu-state', s)", state)
            pg.wait_for_timeout(1500)  # let the open animation settle
            assert frame.evaluate("document.getElementById('clabel').textContent") == ACTIONS[SELECTED][1]
            OUT.parent.mkdir(parents=True, exist_ok=True)
            pg.screenshot(path=str(OUT), omit_background=True)
            b.close()
    finally:
        page_file.unlink(missing_ok=True)
    print("ok", OUT.relative_to(ROOT), OUT.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
