# MagpieRS Design Tokens

> 自动生成：`magpie-rs design-tokens --assets internal/gui/assets --markdown rust/DESIGN_TOKENS.md`。
> 事实源：上游 `internal/gui/assets/`（只读；Go 原版 1:1 视觉事实源）。

## 1. 资产总览

| 类别 | 数量 |
|---|---:|
| 全部文件 | 533 |
| CSS 样式表 | 12 |
| JS/MJS/CJS 脚本 | 267 |
| SVG 图标 | 216 |
| 其他（PNG/字体/HTML/媒体/JSON） | 38 |

## 2. 深浅主题色板

浅色取自默认 `:root`，深色取自 `@media (prefers-color-scheme: dark)` 与 `:root[data-theme="dark"]`。
`data-theme="light"` / `data-theme="dark"` 由 `theme.js` 写在 `<html>` 上；`data-colorblind="1"` 切换色盲友好配色。

| 变量 | Light | Dark |
|---|---|---|
| `--accent` | #4f46e5 | #a5b4fc |
| `--accent-fg` | #ffffff | #14142a |
| `--accent-soft` | #eeedfd | #2b2c47 |
| `--amber` | #b45309 | #f2b544 |
| `--amber-soft` | #fbf0df | #3f3220 |
| `--bg` | #f4f4f6 | #1a1a1e |
| `--c1` | #2563eb | #60a5fa |
| `--c2` | #d97706 | #fbbf24 |
| `--c3` | #059669 | #34d399 |
| `--c4` | #db2777 | #f472b6 |
| `--c5` | #0891b2 | #22d3ee |
| `--c6` | #7c3aed | #a78bfa |
| `--c7` | #64748b | #94a3b8 |
| `--card` | #ffffff | #232327 |
| `--card-2` | #f9f9fb | #1f1f23 |
| `--code` | ui-monospace, "SF Mono", Menlo, Consolas, monospace | —（继承浅色） |
| `--confirm-fg` | #fff | #14142a |
| `--confirm-fill` | var(--red) | —（继承浅色） |
| `--ctl-fg` | #63636b | #a1a1aa |
| `--drift` | #ce2c31 | #ff9592 |
| `--drift-soft` | #feebec | #3b1219 |
| `--ease` | cubic-bezier(.2, .8, .2, 1) | —（继承浅色） |
| `--ease-out` | cubic-bezier(.23, 1, .32, 1) | —（继承浅色） |
| `--faint` | #6e6e76 | #90909a |
| `--fg` | #1c1c21 | #ededf1 |
| `--fg-2` | #4b4b53 | #b9b9c1 |
| `--find-gap` | 10px | —（继承浅色） |
| `--font` | -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", system-ui, sans-serif | —（继承浅色） |
| `--grab` | grab | —（继承浅色） |
| `--grabbing` | grabbing | —（继承浅色） |
| `--green` | #189a58 | #6fd99b |
| `--green-soft` | #e4f6ec | #1e3a2b |
| `--k-chat` | var(--c1) | —（继承浅色） |
| `--k-files` | var(--c3) | —（继承浅色） |
| `--k-free` | rgba(128, 128, 128, .12) | —（继承浅色） |
| `--k-memory` | var(--c4) | —（继承浅色） |
| `--k-results` | #ea580c | #fdba74 |
| `--k-skills` | var(--c7) | —（继承浅色） |
| `--k-system` | var(--c6) | —（继承浅色） |
| `--k-tools` | var(--c2) | —（继承浅色） |
| `--k-upstream` | rgba(128, 128, 128, .45) | —（继承浅色） |
| `--line` | #e3e3e8 | #333339 |
| `--line-2` | #ececf0 | #2c2c32 |
| `--line-clip` | clip visible | —（继承浅色） |
| `--logo-invert` | 0 | 1 |
| `--mark` | var(--fg) | —（继承浅色） |
| `--morph-ease` | cubic-bezier(.77, 0, .175, 1) | —（继承浅色） |
| `--morph-t` | .32s | —（继承浅色） |
| `--muted` | #68686f | #9c9ca6 |
| `--nm-io` | cubic-bezier(.77, 0, .175, 1) | —（继承浅色） |
| `--nm-out` | cubic-bezier(.23, 1, .32, 1) | —（继承浅色） |
| `--pill` | #f1f1f4 | #2d2d33 |
| `--pill-hover` | #e9e9ee | #36363d |
| `--pop-bg` | rgba(255, 255, 255, .94) | rgba(38, 38, 43, .96) |
| `--px2` | round(2px, var(--dpx, 1px)) | —（继承浅色） |
| `--px3` | round(3px, var(--dpx, 1px)) | —（继承浅色） |
| `--px4` | round(4px, var(--dpx, 1px)) | —（继承浅色） |
| `--px5` | round(5px, var(--dpx, 1px)) | —（继承浅色） |
| `--px6` | round(6px, var(--dpx, 1px)) | —（继承浅色） |
| `--red` | #c13232 | #f28b82 |
| `--red-soft` | #fbe9e9 | #45272a |
| `--ring-act` | var(--line) | —（继承浅色） |
| `--ring-off` | 1px | —（继承浅色） |
| `--ring-room` | calc(var(--ring-w) + var(--ring-off)) | —（继承浅色） |
| `--ring-w` | 2px | —（继承浅色） |
| `--seg-edge` | 0 1px 2px rgba(0, 0, 0, .14), 0 0 0 .5px rgba(0, 0, 0, .08) | inset 0 .5px 0 rgba(255, 255, 255, .08), 0 1px 2px rgba(0, 0, 0, .3) |
| `--seg-thumb` | var(--card) | rgba(255, 255, 255, .15) |
| `--seg-track` | #e6e6eb | rgba(255, 255, 255, .035) |
| `--sel` | #ecebfb | #33345a |
| `--shadow` | 0 16px 44px rgba(20, 22, 30, .16), 0 2px 8px rgba(20, 22, 30, .06), 0 0 0 .5px rgba(20, 22, 30, .1) | 0 16px 44px rgba(0, 0, 0, .55), 0 2px 8px rgba(0, 0, 0, .3), 0 0 0 .5px rgba(255, 255, 255, .1) |
| `--tk-c` | #6e6e76 | #90909a |
| `--tk-f` | #1d4ed8 | #93c5fd |
| `--tk-k` | #7c3aed | #c4b5fd |
| `--tk-n` | #b45309 | #f2b544 |
| `--tk-o` | #a21caf | #f0abfc |
| `--tk-s` | #1a7f45 | #98d8a4 |
| `--tk-v` | #0e7490 | #67e8f9 |
| `--x-mark` | （见下方 data-URI 变量） | —（继承浅色） |

### data-URI 变量（完整值）

- `--x-mark`（Light）:

```text
url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'%3E%3Cpath d='M2 2l6 6M8 2l-6 6' stroke='%23000' stroke-width='2.4' stroke-linecap='round'/%3E%3C/svg%3E")
```

## 3. 字体

| 变量 | 值 |
|---|---|
| `--code` | ui-monospace, "SF Mono", Menlo, Consolas, monospace |
| `--font` | -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", system-ui, sans-serif |

