// Manifest V3 background service worker owning the single minescribe-wasm instance.
import initWasm, {
  parse_image_bytes,
  probe_image_bytes,
} from "./pkg/minescribe_wasm.js";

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

function serializeParsed(parsed) {
  const out = {
    width: parsed.width,
    height: parsed.height,
    style: parsed.style,
    mineCount: parsed.mine_count ?? null,
    ascii: parsed.ascii,
    cells: parsed.cells,
  };
  parsed.free();
  return out;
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
  const parsed = parse_image_bytes(bytes);
  return serializeParsed(parsed);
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
  chrome.contextMenus.create({
    id: "minescribe-parse-image",
    title: "Parse image with MineScribe",
    contexts: ["image"],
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

chrome.tabs.onRemoved.addListener((tabId) => {
  tabDetections.delete(tabId);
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
