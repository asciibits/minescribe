// Manifest V3 background service worker owning the single minescribe-wasm instance.
import initWasm, {
  parse_image_bytes_confidence_json,
  probe_image_bytes,
} from "./pkg/minescribe_wasm.js";

const PENDING_IMPORTS_KEY = "pendingBoardImports";
const PENDING_IMPORT_TTL_MS = 60_000;

const tabDetections = new Map();
let wasmReadyPromise = null;

function ensureWasm() {
  if (!wasmReadyPromise) {
    wasmReadyPromise = initWasm().catch((err) => {
      wasmReadyPromise = null;
      throw err;
    });
  }
  return wasmReadyPromise;
}

function updateBadge(tabId, status) {
  if (typeof tabId !== "number" || tabId < 0) return;
  if (status === "detected") {
    chrome.action.setBadgeText({ tabId, text: "MS" });
    chrome.action.setBadgeBackgroundColor({ tabId, color: "#15803d" });
  } else if (status === "candidate") {
    chrome.action.setBadgeText({ tabId, text: "?" });
    chrome.action.setBadgeBackgroundColor({ tabId, color: "#d97706" });
  } else {
    chrome.action.setBadgeText({ tabId, text: "" });
  }
}

async function dataUrlToBytes(dataUrl, cropRect) {
  const res = await fetch(dataUrl);
  const blob = await res.blob();

  if (!cropRect) {
    return new Uint8Array(await blob.arrayBuffer());
  }

  const bitmap = await createImageBitmap(blob);
  const scaleX =
    cropRect.viewportW > 0 ? bitmap.width / cropRect.viewportW : cropRect.dpr || 1;
  const scaleY =
    cropRect.viewportH > 0 ? bitmap.height / cropRect.viewportH : cropRect.dpr || 1;
  const sx = Math.max(0, Math.floor(cropRect.x * scaleX));
  const sy = Math.max(0, Math.floor(cropRect.y * scaleY));
  const sw = Math.min(bitmap.width - sx, Math.ceil(cropRect.width * scaleX));
  const sh = Math.min(bitmap.height - sy, Math.ceil(cropRect.height * scaleY));

  if (sw <= 10 || sh <= 10) {
    bitmap.close();
    return new Uint8Array(await blob.arrayBuffer());
  }

  const canvas = new OffscreenCanvas(sw, sh);
  const ctx = canvas.getContext("2d");
  ctx.drawImage(bitmap, sx, sy, sw, sh, 0, 0, sw, sh);
  bitmap.close();

  const croppedBlob = await canvas.convertToBlob({ type: "image/png" });
  return new Uint8Array(await croppedBlob.arrayBuffer());
}

function serializeProbe(probe) {
  const out = {
    found: probe.found,
    width: probe.width,
    height: probe.height,
    style: probe.style ?? null,
    mineCount: probe.mine_count ?? null,
  };
  probe.free();
  return out;
}

async function parseBytes(bytes) {
  await ensureWasm();
  const board = JSON.parse(parse_image_bytes_confidence_json(bytes));
  const cells = board.cells.map((c) => c.cell).join("");
  const rows = [];
  if (board.mine_count != null) rows.push(`mines: ${board.mine_count}`);
  for (let r = 0; r < board.height; r++) {
    rows.push(cells.slice(r * board.width, (r + 1) * board.width));
  }
  return {
    width: board.width,
    height: board.height,
    style: board.style,
    mineCount: board.mine_count ?? null,
    ascii: rows.join("\n"),
    cells,
    confidenceBoard: board,
  };
}

async function loadPendingImports() {
  const stored = await chrome.storage.session.get([PENDING_IMPORTS_KEY]);
  const map = stored?.[PENDING_IMPORTS_KEY] || {};
  const now = Date.now();
  let pruned = false;
  for (const [key, entry] of Object.entries(map)) {
    if (!entry || now - entry.createdAt > PENDING_IMPORT_TTL_MS) {
      delete map[key];
      pruned = true;
    }
  }
  if (pruned) {
    await chrome.storage.session.set({ [PENDING_IMPORTS_KEY]: map });
  }
  return map;
}

async function queueBoardBuilderImport(url, board) {
  const target = new URL(url);
  if (target.protocol !== "https:" && target.protocol !== "http:") {
    throw new Error("Board Builder URL must use http:// or https://");
  }
  const tab = await chrome.tabs.create({ url: target.toString() });
  if (tab?.id == null) {
    throw new Error("Failed to open Board Builder tab.");
  }
  const map = await loadPendingImports();
  map[String(tab.id)] = {
    origin: target.origin,
    createdAt: Date.now(),
    board,
  };
  await chrome.storage.session.set({ [PENDING_IMPORTS_KEY]: map });
  return { tabId: tab.id };
}

