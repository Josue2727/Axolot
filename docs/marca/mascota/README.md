# Mascot drawings

The flat drawings that Axolot's mascot and icon are traced from. They are the sources: the app
and the brand use the vectors that [`../vectorizar`](../vectorizar) makes from them.

| File | What | Becomes |
| --- | --- | --- |
| `mascot-clean.png` | The whole axolotl: cap, gills, controller, tail | `#cuerpo` in `crates/chiaki-ui/assets/mascota/ajolote.svg` |
| `head-cap.png` | The head with the propeller cap | `#cabeza-gorro` |
| `head-bare.png` | The head without the cap | `#cabeza` |
| `icon.png` | The head and the controller, outlined | `docs/marca/logo.svg`, `axolot-1024.png`, the `.ico` files and `crates/chiaki-ui/assets/logo.png` |

## How they were made

They were generated with a Gemini image model (through Google's Antigravity CLI) from the briefs
in this folder, then cleaned up and traced to vectors by `vectorizar`, which also maps their
colors to the roles the app recolors for each theme. The briefs follow
[kill-ai-slop](https://github.com/yetone/kill-ai-slop): flat colors, no glow, no glossy 3D, no
generic kawaii face, an asymmetric pose with a moment in it, and a silhouette that reads at
32 px.

- [`brief-round-1.md`](brief-round-1.md): four concepts with different drawing approaches.
  Concept 2 (retro flat) became the mascot and concept 4 (bold outline) the icon.
- [`brief-round-2.md`](brief-round-2.md): concept 2 cleaned up (no collar, no shorts) and its
  two heads.

To change the mascot, edit or replace these PNGs (same white background, same colors) and run
`python -I docs/marca/todo.py`, or `vectorizar` alone (see its README).
