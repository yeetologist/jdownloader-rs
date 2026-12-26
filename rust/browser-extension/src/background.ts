import {
  getWebExtApi,
  loadSettings,
  saveSettings,
  sendNativeRequest,
} from "./browser_api.ts";
import {
  buildCollectionSnapshot,
  type CollectionSnapshot,
} from "./collector.ts";
import {
  processDownloadHandoff,
  type BrowserDownloadEvent,
} from "./handoff.ts";
import { extractDomLinks } from "./page_extract.ts";
import {
  buildRequest,
  cleanupPackageName,
  validateHttpUrl,
  type ControlAction,
  type Intent,
  type SubmittedLink,
  type Target,
} from "./protocol.ts";

const MENU_SEND_LINK = "jd-send-link";
const MENU_SEND_LINK_MEDIA = "jd-send-link-media";
const MENU_SEND_IMAGE = "jd-send-image";
const MENU_SEND_MEDIA = "jd-send-media";
const MENU_COLLECT_SELECTION = "jd-collect-selection";
const MENU_COLLECT_PAGE = "jd-collect-page";

const PENDING_COLLECTION_KEY = "pendingCollection";
const PENDING_HANDOFF_KEY = "pendingHandoff";

async function registerMenus(): Promise<void> {
  const api = getWebExtApi();
  await api.contextMenus.removeAll();
  api.contextMenus.create({
    id: MENU_SEND_LINK,
    title: "Send link to JDownloader LinkGrabber",
    contexts: ["link"],
  });
  api.contextMenus.create({
    id: MENU_SEND_LINK_MEDIA,
    title: "Send link as Media intent to LinkGrabber",
    contexts: ["link"],
  });
  api.contextMenus.create({
    id: MENU_SEND_IMAGE,
    title: "Send image to JDownloader LinkGrabber",
    contexts: ["image"],
  });
  api.contextMenus.create({
    id: MENU_SEND_MEDIA,
    title: "Send media to JDownloader LinkGrabber",
    contexts: ["video", "audio"],
  });
  api.contextMenus.create({
    id: MENU_COLLECT_SELECTION,
    title: "Collect selected links in JDownloader...",
    contexts: ["selection"],
  });
  api.contextMenus.create({
    id: MENU_COLLECT_PAGE,
    title: "Collect page links in JDownloader...",
    contexts: ["page"],
  });
}

async function submitSingleUrl(
  rawUrl: string,
  intent: Intent,
  pageUrl?: string
): Promise<void> {
  const normalized = validateHttpUrl(rawUrl, pageUrl);
  if (!normalized) {
    return;
  }
  const safePageUrl = pageUrl ? validateHttpUrl(pageUrl) ?? undefined : undefined;
  const req = buildRequest({
    op: "submit_links",
    items: [{ url: normalized }],
    intent,
    target: "linkgrabber",
    page_url: safePageUrl,
  });
  await sendNativeRequest(req);
}

async function openCollectorForTab(
  tabId: number,
  scope: "page" | "selection"
): Promise<CollectionSnapshot | null> {
  const api = getWebExtApi();
  const injected = await api.scripting.executeScript({
    target: { tabId },
    func: extractDomLinks,
    args: [scope],
  });
  const extracted = injected[0]?.result;
  if (!extracted) {
    return null;
  }
  const snapshot = buildCollectionSnapshot(
    extracted.items,
    extracted.pageUrl,
    extracted.pageTitle,
    scope
  );
  await api.storage.local.set({ [PENDING_COLLECTION_KEY]: snapshot });
  await api.tabs.create({ url: api.runtime.getURL("collector.html") });
  return snapshot;
}

