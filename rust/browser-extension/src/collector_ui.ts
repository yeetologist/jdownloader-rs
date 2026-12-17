import { getWebExtApi, type HostCallResult } from "./browser_api.ts";
import {
  filterCollectedItems,
  listUniqueHosts,
  type CollectedItem,
  type CollectionSnapshot,
  type ItemCategory,
} from "./collector.ts";
import {
  hasCapability,
  type Capabilities,
  type Intent,
  type Target,
} from "./protocol.ts";

let currentSnapshot: CollectionSnapshot | null = null;
let selectedUrls = new Set<string>();
let hostCapabilities: Capabilities | null = null;

function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) {
    throw new Error(`Missing element #${id}`);
  }
  return el as T;
}

async function rpc<T>(message: Record<string, unknown>): Promise<T> {
  const api = getWebExtApi();
  return (await api.runtime.sendMessage(message)) as T;
}

function activeFilter(): {
  query: string;
  category: "all" | ItemCategory;
  host: string;
} {
  return {
    query: byId<HTMLInputElement>("filter-query").value,
    category: byId<HTMLSelectElement>("filter-category").value as "all" | ItemCategory,
    host: byId<HTMLSelectElement>("filter-host").value,
  };
}

function visibleItems(): CollectedItem[] {
  if (!currentSnapshot) {
    return [];
  }
  return filterCollectedItems(currentSnapshot.items, activeFilter());
}

function syncTargetAvailability(): void {
  const intent = byId<HTMLSelectElement>("select-intent").value as Intent;
  const targetEl = byId<HTMLSelectElement>("select-target");
  const noticeEl = byId<HTMLElement>("intent-notice");
  const mediaQueueAvailable = hasCapability(hostCapabilities, "media_pipeline");

  const queueOption = targetEl.querySelector('option[value="queue"]') as HTMLOptionElement | null;
  if (intent === "media" && !mediaQueueAvailable) {
    if (queueOption) {
      queueOption.disabled = true;
    }
    targetEl.value = "linkgrabber";
    noticeEl.textContent =
      "Media intent stages links in LinkGrabber; native media queue pipeline is not installed in this core build.";
  } else {
    if (queueOption) {
      queueOption.disabled = false;
    }
    noticeEl.textContent = "";
  }
}

function renderList(): void {
  const listEl = byId<HTMLElement>("items-list");
  const countEl = byId<HTMLElement>("selection-count");
  const items = visibleItems();
  listEl.replaceChildren();

  if (items.length === 0) {
    const empty = document.createElement("li");
    empty.className = "muted";
    empty.textContent = "No matching links.";
    listEl.appendChild(empty);
  } else {
    for (const item of items) {
      const li = document.createElement("li");
      li.className = "collector-row";

      const label = document.createElement("label");
      label.className = "collector-label";

      const cb = document.createElement("input");
      cb.type = "checkbox";
      cb.checked = selectedUrls.has(item.url);
      cb.addEventListener("change", () => {
        if (cb.checked) {
          selectedUrls.add(item.url);
        } else {
          selectedUrls.delete(item.url);
        }
        updateCount();
      });

      const badge = document.createElement("span");
      badge.className = "pill";
      badge.textContent = item.category;

      const textWrap = document.createElement("span");
      textWrap.className = "item-text";
      const title = document.createElement("strong");
      title.textContent = item.label;
      const urlSpan = document.createElement("small");
      urlSpan.textContent = item.url;
      textWrap.append(title, urlSpan);

      label.append(cb, badge, textWrap);
      li.appendChild(label);
      listEl.appendChild(li);
    }
  }
  updateCount();
}

function updateCount(): void {
  const total = currentSnapshot?.items.length ?? 0;
  byId<HTMLElement>("selection-count").textContent =
    `${selectedUrls.size} selected of ${total} collected`;
}

