# Theming

This page explains how to write your own theme for Seek, and how a theme combines with the appearance settings.

Seek ships five themes: Deck (dark, warm graphite with an amber accent, the default), Sleeve (light), Midnight (true black), Ocean, and Classic, the colours Seek used before the redesign. A theme is a TOML file that sets up to 14 colour tokens. The desktop app and the terminal app draw with the same colour tokens.

The ids of Deck and Sleeve stay `dark` and `light`, so settings written by older versions keep working.

## Where theme files go

On macOS, put theme files in:

```
~/Library/Application Support/org.soulseek-rs.Seek/themes/
```

Every file ending in `.toml` in that folder is loaded. The file name, lowercased and without `.toml`, is the theme's id: `Forest.toml` becomes `forest`. The id is what `settings.toml` stores, and what the theme picker uses to tell themes apart.

A file named after a built-in theme (`dark.toml`, `light.toml`, `midnight.toml`, `ocean.toml` or `classic.toml`) replaces that built-in.

## The colour tokens

Colours are written as `"#rrggbb"`. Upper and lower case both work.

| Token | Where it shows up |
|---|---|
| `background` | Behind the main content: search results, transfers, chat. |
| `chrome` | The strips around the content: the top bar, the deck along the bottom, and list panes such as the conversations in Chat. |
| `surface` | Raised areas on the background: inputs, cards, menus, dialogs. |
| `surface_hover` | A surface or row under the mouse pointer. |
| `border` | Lines between panes and around inputs. |
| `text` | Body text. |
| `text_muted` | Secondary text: sizes, timestamps, placeholders, hints. |
| `accent` | Primary buttons, the active tab, download progress and speed, lossless results. |
| `accent_text` | Text drawn on top of `accent`. |
| `upload` | Upload progress and speed, so they read apart from downloads. |
| `success` | Finished transfers, online buddies. |
| `warning` | Queued or stalled transfers, away status. |
| `danger` | Failed transfers, errors, and the outline of a destructive button under the pointer. |
| `selection` | Selected text, and selected rows in the terminal app. The desktop app marks selected rows with a faint wash of `accent` instead. |

Theme files written before the redesign used `sidebar` for `chrome`. Seek still reads `sidebar`. A theme without `extends` that leaves out `upload` gets one made from its accent with the red, green and blue values rotated, so uploads still look different from downloads.

## Building on another theme with `extends`

A theme file doesn't have to set every colour token. Any colour token it leaves out comes from the built-in theme named in `extends`. Without `extends`, missing colour tokens come from Dark.

This file changes only the accent of Light:

```toml
name = "Light Orange"
extends = "light"

[colors]
accent = "#e8590c"
```

`extends` can only name a built-in theme: `dark`, `light`, `midnight`, `ocean` or `classic`.

## A complete example

This theme sets all 14 colour tokens, so it doesn't depend on any other theme. Save it as `forest.toml` in the themes folder.

```toml
name = "Forest"

[colors]
background = "#1b2420"
chrome = "#151c19"
surface = "#232e29"
surface_hover = "#2b3832"
border = "#0f1412"
text = "#dce5df"
text_muted = "#8fa198"
accent = "#4caf7a"
accent_text = "#000000"
upload = "#6fa8dc"
success = "#5fbf6a"
warning = "#e0b040"
danger = "#e05a4f"
selection = "#2b3832"
```

## When a theme file has a mistake

A theme with a bad colour, an unknown colour token name, or an `extends` that names a theme that doesn't exist is skipped. Seek reports the error with the file's path, and the other themes still load. Colour token names are checked strictly so that a typo such as `backgroud` is reported instead of quietly falling back to the parent's colour.

## How the appearance settings combine with a theme

The `[appearance]` section of `settings.toml` holds the theme choice and the settings that apply on top of any theme. `[appearance.terminal]` holds the ones only the terminal app uses:

```toml
[appearance]
theme = "forest"
accent = "#d6336c"
contrast = "high"
corners = "square"
font = "system"
density = "roomy"
font_scale = 1.1
reduce_motion = true

[appearance.terminal]
colors = "256"
borders = "boxes"
glyphs = "ascii"
```

- **`theme`** is a theme id. If no theme has that id, Seek uses Dark.
- **`accent`** replaces the theme's `accent` colour. Seek then sets `accent_text` to black or white, whichever reads better on the new accent, so you don't have to pick a matching text colour. Leave it out to keep the theme's own accent.
- **`contrast`** is `soft`, `standard` (the default) or `high`. `soft` moves the chrome, surfaces, borders and selection closer to the background. `high` moves them further apart, moves body text toward pure white or black, and moves muted text toward body text.
- **`corners`** is `square` (2 px), `soft` (6 px, the default) or `round` (10 px). It sets the corner radius in the desktop app.
- **`font`** is `bundled` (the default), `system`, or `{ custom = "NAME" }` with the name of a font installed on your computer. `bundled` uses IBM Plex Sans, and IBM Plex Sans Condensed in tables so more columns fit. Both come with Seek under the SIL Open Font License; the licence is in `crates/slsk-gui/assets/fonts/OFL.txt`. The terminal app uses the terminal's font.
- **`density`** is `compact`, `cozy` (the default) or `roomy`. It sets the spacing in the desktop app:

  | Density | Spacing unit | Row height | Gap |
  |---|---|---|---|
  | compact | 4 px | 28 px | 6 px |
  | cozy | 6 px | 34 px | 10 px |
  | roomy | 8 px | 42 px | 14 px |

  The desktop app also multiplies the row height by `font_scale`, so rows keep room for larger text. The terminal app adds one blank line between rows at `roomy` and none otherwise.
- **`font_scale`** multiplies text size in the desktop app, from `0.75` to `1.5`. Values outside that range are clamped. The terminal decides its own font size, so the terminal app ignores this setting.
- **`reduce_motion`** turns off animations and transitions in the desktop app. When it's `false`, the desktop app follows the "Reduce motion" setting in the Accessibility section of macOS System Settings. The terminal app has no animations, so the setting changes nothing there.

The terminal settings:

- **`colors`** is `auto` (the default), `truecolor`, `256` or `terminal`. With `auto`, the terminal app draws in 24-bit colour when the `COLORTERM` environment variable is `truecolor` or `24bit`, and otherwise uses the nearest colour from the standard 256-colour palette for each colour token. `terminal` uses only the 16 colours of your terminal's own scheme and keeps its background, so Seek matches the rest of your terminal.
- **`borders`** is `rules` (the default), `boxes` or `none`. `rules` draws a line above the deck and under the search field, `boxes` draws a rounded frame around the section, and `none` draws no lines.
- **`glyphs`** is `unicode` (the default) or `ascii`. Use `ascii` when your font lacks the block characters the speed traces and progress bars are drawn with.

Every built-in theme passes the WCAG AA contrast check at every `contrast` level: 4.5:1 for text and 3:1 for marks such as the accent on the background. The test `every_builtin_theme_meets_aa_contrast` enforces it.

## Editing a theme while Seek runs

Both apps watch the themes folder. When you save, add or delete a `.toml` file there, Seek reloads the themes and redraws with the new colours. You don't need to restart. The desktop app's `--demo` mode loads the themes once and doesn't watch the folder.

`settings.toml` isn't watched. Changes made in the Settings section of either app apply at once. Seek reads the file only at start and writes all of it whenever a setting changes, so quit Seek before you edit it by hand.
