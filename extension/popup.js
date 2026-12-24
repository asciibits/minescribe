const statusBadge = document.getElementById("status-badge");
const statusDetail = document.getElementById("status-detail");
const parseBtn = document.getElementById("parse-btn");
const optSpaced = document.getElementById("opt-spaced");
const optBordered = document.getElementById("opt-bordered");
const dropzone = document.getElementById("dropzone");
const errorBox = document.getElementById("error-box");
const resultSection = document.getElementById("result-section");
const metaDims = document.getElementById("meta-dims");
const metaStyle = document.getElementById("meta-style");
const metaMines = document.getElementById("meta-mines");
const asciiOutput = document.getElementById("ascii-output");
const DEFAULT_BOARD_BUILDER_URL =
  "https://asciibits.github.io/minesweeper/index.html";
const BOARD_BUILDER_URL_KEY = "boardBuilderUrl";

const copyBtn = document.getElementById("copy-btn");
const downloadBtn = document.getElementById("download-btn");
const builderBtn = document.getElementById("builder-btn");
const builderUrlInput = document.getElementById("builder-url");
const builderSaveBtn = document.getElementById("builder-save-btn");
const builderResetBtn = document.getElementById("builder-reset-btn");
const builderStatus = document.getElementById("builder-status");

let activeTab = null;
let currentDetection = null;
let currentParsed = null;
let boardBuilderBaseUrl = DEFAULT_BOARD_BUILDER_URL;

function setStatus(status, label) {
  statusBadge.className = `badge badge-${status}`;
  statusBadge.textContent =
    status === "detected"
      ? "Board Found"
      : status === "candidate"
        ? "Candidate"
        : "Not Found";
  statusDetail.textContent = label || "";
}

function showError(msg) {
  errorBox.textContent = msg;
  errorBox.hidden = false;
}

function clearError() {
  errorBox.textContent = "";
  errorBox.hidden = true;
}

function formatAscii(parsed, spaced, bordered) {
  const { width, height, cells, mineCount } = parsed;
  if (!width || !height || !cells) return parsed.ascii || "";
  const innerWidth = spaced ? width * 2 - 1 : width;
  const border = bordered ? `+${"-".repeat(innerWidth + 2)}+` : null;
  const lines = [];
  if (mineCount != null) lines.push(`mines: ${mineCount}`);
  if (border) lines.push(border);
  for (let r = 0; r < height; r++) {
    const rowSlice = cells.slice(r * width, (r + 1) * width);
    const body = spaced ? rowSlice.split("").join(" ") : rowSlice;
    lines.push(bordered ? `| ${body} |` : body);
  }
  if (border) lines.push(border);
  return lines.join("\n");
}

function renderParsed(parsed) {
  currentParsed = parsed;
  clearError();
  metaDims.textContent = `${parsed.width}×${parsed.height}`;
  metaStyle.textContent = parsed.style;
  metaMines.textContent =
    parsed.mineCount != null ? `Mines: ${parsed.mineCount}` : "Mines: —";
  asciiOutput.textContent = formatAscii(
    parsed,
    optSpaced.checked,
    optBordered.checked
  );
  resultSection.hidden = false;
}

function rerenderFormatting() {
  if (!currentParsed) return;
  asciiOutput.textContent = formatAscii(
    currentParsed,
    optSpaced.checked,
    optBordered.checked
  );
}

async function scanActiveTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  activeTab = tab || null;
  if (!activeTab?.id) {
    setStatus("none", "No active tab");
    return;
  }

  try {
    const res = await chrome.tabs.sendMessage(activeTab.id, { type: "scan" });
    currentDetection = res;
    setStatus(res?.status || "none", res?.label || "No board detected");
  } catch (_err) {
    const cached = await chrome.runtime.sendMessage({
      type: "get-detection",
      tabId: activeTab.id,
    });
    currentDetection = cached;
    if (cached) {
      setStatus(cached.status, cached.label);
    } else {
      setStatus("none", "Click Parse Current Tab to scan screenshot");
    }
  }

  // Surface any result parsed via right-click context menu.
  const stored = await chrome.storage.session.get(["lastResult", "lastError"]);
  if (stored.lastResult) {
    renderParsed(stored.lastResult);
    await chrome.storage.session.remove(["lastResult", "lastError"]);
  } else if (stored.lastError) {
    showError(stored.lastError);
    await chrome.storage.session.remove(["lastResult", "lastError"]);
  }
}

