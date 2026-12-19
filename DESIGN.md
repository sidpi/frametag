# Title Changer — Design System

## 1. Visual Theme & Atmosphere

A dark studio instrument: deep ink canvas, two Liquid Glass panels, and one warm accent that only appears when something needs attention. The film is the subject; the chrome stays quiet. Glass is used to separate layers (a file panel and an editing panel floating over a soft two-tone backdrop), never as decoration stacked on decoration.

Mood: calm, precise, tactile. No gradients on text, no purple, no glow stacks.

## 2. Color Palette & Roles

| Token | Hex | Role |
|---|---|---|
| Ink | `#06090D` | App canvas background |
| Text | `#E9EFF6` | Primary text, values, headings |
| Muted | `#8B98A8` | Labels, secondary text, hints |
| Accent | `#FFB25E` | Missing dependency warning, attention only |
| Good | `#5EE6B8` | Success notices, ready state |
| Bad | `#FF7B6E` | Errors and failed operations |
| Line | `#1C252F` | Hairline dividers inside panels |
| Backdrop teal | `#0C3742` at 55% | Large soft backdrop shape, top-left |
| Backdrop amber | `#3B2410` at 50% | Large soft backdrop shape, bottom-right |
| Backdrop slate | `#12303A` at 35% | Small backdrop shape, top-right |

Rules: one accent per state; color carries meaning, never decoration. The warm accent is reserved — it does not appear on buttons or headings.

## 3. Typography

System UI sans throughout.

| Role | Size | Weight | Color |
|---|---|---|---|
| App title | 22 px | Bold | Text |
| Subtitle | 13 px | Regular | Muted |
| Section title | 14 px | Semibold | Text |
| Field label | 12 px | Regular | Muted |
| Body / value | 13 px | Regular | Text |
| Hint | 12 px | Regular | Muted |
| Notice | 13 px | Regular | Muted / Good / Bad |

Sentence case everywhere. No tracked-out uppercase labels, no gradient text, no more than two type sizes in one row.

## 4. Components

- **Glass panel** — `GlassSurface` behind content: 24 px radius, strength 0.42 (file panel) and 0.32 (metadata panel). Content sits on top with 22 px padding.
- **Text fields** — Glassloom `GlassTextField`, full width of their column, 6 px label gap. The path field accepts a pasted path and stays alongside the picker.
- **File picker** — "Choose file…" opens the native file panel (`GlassFileImporter`, any extension); choosing a file fills the path field and reads metadata.
- **Primary action** — "Save changes", prominent glass button, disabled until a file is loaded.
- **Secondary action** — "Read metadata", standard glass button.
- **Dependency action** — "Get FFmpeg", shown only next to the missing-dependency chip.
- **Status chip** — full pill, 12 px text: "FFmpeg ready" (Good on `#10251F`) or "FFmpeg missing" (Accent on `#2A1B12`).
- **Notice line** — one sentence, animated in on change, never a dialog.
- **Progress bar** — full width directly below the Save changes row inside the Metadata panel: a 12 px label line ("Writing tags · 42%") above a `GlassProgressView` tinted `Accent`. Determinate with a percentage for FFmpeg download and FFmpeg remux; indeterminate while metadata is being read; hidden when idle.
- **Spec rows** — label left in Muted, value right in Text; hairline `Line` above the group.
- **Stream rows** — `kind · codec` left, detail right (resolution, sample rate).

## 5. Layout

- Window 960 × 600. Outer padding 28 px, gap 18 px between header, body and footer.
- The whole column sits in one vertical scroll container (`overflow_y_scroll`) so a shorter window never clips content. Both panels keep a 430 px minimum height.
- Body is two columns: File panel 384 px fixed, Metadata panel fills the rest, 18 px gap.
- Metadata form: two-column rows (Title | Artist, Album | Genre, Comment | Year); Genre and Year are 180 px.
- Footer: notice line only; the progress bar sits under Save changes so feedback stays next to the action.
- Empty state explains what to do in one message; no illustrations, no fake data.

## 6. Depth & Elevation

Two layers only: ink canvas with soft backdrop shapes, then glass panels above them. Status chips use flat tinted fills. No shadows on text, no stacked glass on glass.

## 7. Motion

- **Reveal** — probe results, the metadata form and each new notice fade in and rise 8 px: 420 ms, ease-out-quint, keyed to a sequence number so a new probe replays it.
- **Working** — glass progress bar under Save changes: indeterminate while reading metadata, determinate with a live percentage while writing tags (FFmpeg remux) or downloading FFmpeg. The bar clears when the operation finishes and the notice line takes its place.
- **Controls** — hover, press and recoil come from the Liquid Glass buttons and fields.
- Motion only confirms a state change; nothing loops in the background, and nothing moves without user action.

## 8. Do's and Don'ts

Do:
- Keep one clear primary action per panel.
- Say what happened and the next step in plain words.
- Keep values aligned right and labels left.
- Let whitespace carry hierarchy.

Don't:
- Don't use purple gradients, glow edges or floating blobs.
- Don't put cards inside cards or wrap a whole section in another rounded box.
- Don't use emoji as icons, tiny decorative badges or fake system labels.
- Don't write "seamless", "unleash", "Oops! Something went wrong".
- Don't hide the file's real facts behind placeholder numbers.

## 9. Copy

Buttons are verbs: "Choose file…", "Read metadata", "Save changes", "Get FFmpeg".
Empty state: "No file loaded — Enter the path to a video on the left, then choose Read metadata."
Path hint: "Paste a path or choose a file. Any format FFmpeg reads."
Errors: state the cause and the fix, e.g. "FFprobe is not available yet. Download FFmpeg to read metadata."
Success: one short sentence, no exclamation.
