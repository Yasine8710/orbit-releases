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
W, H = 1280, 400
RING_SCALE = 1.2
RING_X, RING_Y = 1000, 200  # centre of the ring

STUB = "window.ipc = { postMessage() {} };\n" + (ROOT / "src/ui/bridge.js").read_text(encoding="utf-8")

PAGE = f"""<!doctype html><html><head><meta charset="utf-8"><style>
  html, body {{ margin: 0; width: {W}px; height: {H}px; overflow: hidden; background: #2a62d0; color: #fff; }}
  h1 {{ position: absolute; left: 72px; top: 62px; margin: 0; font: 700 196px/1 "Segoe UI Variable Display", "Segoe UI", sans-serif;
       letter-spacing: -0.045em; }}
  h1 span {{ display: inline-block; padding: 0 20px 18px 14px; background: #fff; color: #2a62d0; }}
  p {{ position: absolute; left: 72px; top: 300px; margin: 0; font: 400 30px/1.3 "Segoe UI Variable Display", "Segoe UI", sans-serif; }}
  #ring {{ position: absolute; left: {RING_X - 160}px; top: {RING_Y - 160}px; width: 320px; height: 364px; border: 0;
          transform: scale({RING_SCALE}); transform-origin: 160px 160px; }}
  .cursor {{ position: absolute; left: {RING_X + 2}px; top: {RING_Y + 24}px; width: 22px; }}
</style></head><body>
  <h1><span>Orbit</span></h1>
  <p>Your AI, on any text you select in Windows.</p>
  <iframe id="ring" src="{(ROOT / 'src/ui/radial-menu/menu.html').as_uri()}"></iframe>
  <svg class="cursor" viewBox="0 0 22 34"><path d="M1 1v27l6.5-6 4.4 10.2 4.6-2-4.4-10H21z" fill="#111" stroke="#fff" stroke-width="1.8" stroke-linejoin="round"/></svg>
</body></html>"""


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
            ring = pg.frame_locator("#ring").locator("#stage")  # waits for the frame
            ring.wait_for()
            frame = next(f for f in pg.frames if f.url.endswith("menu.html"))
            state = {"actions": [{"id": i, "label": l} for i, l in ACTIONS], "index": SELECTED, "reveal": True}
            frame.evaluate("s => window.__emit('menu-state', s)", state)
            frame.add_style_tag(content="#hint { display: none }")  # too small to read at README width
            pg.wait_for_timeout(1500)  # let the open animation settle
            assert frame.evaluate("document.getElementById('clabel').textContent") == ACTIONS[SELECTED][1]
            OUT.parent.mkdir(parents=True, exist_ok=True)
            pg.screenshot(path=str(OUT))
            b.close()
    finally:
        page_file.unlink(missing_ok=True)
    print("ok", OUT.relative_to(ROOT), OUT.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
