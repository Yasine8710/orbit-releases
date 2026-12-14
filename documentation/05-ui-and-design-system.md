# 5. UI and design system

The visual language is Orbit's own and does not change: a quiet glass instrument at the cursor. One droplet orbits a dial to pick an action; a glass card answers. Blue in light, strictly black and white in dark. The authoritative sources are `DESIGN.md` and `PRODUCT.md` in the Orbit repo at `2b5060d`; this chapter records what the Rust build must carry over.

## 5.1 Tokens

| Token | Light | Dark |
|---|---|---|
| accent | `#2a62d0` | `#ffffff` |
| ink | `#12151c` | `#f5f5f5` |
| ink-2 (secondary text) | `rgba(18,21,28,0.68)` | `rgba(245,245,245,0.68)` |
| danger | `#c42b20` | `#ff7b72` |
| on-accent | `#ffffff` | `#0a0a0a` |
| ground | `#f2f4fa` | `#101010` |
| glass | pearl, `rgba(255,255,255,0.92)` to `rgba(240,244,254,0.86)` | smoke, `rgba(48,48,48,0.88)` to `rgba(22,22,22,0.86)` |
| control edge | `rgba(14,24,56,0.45)` | `rgba(255,255,255,0.38)` |

Tokens live in `data/design/tokens.json`, are generated from Orbit's `DESIGN.md` frontmatter, and are the single source for the Rust constants. No hard-coded colors in UI code.

| Type role | Size, weight | Notes |
|---|---|---|
| title | 24 px, 650, line 1.2, tracking -0.02em | |
| dial label | 15 px, 600 | |
| body | 15 px, 400, line 1.55 | |
| ui | 14 px, 400 | |
| control | 13 px, 600 | |
| caption | 12 px, 400 | |
| keycap | 11 px, 600 | |

Font stack: Segoe UI Variable Text, Segoe UI Variable, Segoe UI, system sans. Radii: keycap 6, input 9, row pill 11, group 14, card 22, round 999. Spacing: 4, 8, 12, 16, 24.

## 5.2 Rendering requirements

- Per-pixel alpha with rounded corners and soft shadow on every overlay.
- Pearl glass in light, smoke glass in dark. Follow Windows theme live; allow System, Light, Dark.
- The tray glyph switches between white and black with the taskbar theme.
- High DPI: crisp at 100 to 300 percent, correct per monitor, including the region picker across mixed-DPI displays.
- Motion: the ring's droplet, card appearance, bracket glide and flash keep Orbit's durations and easing. Respect the Windows "reduce animations" setting.
- Never steal focus. Overlays are click-through except where Orbit already accepts clicks (card buttons, tutorial, region picker).

## 5.3 Per-window spec

Each window gets a reference capture from Orbit 0.0.18, stored in `data/reference/` (from the screenshots already in the Orbit repo under `media/`), and a row in the parity checklist.

| Window | Must match |
|---|---|
| Ring | 10 entries on a dial, droplet position, labels, digits, follows pointer, Esc cancels |
| Stack | Vertical list beside the pointer, same row pills and number keycaps |
| Result card | Fixed size, streamed text, Show full answer, Follow up and Copy with shortcuts on the buttons, error and notice states |
| Paste box | Same field, same buttons |
| Settings | Six tabs, same controls and order, same copy; every control in [02](02-feature-parity-spec.md) section 2.4 |
| Chat | Centered on the active screen, composer, Stop, New chat, Copy under answers, attachments |
| Speech chip and mic chip | Level meter, follows pointer, sits above the pointer so it does not cover the card |
| Tutorial | 27 steps, light and dark, pointer-guided |
| Pointer brackets | Four corner brackets, flash timing |
| Region picker | One overlay per display, drag rectangle, Esc or right click cancels |
| Agent chip | Plan approval, confirm, working animation |

## 5.4 Right to left and mixed text

- Arabic interface mirrors layout: order of controls, alignment, icon direction.
- Answer text is laid out per paragraph with its own base direction (first strong character), so an Arabic translation reads right to left inside a left to right card.
- Selection, caret and copy must follow visual and logical order correctly.
- Text shaping must handle Arabic joining; this is why ADR-004 makes it a must-have and not a nice-to-have.

## 5.5 Interface strings

All user-visible strings live in `data/i18n/<lang>.json` with the same keys as Orbit's `i18n.ts`. A test checks that every key exists in all five languages and that no string is hard-coded in UI code. A string change in Orbit after 0.0.18 is ported by hand and recorded in `knowledge/`.