async function handleMenuClick(
  info: Record<string, unknown>,
  tab?: Record<string, unknown>
): Promise<void> {
  const menuId = typeof info.menuItemId === "string" ? info.menuItemId : "";
  const pageUrl =
    typeof info.pageUrl === "string"
      ? info.pageUrl
      : typeof tab?.url === "string"
        ? tab.url
        : undefined;
  const tabId = typeof tab?.id === "number" ? tab.id : undefined;

  if (menuId === MENU_SEND_LINK && typeof info.linkUrl === "string") {
    await submitSingleUrl(info.linkUrl, "download", pageUrl);
  } else if (menuId === MENU_SEND_LINK_MEDIA && typeof info.linkUrl === "string") {
    await submitSingleUrl(info.linkUrl, "media", pageUrl);
  } else if (menuId === MENU_SEND_IMAGE && typeof info.srcUrl === "string") {
    await submitSingleUrl(info.srcUrl, "download", pageUrl);
  } else if (menuId === MENU_SEND_MEDIA && typeof info.srcUrl === "string") {
    await submitSingleUrl(info.srcUrl, "media", pageUrl);
  } else if (menuId === MENU_COLLECT_SELECTION && tabId !== undefined) {
    await openCollectorForTab(tabId, "selection");
  } else if (menuId === MENU_COLLECT_PAGE && tabId !== undefined) {
    await openCollectorForTab(tabId, "page");
  }
}

async function handleInternalMessage(message: unknown): Promise<unknown> {
  const api = getWebExtApi();
  if (typeof message !== "object" || message === null) {
    return { ok: false, error: "Invalid internal message" };
  }
  const msg = message as Record<string, unknown>;
  switch (msg.type) {
    case "ping":
      return sendNativeRequest(buildRequest({ op: "ping" }), api);
    case "status":
      return sendNativeRequest(buildRequest({ op: "status" }), api);
    case "control":
      return sendNativeRequest(
        buildRequest({ op: "control", command: msg.command as ControlAction }),
        api
      );
    case "submit_links": {
      const items = Array.isArray(msg.items) ? (msg.items as SubmittedLink[]) : [];
      const intent: Intent = msg.intent === "media" ? "media" : "download";
      const target: Target = msg.target === "queue" ? "queue" : "linkgrabber";
      const pkg =
        typeof msg.package === "string" && msg.package.trim() !== ""
          ? cleanupPackageName(msg.package) ?? undefined
          : undefined;
      const pageUrl =
        typeof msg.page_url === "string"
          ? validateHttpUrl(msg.page_url) ?? undefined
          : undefined;
      return sendNativeRequest(
        buildRequest({
          op: "submit_links",
          items,
          intent,
          target,
          package: pkg,
          page_url: pageUrl,
        }),
        api
      );
    }
    case "get_pending_collection": {
      const data = await api.storage.local.get(PENDING_COLLECTION_KEY);
      return { ok: true, snapshot: data[PENDING_COLLECTION_KEY] ?? null };
    }
    case "collect_active_tab": {
      const scope: "page" | "selection" =
        msg.scope === "selection" ? "selection" : "page";
      const tabs = await api.tabs.query({ active: true, currentWindow: true });
      const activeId = typeof tabs[0]?.id === "number" ? tabs[0].id : undefined;
      if (activeId === undefined) {
        return { ok: false, error: "No active tab available" };
      }
      const snapshot = await openCollectorForTab(activeId, scope);
      return { ok: snapshot !== null, snapshot };
    }
    case "get_settings": {
      const settings = await loadSettings(api);
      const hasDownloads = await api.permissions.contains({
        permissions: ["downloads"],
      });
      return { ok: true, settings, hasDownloads };
    }
    case "set_handoff_enabled": {
      const enabled = msg.enabled === true;
      if (enabled) {
        const granted = await api.permissions.request({
          permissions: ["downloads"],
        });
        if (!granted) {
          return {
            ok: false,
            error: "Downloads permission is required for opt-in transfer handoff",
          };
        }
      }
      const settings = await saveSettings({ handoffEnabled: enabled }, api);
      return { ok: true, settings };
    }
    case "confirm_pending_handoff": {
      const data = await api.storage.local.get(PENDING_HANDOFF_KEY);
      const pending = data[PENDING_HANDOFF_KEY] as BrowserDownloadEvent | undefined;
      if (!pending) {
        return { ok: false, error: "No pending download handoff" };
      }
      await api.storage.local.set({ [PENDING_HANDOFF_KEY]: null });
      const accept = msg.accept === true;
      const result = await processDownloadHandoff(pending, {
        isEnabled: async () => (await loadSettings(api)).handoffEnabled,
        hasDownloadsPermission: () =>
          api.permissions.contains({ permissions: ["downloads"] }),
        confirmHandoff: async () => accept,
        sendNative: async (req) => (await sendNativeRequest(req, api)).response,
        cancelBrowserDownload: async (id) => {
          if (api.downloads) {
            await api.downloads.cancel(id);
          }
        },
      });
      return { ok: true, result };
    }
    case "get_pending_handoff": {
      const data = await api.storage.local.get(PENDING_HANDOFF_KEY);
      return { ok: true, pending: data[PENDING_HANDOFF_KEY] ?? null };
    }
    case "attention_list": {
      const result = await sendNativeRequest(api, buildRequest({ op: "attention_list" }));
      return { ok: true, result };
    }
    case "attention_navigate": {
      const attentionId = typeof msg.attention_id === "string" ? msg.attention_id : "";
      const jobId = typeof msg.job_id === "number" ? msg.job_id : undefined;
      if (!attentionId || msg.confirmed !== true) {
        return { ok: false, error: "Explicit user confirmation and valid attention_id required" };
      }
      const result = await sendNativeRequest(
        api,
        buildRequest({
          op: "attention_navigate",
          attention_id: attentionId,
          job_id: jobId,
          confirmed: true,
        })
      );
      if (
        result.connected &&
        result.response?.ok &&
        result.response.payload.kind === "navigation"
      ) {
        const safeUrl = validateHttpUrl(result.response.payload.url);
        if (safeUrl) {
          await api.tabs.create({ url: safeUrl });
        }
      }
      return { ok: true, result };
    }
    case "attention_retry": {
      const attentionId = typeof msg.attention_id === "string" ? msg.attention_id : "";
      const jobId = typeof msg.job_id === "number" ? msg.job_id : undefined;
      if (!attentionId || msg.confirmed !== true) {
        return { ok: false, error: "Explicit user confirmation and valid attention_id required" };
      }
      const result = await sendNativeRequest(
        api,
        buildRequest({
          op: "attention_retry",
          attention_id: attentionId,
          job_id: jobId,
          confirmed: true,
        })
      );
      return { ok: true, result };
    }
    default:
      return { ok: false, error: "Unknown internal message type" };
  }
}

