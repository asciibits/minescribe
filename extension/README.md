# MineScribe Browser Extension

A Manifest V3 browser extension that detects Minesweeper boards on the active tab (DOM/HTML grids, known sites, canvas/image candidates), alerts you via the toolbar badge, and parses them into ASCII using `minescribe-wasm`.

## Build

From the repo root:

```sh
make build-wasm
make build-ext
```

This copies `crates/minescribe-wasm/pkg` into `extension/pkg`.

## Load in Chrome / Edge / Brave

1. Open `chrome://extensions`
2. Enable **Developer mode**
3. Click **Load unpacked** and select the `extension/` directory.

## Features

- **Automatic badge alerts**:
  - Green `MS` — Known site (`minesweeper.online`, `asciibits.github.io/minesweeper/`, `minesweeperonline.com`) or detected HTML/CSS grid board.
  - Amber `?` — Possible canvas/image Minesweeper candidate.
- **One-click parsing**: Click the extension icon → **Parse Current Tab** (crops automatically around detected DOM boards when possible, falling back to the full viewport).
- **Context menu**: Right-click any image → **Parse image with MineScribe**.
- **Paste / drag-and-drop**: Paste (`Ctrl+V`) or drop an image directly into the popup.
- **Output options**: Live **Spaced** and **Bordered** toggles, **Copy ASCII**, and **Download `.txt`**.
