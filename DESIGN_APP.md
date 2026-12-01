# Design brief

## Idea

A reading room, not a store. Warm paper, one blue accent, cloth-bound covers, and a reader that
gets out of the way.

The app should feel adjacent to Google Play Books without imitating its chrome: same typographic
seriousness, less commerce.

## Audience and posture

- One reader, their own shelf, often offline.
- Long sessions in the evening; night paper and line height matter.
- No gamification, no streaks, no recommendations carousel.
- Copy is quiet and specific. No praise, no exclamation marks.

## Palette

Authored in OKLCH so the warm neutrals stay related across light and dark.

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| bg | `oklch(.965 .013 84)` | `oklch(.185 .008 70)` | window |
| sidebar | `oklch(.938 .017 82)` | `oklch(.215 .010 70)` | navigation |
| card | `oklch(.995 .005 90)` | `oklch(.245 .012 70)` | sheets, fields |
| text | `oklch(.24 .016 65)` | `oklch(.94 .008 80)` | primary |
| muted | `oklch(.50 .022 70)` | `oklch(.71 .015 75)` | secondary |
| accent | `oklch(.55 .19 258)` | `oklch(.78 .11 250)` | actions, focus |
| gold | `oklch(.72 .12 80)` | `oklch(.79 .12 82)` | progress, overlines |
| danger | `oklch(.52 .17 25)` | `oklch(.70 .17 25)` | removal |

Reader papers:

- **Sepia** `oklch(.94 .035 85)` background, `oklch(.31 .03 62)` ink. Default.
- **Paper** near-white, slightly warm.
- **Night** `oklch(.18 .006 70)`, ink `oklch(.88 .01 80)`.

Cloth covers cycle six saturated, low-lightness colours with cream ink. Mustard uses dark ink.

## Type

- **UI:** Inter, 12–15 pt, weights 400/500/600.
- **Display:** Literata 26–34 pt, weight 500. "Library", "Settings", book titles in detail.
- **Reading:** Literata, 14–30 pt (default 20), line height 1.5–1.9 (default 1.7), 660 pt measure.
- **Overlines:** 10.5 pt, 600, 0.9 pt tracking, used sparingly for section labels.
- **Covers:** Literata generated typography when no image exists.

Latin text only is a known gap. Font fallback handles other scripts through the system.

## Layout

```
┌────────────┬──────────────────────────────────────────────┐
│The Last    │  Library                    [search] [import]│
│Reader      │                                              │
│            ├──────────────────────────────────────────────┤
│ All books  │  ┌────────────── continue reading ──────────┐ │
│ Reading    │  │ cover   title                           │ │
│ Finished   │  │         author      progress   [resume] │ │
│ Downloaded │  └─────────────────────────────────────────┘ │
│            │  [All] [Reading] [Finished] [Downloaded]     │
│ Sources    │  ┌────┐ ┌────┐ ┌────┐ ┌────┐                 │
│ Google     │  │book│ │book│ │book│ │book│                 │
│  sync      │  └────┘ └────┘ └────┘ └────┘                 │
│  search    │                                              │
│            │                                              │
│ Settings   │                                              │
└────────────┴──────────────────────────────────────────────┘
```

- Sidebar 236 pt. Content gutters 32 pt. Cards 152×228, adaptive columns with 26 pt gaps.
- Reader: 58 pt top bar plus a 28 pt macOS traffic-light band, 660 pt max column, 50 pt footer
  with progress and light readout.
- Contents is in-flow: a 300 pt panel pushes the column; it never covers prose. Notes is also
  in-flow, 310 pt on the right. Opening one closes the other.
- Selection floats a quiet toolbar above the text: four colour dots, Note, Define. It waits for
  the pointer to release.
- Detail: 820 pt sheet over a 38% scrim; cover 204×306.
- Settings: 760 pt cards, generous 24 pt padding.
- Sources: four sections (Cloud accounts, Servers and storage, Catalogs, This computer), 760 pt
  cards, then the shared OAuth port. Browsing replaces the cards with a breadcrumb and 58 pt file
  rows; folders show first.

## Interaction

- Hover lifts with a 5% ink wash; press scales to 0.98.
- Cover, card, chip and button are focusable with labels. Modals trap focus and dismiss on
  outside click or Escape.
- Reader keys: `←`/`→` change chapter; `↑`/`↓` dim and brighten (⌘ for 1%); `⌘D` defines the
  selection; Escape closes overlays then returns to the shelf. PageUp/PageDown scroll.
- Global: `⌘F` focuses search, `⌘O` imports a file, `⇧⌘O` imports an unzipped folder, Escape
  unwinds one layer.
- Toasts sit bottom-right for 3.6 s; they never stack.

## Motion

Rune springs for presence. No page transitions in the reader, no parallax, no confetti. A finished
book earns one quiet toast: "Finished. Nicely read."

## States

- **Empty:** medallion, "A quiet shelf, for now.", three actions, DRM note.
- **Loading:** one small gold dot and a verb. Never a skeleton that shifts layout.
- **Errors:** inline banner for search, toast for actions, full page only when the library cannot
  open, with the path and a retry.
- **DRM:** gold badge, one sentence, link to Play Books.
- **Server:** URL field accepts an EPUB or an HTML page; one clear paragraph explains the result.
- **Sources:** a cloud folder lists folders and EPUBs only; a press imports one book and leaves the
  browser open. Errors sit inline with a retry; the credential copy stays quiet.
- **Brightness:** an app-level dim overlay, 0–100. Footer reads `Light 80%`; at 0 the overlay is
  5% short of black and ↑ still restores it.

## Full screen

Settings has a switch, memory persisted. When on, opening a book requests full screen and the
traffic-light band collapses; closing restores window chrome. Default off.