async function parseActiveTab() {
  if (!activeTab?.id) return;
  clearError();
  parseBtn.disabled = true;
  parseBtn.textContent = "Parsing…";
  try {
    const looksLikeImageUrl =
      typeof activeTab.url === "string" &&
      /\.(png|jpe?g|webp|gif|bmp)(?:[?#]|$)/i.test(activeTab.url);
    const imgSrc =
      currentDetection?.imgSrc || (looksLikeImageUrl ? activeTab.url : null);
    const res = await chrome.runtime.sendMessage({
      type: "parse-tab",
      tabId: activeTab.id,
      windowId: activeTab.windowId,
      cropRect: currentDetection?.rect || null,
      imgSrc,
    });
    if (res?.ok) {
      renderParsed(res.result);
    } else {
      showError(res?.error || "Failed to parse board.");
    }
  } catch (err) {
    showError(err instanceof Error ? err.message : String(err));
  } finally {
    parseBtn.disabled = false;
    parseBtn.textContent = "Parse Current Tab";
  }
}

async function parseImageFile(file) {
  if (!file || !file.type.startsWith("image/")) {
    showError("Please provide a valid image file.");
    return;
  }
  clearError();
  try {
    const bytes = Array.from(new Uint8Array(await file.arrayBuffer()));
    const res = await chrome.runtime.sendMessage({ type: "parse-bytes", bytes });
    if (res?.ok) {
      renderParsed(res.result);
    } else {
      showError(res?.error || "Failed to parse image.");
    }
  } catch (err) {
    showError(err instanceof Error ? err.message : String(err));
  }
}

parseBtn.addEventListener("click", parseActiveTab);
optSpaced.addEventListener("change", rerenderFormatting);
optBordered.addEventListener("change", rerenderFormatting);

copyBtn.addEventListener("click", async () => {
  await navigator.clipboard.writeText(asciiOutput.textContent);
  copyBtn.textContent = "Copied!";
  setTimeout(() => {
    copyBtn.textContent = "Copy ASCII";
  }, 1200);
});

downloadBtn.addEventListener("click", () => {
  const blob = new Blob([asciiOutput.textContent + "\n"], {
    type: "text/plain;charset=utf-8",
  });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = "minesweeper-board.txt";
  a.click();
  URL.revokeObjectURL(url);
});

dropzone.addEventListener("dragover", (e) => {
  e.preventDefault();
  dropzone.classList.add("dragover");
});
dropzone.addEventListener("dragleave", () => {
  dropzone.classList.remove("dragover");
});
dropzone.addEventListener("drop", (e) => {
  e.preventDefault();
  dropzone.classList.remove("dragover");
  const file = e.dataTransfer?.files?.[0];
  if (file) parseImageFile(file);
});

document.addEventListener("paste", (e) => {
  const items = e.clipboardData?.items || [];
  for (const item of items) {
    if (item.type.startsWith("image/")) {
      const file = item.getAsFile();
      if (file) {
        parseImageFile(file);
        return;
      }
    }
  }
});

function buildBoardBuilderUrl(baseUrl, parsed) {
  const url = new URL(baseUrl);
  url.searchParams.delete("ascii");

  const rows = [];
  if (parsed.mineCount != null) {
    rows.push(`mines:${parsed.mineCount}`);
  }
  const { width, height, cells } = parsed;
  for (let r = 0; r < height; r++) {
    rows.push(cells.slice(r * width, (r + 1) * width));
  }

  // Keep `/`, `:`, and `?` unencoded in the query value per RFC 3986 for compactness.
  const payload = rows
    .map((seg) =>
      encodeURIComponent(seg).replaceAll("%3A", ":").replaceAll("%3F", "?")
    )
    .join("/");
  const sep = url.search ? "&" : "?";
  url.search = `${url.search}${sep}ascii=${payload}`;
  return url.toString();
}

function showBuilderStatus(msg, isError = false) {
  builderStatus.textContent = msg;
  builderStatus.style.color = isError ? "#fca5a5" : "#86efac";
  builderStatus.hidden = false;
  setTimeout(() => {
    builderStatus.hidden = true;
  }, 1800);
}

async function loadBoardBuilderUrl() {
  try {
    const stored = await chrome.storage.sync.get([BOARD_BUILDER_URL_KEY]);
    const saved = (stored?.[BOARD_BUILDER_URL_KEY] || "").trim();
    boardBuilderBaseUrl = saved || DEFAULT_BOARD_BUILDER_URL;
  } catch (_err) {
    boardBuilderBaseUrl = DEFAULT_BOARD_BUILDER_URL;
  }
  builderUrlInput.value = boardBuilderBaseUrl;
}

builderBtn.addEventListener("click", () => {
  if (!currentParsed) return;
  clearError();
  try {
    const url = buildBoardBuilderUrl(boardBuilderBaseUrl, currentParsed);
    chrome.tabs.create({ url });
  } catch (err) {
    showError(
      `Invalid Board Builder URL: ${err instanceof Error ? err.message : String(err)}`
    );
  }
});

builderSaveBtn.addEventListener("click", async () => {
  const raw = builderUrlInput.value.trim();
  if (!raw) {
    showBuilderStatus("Enter a valid URL (or click Reset).", true);
    return;
  }
  try {
    new URL(raw);
  } catch (_err) {
    showBuilderStatus("Invalid URL.", true);
    return;
  }
  boardBuilderBaseUrl = raw;
  await chrome.storage.sync.set({ [BOARD_BUILDER_URL_KEY]: raw });
  showBuilderStatus("Saved.");
});

builderResetBtn.addEventListener("click", async () => {
  boardBuilderBaseUrl = DEFAULT_BOARD_BUILDER_URL;
  builderUrlInput.value = DEFAULT_BOARD_BUILDER_URL;
  await chrome.storage.sync.remove([BOARD_BUILDER_URL_KEY]);
  showBuilderStatus("Reset to default.");
});

loadBoardBuilderUrl();
scanActiveTab();