> macOS 上 `system-ui`/`-apple-system` 解析为 SF Pro Text，中文回落到系统 PingFang SC；MagpieRS 不打包字体文件。

## 4. 圆角（`border-radius`）

去重 46 个值。

```text
50% ×135 · 7px ×95 · 6px ×84 · 8px ×82 · 10px ×62 · 5px ×61 · 4px ×41 · 999px ×36 · 12px ×34 · 3px ×30 · 11px ×29 · 0 ×28 · 2px ×26 · 14px ×21 · 9px ×20 · 1px ×12 · inherit ×9 · 0 0 13px 13px ×4 · 13px ×4 · 99px ×4 · 2.5px ×3 · 28px ×3 · 0 0 11px 11px ×2 · 1.5px ×2 · 27px ×2 · 0 0 2px 0 ×1 · 0 0 7px 7px ×1 · 0 0 9px 9px ×1 · 0 11px 11px 0 ×1 · 0 6px 6px 0 ×1 · 1.5px 1.5px 0 0 ×1 · 11px 0 0 11px ×1 · 11px 11px 0 0 ×1 · 14px 14px 0 0 ×1 · 2px 0 0 0 ×1 · 2px 2px 0 0 ×1 · 2px 2px 1px 1px ×1 · 3px 3px 0 0 ×1 · 4px 4px 0 0 ×1 · 4px 4px 1px 1px ×1 · 50% !important ×1 · 5px 5px 0 0 ×1 · 6px 0 0 6px ×1 · 6px 6px 0 0 ×1 · 70% ×1 · var(--om-radius) !important ×1
```

## 5. 阴影（`box-shadow`）

去重 135 个值。

```text
none ×36 · inset 0 0 0 1px var(--line) ×28 · 0 0 0 3px color-mix(in srgb, var(--accent) 22%, transparent) ×16 · var(--card-edge) ×11 · var(--seg-edge) ×10 · var(--shadow) ×10 · 0 0 0 1px var(--line) ×9 · 0 6px 18px rgba(20, 22, 30, .12), 0 0 0 1px var(--line) ×9 · 0 1px 0 var(--line-2) ×8 · 0 1px 0 transparent ×7 · inset 0 0 0 1px var(--line-2) ×7 · 0 0 0 2px var(--card) ×5 · inset 0 0 0 1px var(--accent) ×4 · 0 0 0 3px color-mix(in srgb, var(--accent) 30%, transparent) ×3 · 0 0 0 3px var(--accent-soft) ×3 · inset 0 0 0 1.5px var(--faint) ×3 · inset 0 0 0 1.5px var(--fg) ×3 · inset 0 0 0 1px var(--om-sel-line) ×3 · inset 0 0 0 1px var(--pill-line), var(--pill-shadow) ×3 · inset 0 1px 0 var(--line-2) ×3 · 0 -1px 0 var(--line-2) ×2 · 0 0 0 .5px rgba(0, 0, 0, .18), 0 1px 3px rgba(0, 0, 0, .22) ×2 · 0 0 0 .5px rgba(0, 0, 0, .18), 0 1px 3px rgba(0, 0, 0, .22), 0 0 0 3px var(--accent-soft) ×2 · 0 0 0 1.5px var(--muted) ×2 · 0 0 0 1px var(--line), 0 24px 60px rgba(0, 0, 0, .32), 0 2px 8px rgba(0, 0, 0, .12) ×2 · 0 0 0 2px var(--card), 0 0 0 4px var(--accent) ×2 · 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent) ×2 · 0 0 0 3px color-mix(in srgb, var(--accent) 28%, transparent) ×2 · 0 0 0 3px var(--card-2), 0 0 0 4px var(--fg) ×2 · 0 12px 32px rgba(0, 0, 0, .18) ×2 · 0 1px 1px rgba(0, 0, 0, .04) ×2 · 0 4px 14px rgba(20, 22, 30, .07) ×2 · 0 8px 22px rgba(20, 22, 30, .14), 0 0 0 1px var(--line) ×2 · inset 0 0 0 1.5px var(--k) ×2 · inset 0 0 0 1px color-mix(in srgb, currentColor 30%, transparent), 0 6px 20px rgba(0, 0, 0, .28) ×2 · inset 0 0 0 1px color-mix(in srgb, var(--drift) 38%, transparent) ×2 · inset 0 0 0 1px color-mix(in srgb, var(--fg) 14%, transparent) ×2 · inset 0 0 0 1px rgba(255, 255, 255, .08) ×2 · inset 0 0 0 1px var(--green) ×2 · var(--xq-shadow) ×2 · -.5px -.5px 0 color-mix(in srgb, var(--fg) 10%, transparent) ×1 · -1px 0 0 var(--line), 0 -1px 0 var(--line) ×1 · -1px 0 0 var(--line-2), 0 -1px 0 var(--line-2) ×1 · .5px .5px 0 color-mix(in srgb, var(--fg) 10%, transparent) ×1 · 0 0 0 .5px var(--line), 0 1px 3px rgba(0, 0, 0, .06) ×1 · 0 0 0 .5px var(--line-2) ×1 · 0 0 0 .5px var(--line-2), 0 1px 2px rgba(0, 0, 0, .04) ×1 · 0 0 0 .5px var(--line-2), 0 1px 2px rgba(0, 0, 0, .08) ×1 · 0 0 0 0 color-mix(in srgb, var(--ring, var(--accent)) 45%, transparent) ×1 · 0 0 0 0 var(--accent) ×1 · 0 0 0 0.5px var(--line), 0 1px 2px rgb(0 0 0 / 6%), 0 4px 12px -4px rgb(0 0 0 / 12%) ×1 · 0 0 0 1.5px color-mix(in srgb, var(--accent) 55%, transparent) ×1 · 0 0 0 1.5px var(--accent) ×1 · 0 0 0 1px color-mix(in srgb, var(--accent) 55%, transparent), 0 0 0 5px var(--card) ×1 · 0 0 0 1px color-mix(in srgb, var(--fg) 9%, transparent) ×1 · 0 0 0 1px var(--accent-soft) ×1 · 0 0 0 1px var(--line), 0 1px 2px rgba(0,0,0,.12) ×1 · 0 0 0 2px color-mix(in srgb, var(--accent) 35%, transparent) ×1 · 0 0 0 2px color-mix(in srgb, var(--accent) 40%, transparent) ×1 · 0 0 0 2px color-mix(in srgb, var(--accent) 45%, transparent) ×1 · 0 0 0 2px var(--accent) ×1 · 0 0 0 2px var(--accent-soft) ×1 · 0 0 0 2px var(--accent-soft), inset 0 0 0 1px var(--accent) ×1 · 0 0 0 2px var(--bg), 0 0 0 3.5px color-mix(in srgb, var(--sw) 78%, var(--fg)) ×1 · 0 0 0 2px var(--pop-bg), 0 0 0 3.5px var(--fg) ×1 · 0 0 0 3px color-mix(in srgb, var(--accent) 14%, transparent) ×1 · 0 0 0 3px color-mix(in srgb, var(--accent) 20%, transparent) ×1 · 0 0 0 3px color-mix(in srgb, var(--fg) 7%, transparent) ×1 · 0 0 0 3px var(--green-soft) ×1 · 0 0 0 4px color-mix(in srgb, var(--green) 22%, transparent), 0 0 14px color-mix(in srgb, var(--green) 60%, transparent) ×1 · 0 0 0 4px color-mix(in srgb, var(--red) 22%, transparent) ×1 · 0 0 0 4px var(--card-2) ×1 · 0 0 0 5px transparent ×1 · 0 0 0 6px var(--card), 0 0 0 7px var(--line), 0 8px 20px 4px rgba(20, 22, 30, .12) ×1 · 0 1px 1px rgba(0, 0, 0, .03) ×1 · 0 1px 1px rgba(0, 0, 0, .05) ×1 · 0 1px 2px rgba(0, 0, 0, .07) ×1 · 0 1px 2px rgba(0, 0, 0, .08) ×1 · 0 1px 2px rgba(0, 0, 0, .08), var(--card-edge) ×1 · 0 1px 2px rgba(0, 0, 0, .12), 0 0 0 .5px rgba(0, 0, 0, .06) ×1 · 0 1px 2px rgba(0, 0, 0, .25) ×1 · 0 1px 2px rgba(20, 22, 30, .04) ×1 · 0 24px 60px rgba(0, 0, 0, .32) ×1 · 0 2px 8px rgba(0, 0, 0, .18) ×1 · 0 4px 12px rgba(20, 22, 30, .14), 0 0 0 1px var(--line) ×1 · 0 4px 14px rgba(20, 22, 30, .12), 0 0 0 .5px var(--line-2) ×1 · 0 6px 18px -8px rgba(0, 0, 0, .18) ×1 · 1px 0 0 var(--line), 0 -1px 0 var(--line) ×1 · 1px 0 0 var(--line), 0 -1px 0 var(--line), inset 0 0 0 2px color-mix(in srgb, var(--accent) 45%, transparent) ×1 · 3px 0 0 var(--card) ×1 · inset 0 -1.5px 0 var(--k) ×1 · inset 0 -1px 0 var(--line-2) ×1 · inset 0 0 0 .5px color-mix(in srgb, #5865f2 35%, transparent) ×1 · inset 0 0 0 .5px color-mix(in srgb, var(--accent) 35%, transparent) ×1 · inset 0 0 0 .5px color-mix(in srgb, var(--fg) 22%, transparent) ×1 · inset 0 0 0 .5px color-mix(in srgb, white 20%, transparent), inset 0 1px .5px color-mix(in srgb, white 28%, transparent) ×1 · inset 0 0 0 1.2px var(--faint) ×1 · inset 0 0 0 1.5px color-mix(in srgb, var(--accent) 60%, transparent) ×1 · inset 0 0 0 1.5px rgba(255, 255, 255, .92) ×1 · inset 0 0 0 1.5px var(--line) ×1 · inset 0 0 0 1px color-mix(in srgb, currentColor 30%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--accent) 45%, var(--line)) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--amber) 45%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--fg) 10%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--fg) 9%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--k) 22%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--k) 24%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--k) 30%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--k) 48%, transparent) ×1 · inset 0 0 0 1px color-mix(in srgb, var(--red) 40%, transparent) ×1 · inset 0 0 0 1px rgba(0, 0, 0, .07) ×1 · inset 0 0 0 1px transparent ×1 · inset 0 0 0 1px var(--accent), 0 0 0 2px var(--accent-soft) ×1 · inset 0 0 0 1px var(--accent), 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent) ×1 · inset 0 0 0 1px var(--accent), 0 0 0 3px color-mix(in srgb, var(--accent) 30%, transparent) ×1 · inset 0 0 0 1px var(--accent), var(--pill-shadow) ×1 · inset 0 0 0 1px var(--faint) ×1 · inset 0 0 0 1px var(--fg) ×1 · inset 0 0 0 1px var(--line) !important ×1 · inset 0 0 0 1px var(--line), 0 0 0 .5px var(--line) ×1 · inset 0 0 0 1px var(--line), 0 0 0 0 color-mix(in srgb, var(--fg) 16%, transparent) ×1 · inset 0 0 0 1px var(--line), 0 0 0 7px transparent ×1 · inset 0 0 0 1px var(--line), 0 1px 3px rgba(0, 0, 0, .08) ×1 · inset 0 0 0 1px var(--line), inset 0 0 0 20px var(--pop-bg) ×1 · inset 0 0 0 1px var(--line-2), 0 1px 2px rgba(0, 0, 0, .06) ×1 · inset 0 0 0 1px var(--om-hover-line) ×1 · inset 0 0 0 1px var(--pill-line) ×1 · inset 0 0 0 1px var(--pill-line), inset 0 1px 0 color-mix(in srgb, var(--pill) 70%, transparent) ×1 · inset 0 0 0 1px var(--red) ×1 · inset 0 0 0 1px var(--ring-act) ×1 · inset 0 0 0 2px color-mix(in srgb, var(--accent) 30%, transparent) ×1 · inset 0 0 0 2px var(--accent) ×1 · inset 0 0 0 2px var(--accent-soft) ×1 · inset 1px 0 0 var(--line-2) ×1 · inset 44px 0 0 var(--card), inset 0 1px 0 var(--line-2) ×1
```

