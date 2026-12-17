import {
  buildRequest,
  validateHttpUrl,
  type RequestEnvelope,
  type ResponseEnvelope,
} from "./protocol.ts";

export interface BrowserDownloadEvent {
  id: number;
  url: string;
  filename?: string;
  mime?: string;
  fileSize?: number;
  state?: string;
}

export interface HandoffEnvironment {
  isEnabled: () => Promise<boolean>;
  hasDownloadsPermission: () => Promise<boolean>;
  confirmHandoff: (item: BrowserDownloadEvent) => Promise<boolean>;
  sendNative: (request: RequestEnvelope) => Promise<ResponseEnvelope | null>;
  cancelBrowserDownload: (downloadId: number) => Promise<void>;
}

export type HandoffResult =
  | { status: "skipped"; reason: string }
  | { status: "declined"; reason: string }
  | { status: "fallback"; reason: string }
  | { status: "handed_off"; downloadId: number };

export function isReliableHandoffUrl(raw: string): string | null {
  const normalized = validateHttpUrl(raw);
  if (!normalized) {
    return null;
  }
  const parsed = new URL(normalized);
  if (parsed.search !== "" || parsed.hash !== "") {
    return null;
  }
  return normalized;
}

export async function processDownloadHandoff(
  event: BrowserDownloadEvent,
  env: HandoffEnvironment
): Promise<HandoffResult> {
  if (!(await env.isEnabled())) {
    return { status: "skipped", reason: "transfer handoff is disabled" };
  }
  if (!(await env.hasDownloadsPermission())) {
    return { status: "skipped", reason: "downloads permission not granted" };
  }
  if (event.state && event.state !== "in_progress") {
    return { status: "skipped", reason: `download state is ${event.state}` };
  }
  const reliableUrl = isReliableHandoffUrl(event.url);
  if (!reliableUrl) {
    return {
      status: "skipped",
      reason: "URL is not eligible for reliable direct queue handoff",
    };
  }
  const confirmed = await env.confirmHandoff(event);
  if (!confirmed) {
    return { status: "declined", reason: "user declined transfer handoff" };
  }
  const request = buildRequest({
    op: "submit_links",
    items: [
      {
        url: reliableUrl,
        filename: event.filename || undefined,
      },
    ],
    intent: "download",
    target: "queue",
    handoff: {
      browser_download_id: event.id,
      confirmed: true,
      filename: event.filename || undefined,
      mime: event.mime || undefined,
      file_size:
        typeof event.fileSize === "number" && event.fileSize >= 0
          ? event.fileSize
          : undefined,
    },
  });
  let response: ResponseEnvelope | null;
  try {
    response = await env.sendNative(request);
  } catch {
    return {
      status: "fallback",
      reason: "native messaging host disconnected; kept browser download",
    };
  }
  if (
    !response ||
    !response.ok ||
    response.payload.kind !== "submitted" ||
    !response.payload.accepted ||
    response.payload.handoff_download_id !== event.id
  ) {
    return {
      status: "fallback",
      reason: "application did not accept transfer; kept browser download",
    };
  }
  await env.cancelBrowserDownload(event.id);
  return { status: "handed_off", downloadId: event.id };
}