async function submitSelected(): Promise<void> {
  const statusEl = byId<HTMLElement>("submit-status");
  if (!currentSnapshot || selectedUrls.size === 0) {
    statusEl.textContent = "Select at least one link before submitting.";
    return;
  }
  const intent = byId<HTMLSelectElement>("select-intent").value as Intent;
  const target = byId<HTMLSelectElement>("select-target").value as Target;
  const pkg = byId<HTMLInputElement>("input-package").value.trim();

  const chosen = currentSnapshot.items
    .filter((item) => selectedUrls.has(item.url))
    .map((item) => ({
      url: item.url,
      filename: item.filename,
      description: item.label,
      media_hint: item.category === "media" ? "media" : undefined,
    }));

  const call = await rpc<HostCallResult>({
    type: "submit_links",
    items: chosen,
    intent,
    target,
    package: pkg || undefined,
    page_url: currentSnapshot.pageUrl || undefined,
  });

  if (!call.connected || !call.response) {
    statusEl.textContent = `Host disconnected: ${call.error ?? "Install Native Messaging host manifest."}`;
    return;
  }
  if (!call.response.ok || call.response.payload.kind !== "submitted") {
    const message =
      call.response.payload.kind === "error"
        ? call.response.payload.message
        : "Submission failed";
    statusEl.textContent = `Rejected: ${message}`;
    return;
  }
  const out = call.response.payload;
  const rejectedLen = out.rejected?.length ?? 0;
  const note = out.notice ? ` ${out.notice}` : "";
  statusEl.textContent = `Accepted ${out.accepted_count} item(s) into ${out.target} (${out.duplicate_count} duplicate, ${rejectedLen} rejected).${note}`;
}

async function init(): Promise<void> {
  const ping = await rpc<HostCallResult>({ type: "ping" });
  if (ping.connected && ping.response?.ok && ping.response.payload.kind === "pong") {
    hostCapabilities = ping.response.payload.capabilities;
  }

  const data = await rpc<{ ok: boolean; snapshot: CollectionSnapshot | null }>({
    type: "get_pending_collection",
  });
  currentSnapshot = data.snapshot;

  const metaEl = byId<HTMLElement>("page-meta");
  const hostSelect = byId<HTMLSelectElement>("filter-host");
  if (currentSnapshot) {
    metaEl.textContent = `${currentSnapshot.scope.toUpperCase()} snapshot from ${currentSnapshot.pageUrl} (${currentSnapshot.items.length} unique, ${currentSnapshot.duplicateCount} duplicate, ${currentSnapshot.rejectedCount} invalid)`;
    byId<HTMLInputElement>("input-package").value = currentSnapshot.pageTitle;
    selectedUrls = new Set(currentSnapshot.items.map((item) => item.url));
    for (const host of listUniqueHosts(currentSnapshot.items)) {
      const opt = document.createElement("option");
      opt.value = host;
      opt.textContent = host;
      hostSelect.appendChild(opt);
    }
  } else {
    metaEl.textContent = "No collected links available. Use the context menu or popup on a web page.";
  }

  byId<HTMLInputElement>("filter-query").addEventListener("input", renderList);
  byId<HTMLSelectElement>("filter-category").addEventListener("change", renderList);
  hostSelect.addEventListener("change", renderList);
  byId<HTMLSelectElement>("select-intent").addEventListener("change", syncTargetAvailability);

  byId<HTMLButtonElement>("btn-select-all").addEventListener("click", () => {
    for (const item of visibleItems()) {
      selectedUrls.add(item.url);
    }
    renderList();
  });
  byId<HTMLButtonElement>("btn-select-none").addEventListener("click", () => {
    for (const item of visibleItems()) {
      selectedUrls.delete(item.url);
    }
    renderList();
  });
  byId<HTMLButtonElement>("btn-submit").addEventListener("click", () => {
    void submitSelected();
  });

  syncTargetAvailability();
  renderList();
}

document.addEventListener("DOMContentLoaded", () => {
  void init();
});
