# Custom themes

A custom theme is a TOML file in the configuration's `themes` folder (version 2 format). It
defines a look on its own — colours, panel material, a small motion budget and an interior
background — instead of patching a built-in style. Sizes and layout (title bar height, icon
spacing) stay as they are, so a theme never moves or resizes a fence. Fonts follow the system
and are not part of a theme.

## Using a theme

1. Four themes are built into the application and need no file on disk: `xuanjin-royal`
   (玄金·暗黑皇族金), `liuli-aurora` (琉璃·极光玻璃), `moxuan-cinnabar` (墨玄·水墨朱砂) and
   `shuyin-dawn` (曙银·拂晓银白). They are always available in the 自定义主题 gallery, in a
   fresh install or with no `themes` folder at all. A `themes` folder written by an older
   version that contains an unmodified copy of a shipped theme has that copy removed on start
   (an edited copy is kept, and is then your own theme).
2. Your own themes are TOML files in the `themes` folder next to `config.json`
   (`%APPDATA%\PecoFence\themes`; the portable edition uses `config\themes` next to the
   program): Settings › 常规 › 自定义主题 › 打开主题文件夹 opens the folder and creates it if it
   does not exist. Each `.toml` file is one theme; its file name (without `.toml`) is the value
   stored in `customTheme`, while `[meta].name` is the name the picker shows. A file with the
   same name as a built-in theme replaces that entry (it shadows the built-in one).
3. Choose a theme in the 自定义主题 gallery. A click on the Fluent or Liquid Glass tile goes
   back to that built-in style.

The fences change as soon as the chosen file is saved, so you can keep the file open in an
editor and try values. When the file cannot be read or has a mistake, the fences keep the
built-in style, and Settings shows what is wrong (the log has the same line).

From a terminal: `pecofence-cli settings set customTheme xuanjin-royal --string`, and
`pecofence-cli settings set customTheme null` to go back to the built-in style.

## The file

The file has five sections. Every key is optional except `[meta].version` (must be `2`) and
`[meta].id`.

```toml
[meta]
version = 2
id = "my-theme"
name = "My theme"
scheme = "dark"          # dark | light — the theme follows its own scheme, not Windows'
description = "..."

[colors]
base = "#101216"
surface = "#15171C"
surface_elevated = "#1C1F26"
surface_hover = "#242833"
border = "rgba(198, 160, 82, 0.16)"
border_active = "rgba(212, 175, 96, 0.40)"
accent = "#C6A052"
accent_bright = "#E8C87A"
accent_glow = "rgba(198, 160, 82, 0.18)"
text_primary = "#F0EADC"
text_secondary = "#B3AC9C"
text_disabled = "#7A756A"
icon_stroke = "#C6A052"
selection = "rgba(198, 160, 82, 0.22)"

[material]
panel_gradient_top = "#1B1D22"
panel_gradient_bottom = "#111216"
grain_opacity = 0.03       # 0 – 0.05
top_highlight = "rgba(255, 246, 220, 0.05)"
shadow = "rgba(0, 0, 0, 0.50)"
corner_radius_px = 14      # clamped to 8 – 20
blur_px = 12               # clamped to 0 – 32
decor = true               # optional: icon tiles, edge glow, focus rim, grain

[motion]
enabled = true
breath_ms = 5200           # 0 or at least 4000 (below that is disabled)
shimmer_ms = 700           # 0 or 300 – 900
drift_s = 0                # 0 or at least 30
max_alpha = 0.18           # clamped to 0 – 0.3
respect_reduced_motion = true

[background]
kind = "none"              # none | drift | aurora | ink | snow (drift and snow are drawn; the others keep the plate flat)
layer1 = "rgba(198, 160, 82, 0.10)"
layer2 = "rgba(120, 160, 220, 0.08)"
flake_count = 44           # snow only: 0–360, default 30 (irregular crystal flakes across near/mid/far; near + mid + far seed a few more than this number)
fall_speed = 1.0           # snow only: 0.2–3.0 multiplier on the fall pace (default 1.0)
```

- **Snow** (`kind = "snow"`, with `decor = true`): pre-drawn irregular ice crystals of many
  sizes (uneven arm lengths, bent branches, missing twigs and varied buds) fall from the top of
  the plate to the bottom in three parallax layers; only snowflakes are drawn (no dust, bokeh or
  sparkle stars). `layer1` colours the bright near/mid crystals and `layer2` the smaller, dimmer
  far crystals. A snow theme runs on the **Liquid Glass** recipe: the GPU refracts the real
  wallpaper at the 16 DIP bezel while the flat face stays clear, so the desktop shows through
  the plate. `panel_gradient_top/bottom` are applied at only 30 % of their alpha as a faint icy
  tint, and the snow backdrop's sheen passes are kept faint as well; each icon tile becomes a
  clear static glass lens (soft rim, inner edge shadow, diagonal sheen and top specular
  highlight, same footprint as the ordinary tile, no animation). The fall uses
  `[motion].drift_s` as its clock, so `drift_s = 36` at `fall_speed = 1.0` carries a near flake
  down the plate about twice per cycle. With motion off or reduced motion the flakes rest as a
  still arrangement.

- **Colours** accept `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(r,g,b)` and `rgba(r,g,b,a)`.
  Omitted colour keys take the default of the theme's scheme (dark or light).
- **Scheme**: `dark` (default) or `light`. The theme's tokens are authored for its scheme, so
  they are drawn with that colour mode whatever Windows is set to. `--light` / `--dark` on the
  command line still force a mode for testing.
- **Material**: the panel is painted as a top-to-bottom gradient (`panel_gradient_top` to
  `panel_gradient_bottom`) with a 1 px top inner highlight and an accent hairline under it.
  `decor = true` turns on the richer pass built from the same tokens: per-icon tiles, an
  interior wash (only for `kind = "drift"`), falling snow (only for `kind = "snow"`), grain,
  an edge inner glow that breathes with the fence's focus, and a rim that lights up in the
  accent while the fence is active.
- **Motion**: both `enabled` and `respect_reduced_motion` (against Windows' animation setting)
  must allow it. A breath or drift period below its floor is turned off rather than sped up.
- **Errors and tolerance**: an unknown key or section is ignored with a log warning, a value of
  the wrong type falls back to its default with a warning, and an out-of-range number is
  clamped or turned off with a warning. A file that is not valid TOML, has no `version = 2`, or
  has no `id` is rejected outright and the built-in style stays in use. A UTF-8 byte order mark
  is tolerated.

## Notes

- A custom theme defines a Fluent look, except `kind = "snow"` themes, which run on the Liquid
  Glass material (clear refracted wallpaper); the built-in Liquid Glass style stays available
  through the 主题风格 tiles.
- Per-fence options (opacity, tint, title colour) apply on top of the theme as they do on the
  built-in styles.
- `scripts/check-theme-colours.py` and `scripts/check-theme-contrast.py` guard the render code
  and the shipped themes (contrast, saturation, lightness, grain and motion limits).