## 6. 字号（`font-size`）

去重 30 个值。

```text
12px ×385 · 11px ×270 · 11.5px ×257 · 12.5px ×138 · 10.5px ×110 · 13px ×70 · 14px ×21 · 10px ×18 · 15px ×17 · 9.5px ×13 · 16px ×9 · inherit ×9 · 9px ×7 · 13.5px ×6 · 22px ×5 · 17px ×4 · 18px ×2 · 28px ×2 · .9em ×1 · 1.1em ×1 · 16px !important ×1 · 19px ×1 · 20px ×1 · 32px ×1 · 38px ×1 · 40px ×1 · 52px ×1 · 8.5px ×1 · inherit !important ×1 · var(--om-size) ×1
```

## 7. 间距

### gap（去重 73 个）

```text
8px ×276 · 6px ×269 · 4px ×137 · 10px ×108 · 5px ×92 · 2px ×89 · 3px ×73 · 12px ×46 · 7px ×33 · 1px ×31 · 0 ×20 · 6px 8px ×18 · 9px ×15 · 14px ×13 · 4px 8px ×11 · 4px 10px ×8 · 2px 10px ×7 · 2px 6px ×7 · 4px 12px ×7 · 18px ×6 · 2px 12px ×6 · 2px 8px ×6 · 4px 6px ×6 · 6px 10px ×6 · 10px 14px ×4 · 11px ×4 · 22px ×4 · 28px ×4 · 4px 16px ×4 · 8px 10px ×4 · 10px 16px ×3 · 16px ×3 · 3px 12px ×3 · 4px 14px ×3 · 6px 12px ×3 · 6px 14px ×3 · 8px 12px ×3 · 0 10px ×2 · 2px 0 ×2 · 2px 14px ×2 · 3px 10px ×2 · 3px 6px ×2 · 44px ×2 · 6px 16px ×2 · 8px 14px ×2 · .35em ×1 · 0 2px ×1 · 1.5px ×1 · 10px 12px ×1 · 10px 20px ×1 · 12px 10px ×1 · 12px 28px ×1 · 1px 10px ×1 · 1px 12px ×1 · 1px 7px ×1 · 24px ×1 · 26px ×1 · 36px ×1 · 38px ×1 · 3px 14px ×1 · 3px 5px ×1 · 3px 7px ×1 · 4px 24px ×1 · 56px ×1 · 5px 6px ×1 · 5px 8px ×1 · 6px 18px ×1 · 8px 11px ×1 · 8px 6px ×1 · 8px 7px ×1 · 9px 14px ×1 · 9px 7px ×1 · calc(.7em - 5.8px) 7px ×1
```