function attachDownloadHandoffListener(): void {
  const api = getWebExtApi();
  if (!api.downloads) {
    return;
  }
  api.downloads.onCreated.addListener((item) => {
    void (async () => {
      const settings = await loadSettings(api);
      if (!settings.handoffEnabled) {
        return;
      }
      const id = typeof item.id === "number" ? item.id : -1;
      const url = typeof item.finalUrl === "string" && item.finalUrl
        ? item.finalUrl
        : typeof item.url === "string"
          ? item.url
          : "";
      if (id < 0 || !url) {
        return;
      }
      const event: BrowserDownloadEvent = {
        id,
        url,
        filename: typeof item.filename === "string" ? item.filename : undefined,
        mime: typeof item.mime === "string" ? item.mime : undefined,
        fileSize: typeof item.fileSize === "number" ? item.fileSize : undefined,
        state: typeof item.state === "string" ? item.state : "in_progress",
      };
      await api.storage.local.set({ [PENDING_HANDOFF_KEY]: event });
    })();
  });
}

const api = getWebExtApi();
api.runtime.onInstalled.addListener(() => {
  void registerMenus();
});
api.contextMenus.onClicked.addListener((info, tab) => {
  void handleMenuClick(info, tab);
});
api.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  void handleInternalMessage(message).then(sendResponse);
  return true;
});
attachDownloadHandoffListener();
