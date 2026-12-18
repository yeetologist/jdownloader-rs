import {
  HOST_NAME,
  isValidResponseEnvelope,
  type RequestEnvelope,
  type ResponseEnvelope,
} from "./protocol.ts";

export interface ExtensionSettings {
  handoffEnabled: boolean;
  defaultPackage: string;
}

export const DEFAULT_SETTINGS: ExtensionSettings = {
  handoffEnabled: false,
  defaultPackage: "",
};

export interface HostCallResult {
  connected: boolean;
  response: ResponseEnvelope | null;
  error?: string;
}

interface WebExtRuntime {
  sendNativeMessage: (
    hostName: string,
    message: unknown
  ) => Promise<unknown>;
  sendMessage: (message: unknown) => Promise<unknown>;
  onMessage: {
    addListener: (
      listener: (
        message: unknown,
        sender: unknown,
        sendResponse: (response: unknown) => void
      ) => boolean | void
    ) => void;
  };
  onInstalled: {
    addListener: (listener: () => void) => void;
  };
  getURL: (path: string) => string;
  lastError?: { message?: string };
}

interface WebExtApi {
  runtime: WebExtRuntime;
  contextMenus: {
    removeAll: () => Promise<void>;
    create: (options: Record<string, unknown>) => void;
    onClicked: {
      addListener: (listener: (info: Record<string, unknown>, tab?: Record<string, unknown>) => void) => void;
    };
  };
  tabs: {
    create: (options: { url: string }) => Promise<Record<string, unknown>>;
    query: (options: { active: boolean; currentWindow: boolean }) => Promise<Array<Record<string, unknown>>>;
  };
  scripting: {
    executeScript: <T>(options: {
      target: { tabId: number };
      func: (scope: "page" | "selection") => T;
      args: ["page" | "selection"];
    }) => Promise<Array<{ result?: T }>>;
  };
  storage: {
    local: {
      get: (keys: string | string[]) => Promise<Record<string, unknown>>;
      set: (items: Record<string, unknown>) => Promise<void>;
    };
  };
  permissions: {
    contains: (perms: { permissions: string[] }) => Promise<boolean>;
    request: (perms: { permissions: string[] }) => Promise<boolean>;
  };
  downloads?: {
    onCreated: {
      addListener: (listener: (item: Record<string, unknown>) => void) => void;
    };
    cancel: (downloadId: number) => Promise<void>;
  };
}

export function getWebExtApi(): WebExtApi {
  const g = globalThis as unknown as { browser?: WebExtApi; chrome?: WebExtApi };
  const api = g.browser ?? g.chrome;
  if (!api) {
    throw new Error("WebExtension API is unavailable in this environment");
  }
  return api;
}

export async function sendNativeRequest(
  request: RequestEnvelope,
  api: WebExtApi = getWebExtApi()
): Promise<HostCallResult> {
  try {
    const raw = await api.runtime.sendNativeMessage(HOST_NAME, request);
    if (!isValidResponseEnvelope(raw)) {
      return {
        connected: false,
        response: null,
        error: "Malformed response received from Native Messaging host",
      };
    }
    return { connected: true, response: raw };
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    return {
      connected: false,
      response: null,
      error: message || "Native Messaging host is disconnected",
    };
  }
}

export async function loadSettings(
  api: WebExtApi = getWebExtApi()
): Promise<ExtensionSettings> {
  const stored = await api.storage.local.get(["handoffEnabled", "defaultPackage"]);
  return {
    handoffEnabled: stored.handoffEnabled === true,
    defaultPackage:
      typeof stored.defaultPackage === "string" ? stored.defaultPackage : "",
  };
}

export async function saveSettings(
  patch: Partial<ExtensionSettings>,
  api: WebExtApi = getWebExtApi()
): Promise<ExtensionSettings> {
  const current = await loadSettings(api);
  const next: ExtensionSettings = {
    handoffEnabled:
      typeof patch.handoffEnabled === "boolean"
        ? patch.handoffEnabled
        : current.handoffEnabled,
    defaultPackage:
      typeof patch.defaultPackage === "string"
        ? patch.defaultPackage
        : current.defaultPackage,
  };
  await api.storage.local.set({
    handoffEnabled: next.handoffEnabled,
    defaultPackage: next.defaultPackage,
  });
  return next;
}