### padding（去重 415 个）

```text
0 ×161 · 0 8px ×55 · 8px ×43 · 0 6px ×41 · 0 9px ×41 · 0 7px ×27 · 2px ×26 · 0 2px ×25 · 12px ×24 · 0 10px ×23 · 4px ×23 · 0 4px ×21 · 0 5px ×19 · 8px 10px ×19 · 10px ×18 · 0 12px ×16 · 6px ×16 · 7px ×13 · 14px ×12 · 6px 8px ×12 · 9px ×12 · 12px 14px ×11 · 1px ×10 · 10px 12px ×9 · 1px 6px ×9 · 2px 0 ×9 · 5px ×9 · 3px ×8 · 16px ×7 · 11px ×6 · 1px 4px ×6 · 4px 0 ×6 · 4px 8px ×6 · 8px 11px ×6 · calc(2px + var(--trim, 0px)) 7px ×6 · 0 11px ×5 · 20px ×5 · 2px 6px ×5 · 3px 6px ×5 · 4px 10px ×5 · 6px 10px ×5 · 6px 9px ×5 · 7px 9px ×5 · 0 8px 0 6px ×4 · 0 9px 0 6px ×4 · 0.5ex 0ex ×4 · 14px 16px ×4 · 14px 18px ×4 · 1px 5px ×4 · 1px 8px ×4 · 22px ×4 · 25px ×4 · 3px 10px ×4 · 3px 8px ×4 · 4px 9px ×4 · 7px 12px ×4 · 8px 10px 10px ×4 · 8px 12px ×4 · 9px 10px 9px 12px ×4 · 9px 12px ×4 · 0 11px 0 9px ×3 · 0 1px ×3 · 0 20px ×3 · 0 3px ×3 · 0 7px !important ×3 · 10px 0 ×3 · 10px 12px 12px ×3 · 12px 12px 12px 14px ×3 · 13px ×3 · 14px 16px 12px ×3 · 16px 18px ×3 · 18px ×3 · 1px 7px ×3 · 2px 2px 6px ×3 · 2px 4px ×3 · 2px 8px ×3 · 4px 2px ×3 · 4px 6px ×3 · 6px 0 ×3 · 9px 11px ×3 · calc(1px + var(--trim, 0px)) 6px ×3 · calc(2px / var(--zoom, 1)) ×3 · 0 0 2px 25px ×2 · 0 0 8px ×2 · 0 10px 0 14px ×2 · 0 10px 0 8px ×2 · 0 12px 12px ×2 · 0 14px 12px 54px ×2 · 0 2px 0 4px ×2 · 0 2px 6px ×2 · 0 4px 0 2px ×2 · 0 6px 0 8px ×2 · 0 6px 0 9px ×2 · 0 9px 0 8px ×2 · 0.35ex ×2 · 0.7ex ×2 · 1.5px ×2 · 10px 12px 10px 14px ×2 · 10px 12px 11px ×2 · 10px 12px 4px ×2 · 10px 14px 10px ×2 · 10px 4px 2px ×2 · 11px 0 ×2 · 12px 14px 11px ×2 · 12px 14px 8px ×2 · 14px 2px 6px ×2 · 18px 16px ×2 · 22px 12px ×2 · 24px ×2 · 2px 0 4px ×2 · 2px 7px ×2 · 30px ×2 · 3px 0 ×2 · 4px 0 2px ×2 · 4px 0 6px ×2 · 4px 7px ×2 · 5px 8px ×2 · 5px 8px 5px 11px ×2 · 6px 0 2px ×2 · 6px 12px ×2 · 7px 0 ×2 · 7px 10px ×2 · 7px 10px 7px 12px ×2 · 7px 10px 7px 14px ×2 · 7px 6px ×2 · 7px 8px ×2 · 7px 9px 6px ×2 · 8px 0 4px ×2 · 8px 10px 6px ×2 · 8px 12px 10px 49px ×2 · 8px 14px ×2 · 8px 4px 0 ×2 · 8px 6px ×2 · 9px 10px 11px ×2 · 9px 12px 10px ×2 · calc((var(--field-h, 29px) - 17px) / 2) ×2 · calc(3px + var(--trim, 0px)) 6px ×2 · 0 0 0 15px ×1 · 0 0 0 26px ×1 · 0 0 0 4px ×1 · 0 0 0 var(--ed-at, 86px) ×1 · 0 0 0.1em 0 ×1 · 0 0 10px ×1 · 0 0 6px ×1 · 0 10px 0 12px ×1 · 0 10px 0 28px ×1 · 0 10px 0 6px ×1 · 0 10px 0 7px ×1 · 0 10px 10px ×1 · 0 10px 7px 11px ×1 · 0 10px 9px ×1 · 0 12px 10px 44px ×1 · 0 12px 6px calc(30px + var(--fd-in, 0px) + var(--sub-depth, 0) * var(--sub-step)) ×1 · 0 12px 8px ×1 · 0 13px ×1 · 0 14px ×1 · 0 14px 10px 36px ×1 · 0 14px 14px ×1 · 0 14px 8px 36px ×1 · 0 16px 18px ×1 · 0 18px ×1 · 0 18px 0 14px ×1 · 0 1px 0 6px ×1 · 0 2px 0 0 ×1 · 0 2px 7px ×1 · 0 3px 0 5px ×1 · 0 3px 0 6px ×1 · 0 3px 0 7px ×1 · 0 4px 0 10px ×1 · 0 4px 0 9px ×1 · 0 4px 12px ×1 · 0 5px 0 10px ×1 · 0 5px 0 7px ×1 · 0 5px 0 8px ×1 · 0 6px 0 10px ×1 · 0 6px 0 12px ×1 · 0 6px 0 13px ×1 · 0 6px 0 2px ×1 · 0 6px 0 5px ×1 · 0 7px 0 9px ×1 · 0 8px 0 10px ×1 · 0 8px 6px ×1 · 0 8px 6px 14px ×1 · 0 9px 0 11px ×1 · 0 9px 0 7px ×1 · 0 max(4px, env(safe-area-inset-right)) env(safe-area-inset-bottom) max(4px, env(safe-area-inset-left)) ×1 · 0.03889em 0.03889em 0 0.03889em ×1 · 0.05em ×1 · 0.10em ×1 · 0.15em ×1 · 0.1em 0 0 0 ×1 · 0.1em 0.2em 0.2em 0.433em ×1 · 0.267em ×1 · 0.2em 0.2em 0.1em 0.6em ×1 · 0.2ex ×1 · 10px 0 18px ×1 · 10px 0 2px ×1 · 10px 0 8px ×1 · 10px 10px 10px 14px ×1 · 10px 10px 8px 11px ×1 · 10px 12px 2px 16px ×1 · 10px 12px 8px ×1 · 10px 14px 12px ×1 · 10px 14px 14px ×1 · 10px 14px 2px ×1 · 10px 14px 3px ×1 · 10px 14px 6px ×1 · 10px 2px ×1 · 10px 2px 2px ×1 · 10px 40px 10px 12px ×1 · 10px 6px 2px ×1 · 10px 8px ×1 · 10px 9px ×1 · 11px 10px 11px 12px ×1 · 11px 14px ×1 · 11px 15px 10px ×1 · 12px 0 ×1 · 12px 0 12px ×1 · 12px 12px 10px ×1 · 12px 12px 11px 13px ×1 · 12px 14px 10px ×1 · 12px 14px 14px ×1 · 12px 16px 12px ×1 · 12px 8px 10px ×1 · 12px 8px 8px ×1 · 13px 14px ×1 · 13px 16px 14px ×1 · 14px 0 ×1 · 14px 0 4px ×1 · 14px 10px 4px ×1 · 14px 12px ×1 · 14px 12px 18px ×1 · 14px 16px 11px 0 ×1 · 14px 16px 6px ×1 · 14px 18px 12px ×1 · 14px 18px 18px ×1 · 14px 2px ×1 · 14px 6px 8px ×1 · 14px 8px 4px ×1 · 15px ×1 · 16px 0 ×1 · 16px 12px ×1 · 16px 18px 12px ×1 · 16px 18px 14px ×1 · 16px 20px 14px ×1 · 16px 24px 24px ×1 · 18px 0 ×1 · 18px 0 10px ×1 · 18px 12px ×1 · 18px 4px ×1 · 1px 0 1px 6px ×1 · 1px 3px ×1 · 21px ×1 · 22px 0 ×1 · 22px 2px ×1 · 22px 8px 6px ×1 · 26px 12px ×1 · 26px 24px ×1 · 28px ×1 · 2px !important ×1 · 2px 0 2px 25px ×1 · 2px 0 6px ×1 · 2px 10px ×1 · 2px 12px 11px 38px ×1 · 2px 12px 12px 46px ×1 · 2px 12px 4px 33px ×1 · 2px 3px 2px 6px ×1 · 2px 4px 0 ×1 · 2px 4px 2px 8px ×1 · 2px 4px 4px ×1 · 2px 7px 2px 3px ×1 · 2px 8px 4px ×1 · 2px 8px 6px ×1 · 2px 9px ×1 · 34px ×1 · 34px 20px 30px ×1 · 36px 12px ×1 · 36px 20px ×1 · 39px ×1 · 3pt ×1 · 3px 2px ×1 · 3px 3px 6px ×1 · 3px 4px ×1 · 3px 7px ×1 · 3px 9px ×1 · 40px 0 ×1 · 42px ×1 · 44px 16px ×1 · 46px ×1 · 48px 16px ×1 · 49px ×1 · 4px 0 0 ×1 · 4px 0 8px ×1 · 4px 12px 0 ×1 · 4px 12px 4px 8px ×1 · 4px 14px 12px ×1 · 4px 14px 14px 50px ×1 · 4px 16px 14px 40px ×1 · 4px 16px 14px 48px ×1 · 4px 16px 14px 50px ×1 · 4px 2px 0 ×1 · 4px 2px 2px ×1 · 4px 4px 2px ×1 · 4px 6px 2px 2px ×1 · 4px 6px 4px 10px ×1 · 4px 6px 4px 11px ×1 · 4px 6px 4px 4px ×1 · 4px 6px 6px ×1 · 4px 6px 8px ×1 · 4px 8px 10px 26px ×1 · 5px 0 5px 12px ×1 · 5px 10px ×1 · 5px 10px 5px 11px ×1 · 5px 2px 3px ×1 · 5px 7px ×1 · 5px 7px 5px 8px ×1 · 5px 8px 6px ×1 · 5px 8px 7px 14px ×1 · 5px 9px ×1 · 5px 9px 5px 11px ×1 · 6.5px 2.5px ×1 · 6px 0 2px 25px ×1 · 6px 0 4px ×1 · 6px 10px 6px 12px ×1 · 6px 11px ×1 · 6px 11px 8px ×1 · 6px 12px 9px 33px ×1 · 6px 2px 4px ×1 · 6px 4px ×1 · 6px 5px ×1 · 6px 8px 0 ×1 · 6px 8px 5px ×1 · 6px 8px 6px 10px ×1 · 6px 8px 6px 11px ×1 · 6px 8px 7px ×1 · 6px 9px 7px ×1 · 7px 11px ×1 · 7px 12px 7px 14px ×1 · 7px 12px 8px ×1 · 7px 2px 0 ×1 · 7px 8px 7px 11px ×1 · 7px 8px 7px 14px ×1 · 7px 8px 7px 9px ×1 · 8.5px ×1 · 8px 0 ×1 · 8px 10px 2px ×1 · 8px 10px 4px ×1 · 8px 10px 7px ×1 · 8px 10px 8px ×1 · 8px 10px 8px 11px ×1 · 8px 10px 8px 12px ×1 · 8px 10px 9px ×1 · 8px 11px 2px ×1 · 8px 11px 8px 26px ×1 · 8px 11px 9px ×1 · 8px 12px 2px 49px ×1 · 8px 12px 4px ×1 · 8px 12px 8px 14px ×1 · 8px 12px 8px 49px ×1 · 8px 18px ×1 · 8px 2px 8px 6px ×1 · 8px 8px 6px ×1 · 8px 8px 7px ×1 · 8px 8px 8px ×1 · 8px 8px 8px 12px ×1 · 96px ×1 · 9px 0 12px 30px ×1 · 9px 11px 0 ×1 · 9px 11px 9px 13px ×1 · 9px 12px 0 ×1 · 9px 12px 9px 14px ×1 · 9px 13px ×1 · 9px 14px ×1 · 9px 16px 9px 12px ×1 · 9px 8px ×1 · calc(.7em - 8.5px) ×1 · calc(10px + var(--lib-chev-room)) ×1 · calc(10px + var(--safe, 0px)) ×1 · calc(11px + var(--fd-in)) ×1 · calc(11px + var(--sub-in, 0) * var(--sub-step)) ×1 · calc(12px + var(--fd-in, 0px) + var(--sub-depth, 0) * var(--sub-step)) ×1 · calc(146px / var(--zoom, 1)) ×1 · calc(14px + var(--fd-in)) ×1 · calc(14px + var(--lib-indent)) ×1 · calc(14px + var(--sub-in, 0) * var(--sub-step)) ×1 · calc(1px + var(--trim, 0px)) 7px ×1 · calc(20.8px + var(--more, 0px)) ×1 · calc(29px + var(--fd-in)) ×1 · calc(2px / var(--zoom, 1)) 0 0 calc(96px / var(--zoom, 1)) ×1 · calc(32px + var(--fd-in)) ×1 · calc(34px + var(--fd-in, 0px)) ×1 · calc(3px + var(--trim, 0px)) 7px ×1 · calc(6px + env(safe-area-inset-top)) max(12px, env(safe-area-inset-right)) 4px max(12px, env(safe-area-inset-left)) ×1 · calc(8px + var(--sub-step)) ×1 · calc(8px + var(--trim, 0px)) 10px ×1 · calc(96px / var(--zoom, 1)) ×1 · calc(var(--pm-pl, 0px) + 2px) ×1 · calc(var(--pm-pr, 0px) + 2px) ×1 · max(0px, calc(max(16px, calc(50% - 600px)) - var(--bar, 0px))) ×1 · max(16px, calc(50% - 600px)) ×1 · max(16px, var(--grip-h)) 24px 24px ×1 · max(28px, var(--grip-h)) 24px ×1 · max(8px, env(safe-area-inset-top)) max(8px, env(safe-area-inset-right)) max(8px, env(safe-area-inset-bottom)) max(8px, env(safe-area-inset-left)) ×1 · var(--lib-acts, 0px) ×1 · var(--msheet-pad) 24px ×1 · var(--pm-pl, 0px) ×1 · var(--pm-pr, 0px) ×1 · var(--ring-room) ×1 · var(--ring-room) max(0px, calc(12px - var(--bar, 0px))) 4px 12px ×1 · var(--ring-room) max(0px, calc(16px - var(--bar, 0px))) 8px 16px ×1 · var(--ring-room) max(0px, calc(var(--view-right) - var(--bar, 0px))) 12px var(--view-left) ×1 · var(--side-w) ×1 · var(--tabbar) ×1 · var(--trim) ×1 · var(--who-top) ×1
```