async function consumePendingImport(tabId, senderOrigin) {
  const map = await loadPendingImports();
  const key = String(tabId);
  const entry = map[key];
  if (!entry) return null;
  if (senderOrigin && entry.origin && senderOrigin !== entry.origin) {
    return null;
  }
  delete map[key];
  await chrome.storage.session.set({ [PENDING_IMPORTS_KEY]: map });
  return {
    type: "minescribe:import",
    version: 1,
    source: "minescribe",
    board: entry.board,
  };
}

async function probeBytes(bytes) {
  await ensureWasm();
  const probe = probe_image_bytes(bytes);
  return serializeProbe(probe);
}

async function captureAndParseTab(tabId, windowId, cropRect, imgSrc) {
  // Prefer fetching the native image bytes directly when content.js or the tab URL
  // identified an image (matches right-click quality, avoids viewport downscaling/zoom/UI).
  if (imgSrc) {
    try {
      const res = await fetch(imgSrc);
      if (res.ok) {
        const bytes = new Uint8Array(await res.arrayBuffer());
        return await parseBytes(bytes);
      }
    } catch (_err) {
      // Fall through to screenshot capture (e.g., CORS or non-image URL).
    }
  }

  const dataUrl = await chrome.tabs.captureVisibleTab(windowId, { format: "png" });

  // Try cropped region first when content.js found a board element; fall back to full tab.
  if (cropRect) {
    try {
      const croppedBytes = await dataUrlToBytes(dataUrl, cropRect);
      return await parseBytes(croppedBytes);
    } catch (_err) {
      // Fall through to full viewport screenshot.
    }
  }

  const fullBytes = await dataUrlToBytes(dataUrl, null);
  return await parseBytes(fullBytes);
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: "minescribe-parse-image",
      title: "Parse image with MineScribe",
      contexts: ["image"],
    });
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== "minescribe-parse-image" || !info.srcUrl) return;
  try {
    const res = await fetch(info.srcUrl);
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const bytes = new Uint8Array(await res.arrayBuffer());
    const parsed = await parseBytes(bytes);
    await chrome.storage.session.set({ lastResult: parsed, lastError: null });
    if (tab?.id != null) {
      updateBadge(tab.id, "detected");
    }
  } catch (err) {
    await chrome.storage.session.set({
      lastResult: null,
      lastError: err instanceof Error ? err.message : String(err),
    });
  }
});

chrome.tabs.onRemoved.addListener(async (tabId) => {
  tabDetections.delete(tabId);
  const map = await loadPendingImports();
  const key = String(tabId);
  if (key in map) {
    delete map[key];
    await chrome.storage.session.set({ [PENDING_IMPORTS_KEY]: map });
  }
});

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (msg?.type === "detection" && sender.tab?.id != null) {
    const tabId = sender.tab.id;
    tabDetections.set(tabId, msg.result);
    updateBadge(tabId, msg.result?.status || "none");
    return false;
  }

  if (msg?.type === "get-detection") {
    const tabId = msg.tabId;
    sendResponse(tabDetections.get(tabId) || null);
    return false;
  }

  if (msg?.type === "parse-tab") {
    captureAndParseTab(
      msg.tabId,
      msg.windowId,
      msg.cropRect || null,
      msg.imgSrc || null
    )
      .then((result) => sendResponse({ ok: true, result }))
      .catch((err) =>
        sendResponse({
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        })
      );
    return true;
  }

  if (msg?.type === "probe-bytes") {
    probeBytes(new Uint8Array(msg.bytes))
      .then((result) => sendResponse({ ok: true, result }))
      .catch((err) =>
        sendResponse({
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        })
      );
    return true;
  }

  if (msg?.type === "open-board-builder") {
    queueBoardBuilderImport(msg.url, msg.board)
      .then((res) => sendResponse({ ok: true, ...res }))
      .catch((err) =>
        sendResponse({
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        })
      );
    return true;
  }

  if (msg?.type === "board-builder-ready" && sender.tab?.id != null) {
    let senderOrigin = null;
    try {
      senderOrigin = sender.url ? new URL(sender.url).origin : null;
    } catch (_err) {
      senderOrigin = null;
    }
    consumePendingImport(sender.tab.id, senderOrigin)
      .then((payload) => sendResponse(payload))
      .catch(() => sendResponse(null));
    return true;
  }

  if (msg?.type === "parse-bytes") {
    parseBytes(new Uint8Array(msg.bytes))
      .then((result) => sendResponse({ ok: true, result }))
      .catch((err) =>
        sendResponse({
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        })
      );
    return true;
  }

  return false;
});
