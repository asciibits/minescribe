// Fast, zero-WASM DOM pre-filter that detects Minesweeper boards and candidates on any page.
(() => {
  const MIN_DOM_CELLS = 64;
  const MIN_CELL_SIZE = 14;
  const MAX_CELL_SIZE = 140;
  const MAX_SCAN_CONTAINERS = 120;
  const HEADER_PAD_PX = 140;

  function toCropRect(el, includeHeaderMargin = false) {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    const top = includeHeaderMargin ? Math.max(0, r.top - HEADER_PAD_PX) : r.top;
    const left = Math.max(0, r.left - 8);
    const right = Math.min(window.innerWidth, r.right + 8);
    const bottom = Math.min(window.innerHeight, r.bottom + 8);
    if (right <= left || bottom <= top) return null;
    return {
      x: left,
      y: top,
      width: right - left,
      height: bottom - top,
      viewportW: window.innerWidth,
      viewportH: window.innerHeight,
      dpr: window.devicePixelRatio || 1,
    };
  }

  function isVisible(el) {
    const r = el.getBoundingClientRect();
    return (
      r.width >= 100 &&
      r.height >= 100 &&
      r.bottom > 0 &&
      r.right > 0 &&
      r.top < window.innerHeight &&
      r.left < window.innerWidth
    );
  }

  function checkKnownSites() {
    const host = location.hostname;
    if (host.includes("minesweeper.online")) {
      const game = document.querySelector("#game");
      const cells = document.querySelector("#CellsBlock");
      if (game && isVisible(game)) {
        return {
          status: "detected",
          label: "minesweeper.online",
          rect: toCropRect(game, false),
        };
      }
      if (cells && isVisible(cells)) {
        return {
          status: "detected",
          label: "minesweeper.online",
          rect: toCropRect(cells, true),
        };
      }
    }

    if (host === "asciibits.github.io" && location.pathname.startsWith("/minesweeper")) {
      const board = document.querySelector("#minefield_board");
      const field = document.querySelector("#minefield");
      if (board && isVisible(board)) {
        return {
          status: "detected",
          label: "asciibits Minesweeper",
          rect: toCropRect(board, false),
        };
      }
      if (field && isVisible(field)) {
        return {
          status: "detected",
          label: "asciibits Minesweeper",
          rect: toCropRect(field, true),
        };
      }
    }

    if (host.includes("minesweeperonline.com")) {
      const game = document.querySelector("#game");
      if (game && isVisible(game)) {
        return {
          status: "detected",
          label: "minesweeperonline.com",
          rect: toCropRect(game, true),
        };
      }
    }

    return null;
  }

  // Generic detector for pure HTML/CSS Minesweeper boards (divs, buttons, or tables).
  function detectDomGrid() {
    // Check <table>-based boards first.
    for (const table of document.querySelectorAll("table")) {
      if (!isVisible(table)) continue;
      const rows = table.rows;
      if (!rows || rows.length < 6) continue;
      const firstCols = rows[0].cells.length;
      if (firstCols < 6 || rows.length * firstCols < MIN_DOM_CELLS) continue;
      const sample = rows[0].cells[0].getBoundingClientRect();
      if (
        sample.width >= MIN_CELL_SIZE &&
        sample.width <= MAX_CELL_SIZE &&
        sample.height >= MIN_CELL_SIZE &&
        sample.height <= MAX_CELL_SIZE &&
        Math.abs(sample.width - sample.height) / Math.max(sample.width, sample.height) < 0.25
      ) {
        return {
          status: "detected",
          label: `HTML table grid (${firstCols}×${rows.length})`,
          rect: toCropRect(table, true),
        };
      }
    }

    // Check CSS grid / flex / positioned containers with many square-ish uniform children.
    const candidates = document.querySelectorAll("div, section, main");
    const limit = Math.min(candidates.length, MAX_SCAN_CONTAINERS);
    for (let i = 0; i < limit; i++) {
      const el = candidates[i];
      if (el.childElementCount < MIN_DOM_CELLS || el.childElementCount > 2500) continue;
      if (!isVisible(el)) continue;

      const sampleCount = Math.min(16, el.childElementCount);
      let refW = 0;
      let refH = 0;
      let valid = true;
      const xs = new Set();
      const ys = new Set();

      for (let j = 0; j < el.childElementCount; j++) {
        if (j < sampleCount || j % Math.ceil(el.childElementCount / 64) === 0) {
          const rect = el.children[j].getBoundingClientRect();
          if (
            rect.width < MIN_CELL_SIZE ||
            rect.width > MAX_CELL_SIZE ||
            rect.height < MIN_CELL_SIZE ||
            rect.height > MAX_CELL_SIZE
          ) {
            valid = false;
            break;
          }
          if (Math.abs(rect.width - rect.height) / Math.max(rect.width, rect.height) > 0.28) {
            valid = false;
            break;
          }
          if (j === 0) {
            refW = rect.width;
            refH = rect.height;
          } else if (
            Math.abs(rect.width - refW) > refW * 0.25 ||
            Math.abs(rect.height - refH) > refH * 0.25
          ) {
            valid = false;
            break;
          }
          xs.add(Math.round(rect.left / 4));
          ys.add(Math.round(rect.top / 4));
        }
      }

      if (valid && xs.size >= 6 && ys.size >= 6) {
        return {
          status: "detected",
          label: `DOM grid (${xs.size}×${ys.size}+)`,
          rect: toCropRect(el, true),
        };
      }
    }

    return null;
  }

  function detectMediaOrKeywordCandidate() {
    const keywordHit = /minesweeper/i.test(`${document.title} ${location.href}`);

    for (const canvas of document.querySelectorAll("canvas")) {
      if (!isVisible(canvas)) continue;
      if (canvas.width >= 200 && canvas.height >= 200) {
        return {
          status: "candidate",
          label: keywordHit ? "Canvas (Minesweeper page)" : "Large canvas",
          rect: toCropRect(canvas, false),
        };
      }
    }

    let largestImg = null;
    let largestArea = 0;
    for (const img of document.querySelectorAll("img")) {
      if (!isVisible(img) || img.naturalWidth < 250 || img.naturalHeight < 250) continue;
      const r = img.getBoundingClientRect();
      const area = r.width * r.height;
      if (area > largestArea) {
        largestArea = area;
        largestImg = img;
      }
    }

    const viewportArea = Math.max(1, window.innerWidth * window.innerHeight);
    const isStandaloneImage =
      document.contentType?.startsWith("image/") ||
      (largestImg && document.images.length === 1);
    const isProminentImage = largestImg && largestArea / viewportArea >= 0.15;
    const imgSrc = largestImg ? largestImg.currentSrc || largestImg.src || null : null;

    if (largestImg && (keywordHit || isStandaloneImage || isProminentImage)) {
      return {
        status: "candidate",
        label: isStandaloneImage
          ? "Standalone image"
          : keywordHit
            ? "Image on Minesweeper page"
            : "Prominent image",
        rect: toCropRect(largestImg, false),
        imgSrc,
      };
    }

    if (keywordHit) {
      return {
        status: "candidate",
        label: "Minesweeper page",
        rect: null,
        imgSrc: null,
      };
    }

    return {
      status: "none",
      label: "No board detected",
      rect: null,
      imgSrc: null,
    };
  }

  function scanPage() {
    return checkKnownSites() || detectDomGrid() || detectMediaOrKeywordCandidate();
  }

  let lastKey = "";
  let timer = null;

  function reportDetection() {
    const result = scanPage();
    const key = `${result.status}:${result.label}`;
    if (key === lastKey) return;
    lastKey = key;
    chrome.runtime.sendMessage({ type: "detection", result }).catch(() => {});
  }

  function scheduleReport() {
    clearTimeout(timer);
    timer = setTimeout(reportDetection, 350);
  }

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (msg?.type === "scan") {
      sendResponse(scanPage());
      return true;
    }
    return false;
  });

  // Handshake relay for MineScribe -> Board Builder postMessage import (registered at
  // document_start so we never miss `minescribe:ready` from fast/cached loads).
  window.addEventListener("message", (event) => {
    if (event.source !== window || event.origin !== location.origin) return;
    const data = event.data;
    if (!data || data.type !== "minescribe:ready" || data.version !== 1) return;
    chrome.runtime
      .sendMessage({ type: "board-builder-ready" })
      .then((payload) => {
        if (payload?.type === "minescribe:import" && payload.version === 1) {
          window.postMessage(payload, location.origin);
        }
      })
      .catch(() => {});
  });

  function startDomObserver() {
    reportDetection();
    if (!document.documentElement) return;
    const observer = new MutationObserver(scheduleReport);
    observer.observe(document.documentElement, { childList: true, subtree: true });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", startDomObserver, { once: true });
  } else {
    startDomObserver();
  }
})();