### margin（去重 283 个）

```text
0 ×280 · auto ×137 · 4px ×96 · 6px ×80 · 8px ×66 · 2px ×56 · 10px ×41 · 3px ×36 · 12px ×29 · 5px ×28 · -4px ×25 · 1px ×25 · 0 0 10px ×16 · -6px ×14 · 7px ×12 · 9px ×12 · -7px ×10 · -2px ×9 · -5.5px ×9 · 0 0 12px ×9 · -1px ×8 · 14px ×8 · -3px ×7 · 0 0 6px ×7 · -8px ×6 · 0 -6px ×6 · 0 0 9px ×6 · 16px ×6 · 0 0 8px ×5 · 0 2px ×5 · 14px 0 6px ×5 · 2px 0 0 ×5 · 4px 0 6px ×5 · -12px ×4 · 0 !important ×4 · 2px 0 10px ×4 · 37px ×4 · -2px 0 8px ×3 · -5px ×3 · .3em ×3 · 0 -2px ×3 · 0 -2px 0 -3px ×3 · 0 -2px 0 3px ×3 · 0 auto ×3 · 10px 0 0 ×3 · 18px 2px ×3 · 20px ×3 · 3px 0 0 ×3 · 4px 0 ×3 · 4px 0 0 2px ×3 · 6px 0 ×3 · 6px 0 2px ×3 · 8px 0 0 ×3 · 8px 0 2px ×3 · var(--find-gap) ×3 · -1.5px ×2 · -10px ×2 · -1px 0 -1px -6px ×2 · -2px 0 -2px auto ×2 · -2px 0 0 ×2 · -3px 0 ×2 · -4px 0 0 ×2 · -5.5px 0 0 -5.5px ×2 · -9px ×2 · 0 0 0 auto ×2 · 0 0 4px ×2 · 0 12px ×2 · 0 12px 12px ×2 · 0 12px 8px ×2 · 0 2px 7px ×2 · 0 6px ×2 · 0 6px 0 0 ×2 · 0 6px 0 4px ×2 · 10px 0 2px ×2 · 12px 0 ×2 · 1px 0 0 ×2 · 2px 0 ×2 · 4px 0 2px ×2 · 6px 0 0 ×2 · 6px 0 10px ×2 · 7px -12px -7px -14px ×2 · 8px 11px 0 ×2 · var(--lib-indent) ×2 · -.5px ×1 · -.7px ×1 · -0.2em ×1 · -1.5px 0 ×1 · -100% ×1 · -10px 12px 0 ×1 · -11px ×1 · -15px ×1 · -15px 0 0 -15px ×1 · -1px -4px ×1 · -1px 0 ×1 · -1px 0 4px ×1 · -2.2px ×1 · -200% ×1 · -20px ×1 · -22px 2px ×1 · -27px 0 0 -41px ×1 · -2px -2px -2px -2px ×1 · -2px -4px -2px auto ×1 · -2px -4px 0 0 ×1 · -2px -5px -2px -3px ×1 · -2px -5px -2px -4px ×1 · -2px -5px -2px 0 ×1 · -2px -7px -2px -2px ×1 · -2px -7px -2px 0 ×1 · -2px 0 ×1 · -2px 0 -2px -10px ×1 · -2px 0 -4px -7px ×1 · -2px 0 0 -2px ×1 · -3.5px 0 0 -3.5px ×1 · -31px ×1 · -3px -7px -3px 0 ×1 · -3px 0 -3px 6px ×1 · -3px 0 0 -4px ×1 · -4.5px 0 0 -4.5px ×1 · -4.75px ×1 · -45px ×1 · -4px -2px ×1 · -4px -3px ×1 · -4px -6px -4px -2px ×1 · -4px -6px -4px auto ×1 · -4px 0 ×1 · -4px 0 -12px ×1 · -4px 0 -4px auto ×1 · -4px 0 0 -4px ×1 · -4px 0 10px ×1 · -4px 12px 10px ×1 · -6px -8px -6px 0 ×1 · -6px 12px 0 ×1 · .4em ×1 · 0 -1.3px ×1 · 0 -14px ×1 · 0 -14px -10px ×1 · 0 -3px 0 1px ×1 · 0 -4px ×1 · 0 -4px 0 -2px ×1 · 0 -5px ×1 · 0 -8px ×1 · 0 -9px 0 -22px ×1 · 0 .5px ×1 · 0 0 -10px ×1 · 0 0 0 -4px ×1 · 0 0 0 -5px ×1 · 0 0 0 4px ×1 · 0 0 0 5px ×1 · 0 0 0 8px ×1 · 0 0 18px ×1 · 0 0 1px 7px ×1 · 0 0 20px ×1 · 0 0 5px ×1 · 0 0 var(--find-gap) ×1 · 0 12px 10px ×1 · 0 12px 8px 52px ×1 · 0 14% ×1 · 0 1px 2px ×1 · 0 1px 2px 1px ×1 · 0 2px 0 4px ×1 · 0 2px 10px ×1 · 0 2px 12px ×1 · 0 2px 5px ×1 · 0 2px 8px ×1 · 0 3px 0 2px ×1 · 0 4px ×1 · 0 4px 0 -2px ×1 · 0 5px 1px 0 ×1 · 0 6px 1px 0 ×1 · 0 6px 6px 32px ×1 · 0 7px ×1 · 0 8px ×1 · 0 8px 0 -34px ×1 · 0 8px 0 auto ×1 · 0 8px 6px ×1 · 0.03889em ×1 · 0.3em ×1 · 10px -14px -12px ×1 · 10px 0 ×1 · 10px 0 4px ×1 · 10px 0 8px ×1 · 10px 2px 0 ×1 · 12px 0 0 ×1 · 12px 0 14px ×1 · 12px 0 4px ×1 · 12px 12px 6px ×1 · 12px 2px 5px ×1 · 14px 0 0 ×1 · 15px ×1 · 16px 0 ×1 · 16px 0 6px ×1 · 18px ×1 · 18px 0 6px ×1 · 18px auto 0 ×1 · 1px 0 ×1 · 1px 0 -2px -6px ×1 · 1px 0 2px -7px ×1 · 1px 0 6px ×1 · 20px 0 0 ×1 · 22px ×1 · 24px ×1 · 24px 4px ×1 · 27px ×1 · 2px 0 -1px -4px ×1 · 2px 0 -4px ×1 · 2px 0 -6px ×1 · 2px 0 0 -4px ×1 · 2px 0 0 21px ×1 · 2px 0 5px ×1 · 2px 0 6px 16px ×1 · 2px 0 6px 28px ×1 · 2px 0 8px ×1 · 2px 0 8px 82px ×1 · 2px 2px 10px ×1 · 2px 4px 10px ×1 · 2px 6px 0 ×1 · 34px ×1 · 39px ×1 · 3px 0 2px ×1 · 3px 0 2px 72px ×1 · 3px 5px ×1 · 3px 6px ×1 · 4.75px ×1 · 42px ×1 · 44px ×1 · 4px 0 0 ×1 · 4px 0 0 -7px ×1 · 4px 0 0 1px ×1 · 4px 0 0 20px ×1 · 4px 0 0 21px ×1 · 4px 0 10px ×1 · 4px 0 12px ×1 · 4px 0 18px ×1 · 4px 2px 6px ×1 · 4px 2px 8px ×1 · 4px 8px 6px ×1 · 5px 0 0 72px ×1 · 5px 0 1px ×1 · 5px 0 4px 15px ×1 · 5px 11px 0 ×1 · 6px -14px -12px ×1 · 6px 0 0 15px ×1 · 6px 0 0 34px ×1 · 6px 0 12px ×1 · 6px 0 2px 16px ×1 · 6px 0 4px ×1 · 6px 0 6px ×1 · 6px 0 8px ×1 · 6px 10px ×1 · 6px 11px ×1 · 6px 11px 0 ×1 · 6px 12px ×1 · 6px 12px 0 ×1 · 6px 12px 10px ×1 · 6px 20% 10px 0 ×1 · 6px 2px 0 ×1 · 8px 0 -4px -7px ×1 · 8px 0 4px ×1 · 8px 0 6px ×1 · 8px 2px 10px ×1 · 8px 4px 0 ×1 · 8px 8px 0 ×1 · 8px auto 0 ×1 · 9px 0 0 34px ×1 · auto !important ×1 · auto -7px ×1 · auto 0 ×1 · calc(-1 * var(--lib-indent)) ×1 · calc(-1 * var(--pm-pl, 0px)) ×1 · calc(-1 * var(--pm-pr, 0px)) ×1 · calc(-10px - var(--safe, 0px)) ×1 · calc(.7em - 10.5px) ×1 · calc(0.8em - 3px) ×1 · calc(1.75px + var(--who-top, 0px)) ×1 · calc(11px + var(--fd-in)) ×1 · calc(6px + (var(--lib-mcp-count, 0) - var(--lib-agent-count)) * (24px + var(--lib-fan))) ×1 · calc(8.5px - .7em) ×1 · calc(var(--depth, 0) * 18px) ×1 · calc(var(--tail, -3.7px) - var(--tuck, 0px)) ×1 · var(--ed-at, 0px) ×1 · var(--find-gap) 0 4px ×1 · var(--lib-chev-room) ×1 · var(--lib-fan) ×1
```

