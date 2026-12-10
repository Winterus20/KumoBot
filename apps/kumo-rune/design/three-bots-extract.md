# Three-bots extract (from mockups/ui-refresh-2026-12-09/three-bots/README.md)

> Extracted 2026-12-09 by foundation before the mockups deletion (plan 11, §3 step 1).
> Source: `mockups/ui-refresh-2026-12-09/three-bots/README.md` (static HTML prototype, not bound to product code).
> This file transfers the layout mapping only; the static mockup assets (HTML/CSS/JS/PNG) are not copied.

## Screen

- `screen-chat.png` — 1440x900 Edge headless screenshot (produced in the source folder)

## Layout mapping: where each region came from

| Region | Source layout | KumoBot counterpart |
| :--- | :--- | :--- |
| Left icon rail (56px) | OpenBot page rail | Chat / Providers / Usage (ring) / Approvals / Plugins / Panels / Settings |
| Sidebar (280px) | MausBot sidebar + DESIGN.md §6 | New-chat pill, search, "Bots" and "Tools" department headings, per-bot thread list (Main badge + /btw side chat) |
| Single-row chat header | MausBot header + GrokBot floating pill | Bot pill, thread tabs, model pill, right-panel button |
| Messages | MausBot "Worked for..." + GrokBot card (not bubble-less) | Assistant card containing a folded work row and a ✓ summary list |
| Approval card inside the conversation | GrokBot approval card | Allow once / Always allow / Deny; command text inside the card |
| Right panel, conditional + tabbed | OpenBot side-panel tabs + GrokBot computer panel | Work / Files / Browser tabs, live terminal preview, activity rows, usage ring |
| Queue above composer | OpenBot FIFO QueuePanel | "Queued 1" row, edit/cancel |
| Composer pill | GrokBot pill composer + MausBot Ask/Auto | + attach, Ask/Auto segment, dictation, send button |

## Numbered annotation balloons

1. OpenBot page rail
2. MausBot 280px sidebar
3. Single-row chat header
4. Conditional right panel (tabs + computer)
5. In-conversation approval card
6. Composer and queue

## Interaction (visual only in the mockup)

- Rail buttons change the active state (visual only).
- The top-right monitor button opens/closes the right panel (conditional-panel evidence).
- Bot/thread/tab rows change the selected state.

## Sources

- OpenBot: https://github.com/nightly-labs/openbot/pull/2254 (Synara layout, page rail)
- GrokBot: brain/research/ui-2026-12-09/grokbot.md and https://screenrove.com/grok/flows
- MausBot: https://github.com/milind-soni/OpenMausBot/blob/main/DESIGN.md , https://docs.openmausbot.com/docs/getting-started/quick-tour
- KumoBot current tabs: apps/kumo-ui/src/lib/navTab.ts (chat, providers, usage, approvals, plugins, panels, settings)

## Note for the Rune design line

Pattern language only; no code, assets, or branding are carried into `apps/kumo-rune` from the mockup.
