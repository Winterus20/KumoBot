# Chat Workspace Override

> Overrides `MASTER.md` for the primary chat surface.

## Intent
OpenBot / Grok Bot–like personal-agent shell: floating window slabs, airy conversation column, Liquid Glass only on controls.

## Layout
- Window inset: `8px` (`p-2`); sidebar↔main gap: `4px` (`gap-1`)
- Sidebar slab ~280px, plain panel (not GlassCard)
- Main slab fills remaining width; chat thread `max-w-3xl` centered
- Composer floats above the bottom edge with `24–32px` inset; one `GlassActionButton` (Send)

## Density
Use Master density 3 tokens (`--space-md` 24px body padding, `--space-lg` 32px section gaps). Prefer whitespace over nested chrome.

## Color
Keep cool trust blue primary (`#2563EB` / sky). Do **not** force Master orange CTA on chat Send — glass tinted sky matches Liquid Glass + OpenBot cool chrome.