## 8. 颜色字面量

去重 123 个（十六进制与 rgb/hsl 函数）。

<details><summary>展开完整列表</summary>

```text
#000 ×42 · rgba(20, 22, 30, .12) ×11 · #fff ×10 · rgba(0, 0, 0, .18) ×9 · #a1a1aa ×5 · rgba(0, 0, 0, .08) ×5 · #14142a ×4 · #5865f2 ×4 · #90909a ×4 · #9c9ca6 ×4 · #a5b4fc ×4 · #ededf1 ×4 · #f2b544 ×4 · rgba(0, 0, 0, .22) ×4 · rgba(0, 0, 0, .3) ×4 · rgba(0, 0, 0, .32) ×4 · rgba(255, 255, 255, .08) ×4 · rgba(0, 0, 0, .04) ×3 · rgba(0, 0, 0, .06) ×3 · rgba(0, 0, 0, .12) ×3 · rgba(0, 0, 0, .28) ×3 · rgba(0, 0, 0, .55) ×3 · rgba(20, 22, 30, .14) ×3 · #1a1a1e ×2 · #1c1c21 ×2 · #1e3a2b ×2 · #1f1f23 ×2 · #22d3ee ×2 · #232327 ×2 · #2b2c47 ×2 · #2c2c32 ×2 · #2d2d33 ×2 · #333339 ×2 · #33345a ×2 · #34d399 ×2 · #36363d ×2 · #3b1219 ×2 · #3f3220 ×2 · #45272a ×2 · #4f46e5 ×2 · #60a5fa ×2 · #63636b ×2 · #67e8f9 ×2 · #68686f ×2 · #6e6e76 ×2 · #6fd99b ×2 · #7c3aed ×2 · #8b95ff ×2 · #93c5fd ×2 · #94a3b8 ×2 · #98d8a4 ×2 · #a78bfa ×2 · #b45309 ×2 · #b9b9c1 ×2 · #c42b1c ×2 · #c4b5fd ×2 · #d66 ×2 · #f0abfc ×2 · #f28b82 ×2 · #f472b6 ×2 · #fbbf24 ×2 · #fdba74 ×2 · #ff9592 ×2 · #ffffff ×2 · rgba(0, 0, 0, .07) ×2 · rgba(0, 0, 0, .45) ×2 · rgba(20, 22, 30, .07) ×2 · rgba(255, 255, 255, .035) ×2 · rgba(255, 255, 255, .1) ×2 · rgba(255, 255, 255, .15) ×2 · rgba(38, 38, 43, .96) ×2 · #059669 ×1 · #0891b2 ×1 · #0e7490 ×1 · #189a58 ×1 · #1a7f45 ×1 · #1d4ed8 ×1 · #2563eb ×1 · #4b4b53 ×1 · #64748b ×1 · #a21caf ×1 · #c13232 ×1 · #ce2c31 ×1 · #d97706 ×1 · #d9a43a ×1 · #db2777 ×1 · #e3e3e8 ×1 · #e4f6ec ×1 · #e6e6eb ×1 · #e9e9ee ×1 · #ea580c ×1 · #ecebfb ×1 · #ececf0 ×1 · #eeedfd ×1 · #f1f1f4 ×1 · #f4f4f6 ×1 · #f9f9fb ×1 · #facc15 ×1 · #fbe9e9 ×1 · #fbf0df ×1 · #feebec ×1 · rgb(0 0 0 / 12%) ×1 · rgb(0 0 0 / 6%) ×1 · rgb(from currentColor calc(r * .2126 + g * .7152 + b * .0722) ×1 · rgba(0, 0, 0, .03) ×1 · rgba(0, 0, 0, .05) ×1 · rgba(0, 0, 0, .14) ×1 · rgba(0, 0, 0, .25) ×1 · rgba(0, 0, 0, .34) ×1 · rgba(0, 0, 0, .35) ×1 · rgba(0,0,0,.12) ×1 · rgba(127, 127, 127, .15) ×1 · rgba(127, 127, 127, .2) ×1 · rgba(128, 128, 128, .12) ×1 · rgba(128, 128, 128, .45) ×1 · rgba(20, 22, 30, .04) ×1 · rgba(20, 22, 30, .06) ×1 · rgba(20, 22, 30, .1) ×1 · rgba(20, 22, 30, .16) ×1 · rgba(255, 255, 255, .5) ×1 · rgba(255, 255, 255, .7) ×1 · rgba(255, 255, 255, .92) ×1 · rgba(255, 255, 255, .94) ×1
```

