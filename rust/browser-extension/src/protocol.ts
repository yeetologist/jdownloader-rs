export const PROTOCOL_VERSION = 1;
export const HOST_NAME = "com.jdownloader_rs.companion";
export const MAX_INBOUND_BYTES = 256 * 1024;
export const MAX_ITEMS_PER_REQUEST = 500;
export const MAX_URL_LENGTH = 4096;
export const MAX_PACKAGE_LENGTH = 160;
export const MAX_FILENAME_LENGTH = 255;

export type Intent = "download" | "media";
export type Target = "linkgrabber" | "queue";
export type Capability =
  | "linkgrabber"
  | "direct_queue"
  | "daemon_control"
  | "job_control"
  | "media_pipeline"
  | "transfer_handoff"
  | "attention_workflow";

export type ErrorCode =
  | "invalid_request"
  | "unsupported_version"
  | "unauthorized_caller"
  | "capability_unavailable"
  | "handoff_unconfirmed"
  | "replay_detected"
  | "cross_job_mismatch"
  | "host_unavailable"
  | "command_failed";

export interface Capabilities {
  supported: Capability[];
  unavailable: Capability[];
}

export interface SubmittedLink {
  url: string;
  filename?: string;
  description?: string;
  media_hint?: string;
}

export interface TransferHandoff {
  browser_download_id: number;
  confirmed: boolean;
  filename?: string;
  mime?: string;
  file_size?: number;
}

export type ControlAction =
  | { action: "pause"; job_id: number }
  | { action: "resume"; job_id: number }
  | { action: "cancel"; job_id: number }
  | { action: "daemon_stop" }
  | { action: "promote_links"; selection: string; package?: string }
  | { action: "remove_links"; selection: string };

export type RequestOp =
  | { op: "ping" }
  | { op: "status" }
  | {
      op: "submit_links";
      items: SubmittedLink[];
      intent: Intent;
      target: Target;
      package?: string;
      page_url?: string;
      handoff?: TransferHandoff;
      attention_id?: string;
      job_id?: number;
    }
  | { op: "control"; command: ControlAction }
  | { op: "attention_list" }
  | {
      op: "attention_navigate";
      attention_id: string;
      job_id?: number;
      confirmed: boolean;
    }
  | {
      op: "attention_retry";
      attention_id: string;
      job_id?: number;
      confirmed: boolean;
    };

export interface RequestEnvelope {
  version: number;
  id: string;
  request: RequestOp;
}

export interface ItemRejection {
  url: string;
  reason: string;
}

export interface SubmitOutcome {
  accepted: boolean;
  accepted_count: number;
  duplicate_count: number;
  intent: Intent;
  target: Target;
  package?: string;
  rejected?: ItemRejection[];
  handoff_download_id?: number;
  notice?: string;
}

export interface JobSummary {
  id: number;
  state: string;
  output: string;
}

export interface GrabbedLink {
  id: number;
  url: string;
}

export interface StatusReport {
  daemon_state: string;
  jobs: JobSummary[];
  grabbed_links: GrabbedLink[];
  raw_status: string;
}

export interface ControlOutcome {
  applied: boolean;
  message: string;
}

export interface AttentionEntry {
  id: string;
  job_id?: number;
  provider: string;
  source_url: string;
  detection: string;
  workflow: string;
  reason: string;
  limitation?: string;
  retry_after_ms?: number;
}

export interface AttentionReport {
  pending: number;
  downloads: number;
  links: number;
  items: AttentionEntry[];
}

export interface NavigationTarget {
  attention_id: string;
  job_id?: number;
  url: string;
  limitation?: string;
}

export type ResponsePayload =
  | { kind: "pong"; host_version: string; capabilities: Capabilities }
  | ({ kind: "submitted" } & SubmitOutcome)
  | ({ kind: "status" } & StatusReport)
  | ({ kind: "controlled" } & ControlOutcome)
  | ({ kind: "attention" } & AttentionReport)
  | ({ kind: "navigation" } & NavigationTarget)
  | { kind: "error"; code: ErrorCode; message: string };

export interface ResponseEnvelope {
  version: number;
  id: string;
  ok: boolean;
  payload: ResponsePayload;
}

let requestCounter = 0;

export function nextRequestId(prefix = "req"): string {
  requestCounter += 1;
  return `${prefix}-${Date.now().toString(36)}-${requestCounter}`;
}

export function buildRequest(op: RequestOp, id?: string): RequestEnvelope {
  return {
    version: PROTOCOL_VERSION,
    id: id ?? nextRequestId(op.op),
    request: op,
  };
}

export function validateHttpUrl(raw: string, base?: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > MAX_URL_LENGTH) {
    return null;
  }
  if (/[\u0000-\u001f\u007f\s]/.test(trimmed)) {
    return null;
  }
  let parsed: URL;
  try {
    parsed = base ? new URL(trimmed, base) : new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return null;
  }
  if (!parsed.hostname || parsed.username !== "" || parsed.password !== "") {
    return null;
  }
  const normalized = parsed.toString();
  if (normalized.length > MAX_URL_LENGTH) {
    return null;
  }
  return normalized;
}

export function cleanupPackageName(raw: string): string | null {
  let value = raw.trim();
  value = value.replace(/\s+-\s+[a-z0-9-]+\.[a-z]{2,3}$/, "").trim();
  if (!value || value.length > MAX_PACKAGE_LENGTH) {
    return null;
  }
  if (value === "." || value === ".." || value.includes("..")) {
    return null;
  }
  if (/[\u0000-\u001f\u007f/\\:*?"<>|]/.test(value)) {
    return null;
  }
  return value;
}

export function hasCapability(
  capabilities: Capabilities | null | undefined,
  capability: Capability
): boolean {
  if (!capabilities) {
    return false;
  }
  return capabilities.supported.includes(capability);
}

export function isValidResponseEnvelope(value: unknown): value is ResponseEnvelope {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const candidate = value as Record<string, unknown>;
  return (
    candidate.version === PROTOCOL_VERSION &&
    typeof candidate.id === "string" &&
    typeof candidate.ok === "boolean" &&
    typeof candidate.payload === "object" &&
    candidate.payload !== null &&
    typeof (candidate.payload as Record<string, unknown>).kind === "string"
  );
}

export function validateAttentionId(raw: string): boolean {
  return /^(?:job|link):[1-9][0-9]*$/.test(raw.trim());
}