</details>

## 9. 响应式与动效媒体查询

```text
@media (hover: hover)
@media (hover: hover) and (pointer: fine)
@media (hover: none)
@media (hover: none), (pointer: coarse), (pointer: none)
@media (max-device-height: 767px)
@media (max-height: 640px)
@media (max-width: 1180px)
@media (max-width: 400px)
@media (max-width: 420px)
@media (max-width: 440px)
@media (max-width: 480px)
@media (max-width: 520px)
@media (max-width: 560px)
@media (max-width: 600px)
@media (max-width: 620px)
@media (max-width: 640px)
@media (max-width: 700px)
@media (max-width: 760px)
@media (max-width: 760px), (pointer: coarse) and (max-width: 1024px)
@media (max-width: 760px), (pointer: coarse) and (max-width: 1024px) and (max-height: 500px)
@media (max-width: 859px)
@media (max-width: 860px)
@media (min-width: 521px)
@media (min-width: 861px)
@media (pointer: coarse)
@media (prefers-color-scheme: dark)
@media (prefers-color-scheme: light)
@media (prefers-contrast: more)
@media (prefers-reduced-motion: reduce)
@media (prefers-reduced-transparency: reduce), (prefers-contrast: more)
@media not all and (max-width: 560px)
```

## 10. SVG 图标清单

共 216 个 SVG。

**icons/**（216 个）

```text
ai21.svg, ai302-color.svg, ai360-color.svg, aiand.svg, aihubmix-color.svg, aionui.svg, air.svg, alibaba-color.svg, alibabacloud-color.svg, amp-color.svg, anthropic.svg, antigravity-color.svg, anyscale-color.svg, aside.svg, astrbot.svg, aws.svg, azure-color.svg, azureai-color.svg, baichuan-color.svg, baidu-color.svg, baiducloud-color.svg, bailian-color.svg, baseten.svg, bedrock-color.svg, bob-color.svg, bub.svg, burncloud-color.svg, bytedance-color.svg, cc-haha.svg, cerebras.svg, chatglm-color.svg, cherryin-color.svg, cherrystudio-color.svg, chutes.svg, claude-color.svg, claudecode-color.svg, cline.svg, cloudflare-color.svg, codebuddy-color.svg, codex-color.svg, cohere-color.svg, cometapi-color.svg, commandcode.svg, copilot-color.svg, coze.svg, craft-agents-color.svg, curl.svg, cursor.svg, deepinfra-color.svg, deepmind-color.svg, deepseek-color.svg, deeptutor-color.svg, delta.svg, deveco-color.svg, devin.svg, dim-color.svg, doubao-color.svg, empryo-color.svg, factory.svg, favicon.svg, featherless-color.svg, feynman.svg, fireworks-color.svg, flowdown-color.svg, friendli.svg, fx.svg, gemini-color.svg, geminicli-color.svg, gemma-color.svg, giteeai.svg, github.svg, githubcopilot.svg, glama.svg, gmicloud.svg, google-color.svg, googlecloud-color.svg, goose.svg, grok.svg, groq.svg, hermes.svg, huawei-color.svg, huaweicloud-color.svg, huggingface-color.svg, hunyuan-color.svg, hyperbolic-color.svg, iflytekcloud-color.svg, inference.svg, infinigence-color.svg, infinitary-color.svg, internlm-color.svg, jcode.svg, jina.svg, juggler.svg, kettu-color.svg, kigi.svg, kilo.svg, kilocode.svg, kimi.svg, kiro-color.svg, kling-color.svg, lambda.svg, leptonai-color.svg, liquid.svg, liveagent-color.svg, llamacpp.svg, llmapi.svg, lmstudio.svg, lobehub-color.svg, longcat.svg, magnitude.svg, magpie.svg, memory.svg, meta-color.svg, metaai-color.svg, microsoft-color.svg, mimocode.svg, minimax-color.svg, miniq-color.svg, mistermorph-color.svg, mistral-color.svg, modelscope-color.svg, monica-color.svg, moonshot.svg, morph-color.svg, mu.svg, nanobot-color.svg, nebius.svg, newapi-color.svg, nextai-translator.svg, nousresearch.svg, nova-color.svg, novita-color.svg, nvidia-color.svg, obsidian.svg, oi.svg, ollama.svg, omlx.svg, omo.svg, omp.svg, open-code-review.svg, openai.svg, openchamber.svg, openclaw.svg, opencode.svg, openmausbot-color.svg, openrouter.svg, openwebui.svg, packyapi.svg, paimon.svg, parasail.svg, paseo.svg, penguin-color.svg, perplexity-color.svg, phala-color.svg, pi.svg, pipellm-color.svg, poe.svg, ppio-color.svg, prime-agent.svg, proval-color.svg, qiniu-color.svg, qoder.svg, qwen-color.svg, qwenpaw.svg, raycast.svg, reasonix-color.svg, reka.svg, replicate.svg, roocode.svg, sambanova-color.svg, sensenova-color.svg, shelley-color.svg, siliconcloud-color.svg, snowflake-color.svg, sophnet-color.svg, spark-color.svg, stepfun-color.svg, stepfun.svg, straico-color.svg, strata.svg, submodel-color.svg, synthetic.svg, t3code.svg, targon-color.svg, teleai-color.svg, tencent-color.svg, tencentcloud-color.svg, tiangong-color.svg, tinycast.svg, together-color.svg, trae.svg, tuanjie-cowork-color.svg, upstage-color.svg, venice-color.svg, vercel.svg, vertexai-color.svg, vllm-color.svg, volcengine-color.svg, voyage-color.svg, vscode.svg, wenxin-color.svg, windsurf.svg, workbuddy-color.svg, workersai-color.svg, wox.svg, xai.svg, xiaomimimo.svg, xinference-color.svg, yi.svg, yuanbao-color.svg, yylx.svg, zai.svg, zed.svg, zenmux.svg, zeroone.svg, zhipu-color.svg
```

