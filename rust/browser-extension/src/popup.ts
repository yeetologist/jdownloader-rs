import { getWebExtApi, type HostCallResult } from "./browser_api.ts";
import { hasCapability, type AttentionReport, type Capabilities, type ControlAction } from "./protocol.ts";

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

function renderStatus(
  ping: HostCallResult,
  status: HostCallResult | null
): void {
  const connEl = byId<HTMLElement>("connection-status");
  const capEl = byId<HTMLElement>("capability-note");
  const daemonEl = byId<HTMLElement>("daemon-state");
  const grabbedEl = byId<HTMLElement>("grabbed-count");
  const jobsEl = byId<HTMLElement>("jobs-list");
  const stopDaemonBtn = byId<HTMLButtonElement>("btn-stop-daemon");

  if (!ping.connected || !ping.response || !ping.response.ok || ping.response.payload.kind !== "pong") {
    connEl.textContent = `Disconnected: ${ping.error ?? "Native Messaging host unavailable"}`;
    connEl.className = "badge badge-error";
    capEl.textContent =
      "Install the user-level Native Messaging host manifest for your browser (see install/INSTALL.md).";
    daemonEl.textContent = "unavailable";
    grabbedEl.textContent = "0";
    jobsEl.replaceChildren();
    stopDaemonBtn.disabled = true;
    return;
  }

  const { host_version, capabilities } = ping.response.payload;
  connEl.textContent = `Connected (host v${host_version})`;
  connEl.className = "badge badge-ok";
  capEl.textContent = formatCapabilitiesNote(capabilities);

  if (!status || !status.connected || !status.response || !status.response.ok || status.response.payload.kind !== "status") {
    daemonEl.textContent = "error";
    stopDaemonBtn.disabled = true;
    return;
  }

  const report = status.response.payload;
  daemonEl.textContent = report.daemon_state;
  grabbedEl.textContent = String(report.grabbed_links.length);
  stopDaemonBtn.disabled = report.daemon_state !== "running";

  jobsEl.replaceChildren();
  if (report.jobs.length === 0) {
    const empty = document.createElement("li");
    empty.className = "muted";
    empty.textContent = "No queued jobs.";
    jobsEl.appendChild(empty);
    return;
  }

  for (const job of report.jobs) {
    const li = document.createElement("li");
    li.className = "job-row";

    const info = document.createElement("div");
    info.className = "job-info";
    info.textContent = `#${job.id} [${job.state}] ${job.output}`;

    const actions = document.createElement("div");
    actions.className = "job-actions";

    const pauseBtn = makeControlButton("Pause", { action: "pause", job_id: job.id });
    const resumeBtn = makeControlButton("Resume", { action: "resume", job_id: job.id });
    const cancelBtn = makeControlButton("Cancel", { action: "cancel", job_id: job.id });

    actions.append(pauseBtn, resumeBtn, cancelBtn);
    li.append(info, actions);
    jobsEl.appendChild(li);
  }
}

function formatCapabilitiesNote(capabilities: Capabilities): string {
  if (hasCapability(capabilities, "media_pipeline")) {
    return "Core supports LinkGrabber, Queue, Daemon controls, and Media pipeline.";
  }
  return "Core supports LinkGrabber, Queue, and Daemon controls. Native media pipeline is not installed in this core build.";
}

function makeControlButton(label: string, command: ControlAction): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "btn-small";
  btn.textContent = label;
  btn.addEventListener("click", () => {
    void (async () => {
      await rpc({ type: "control", command });
      await refreshAll();
    })();
  });
  return btn;
}

async function refreshHandoffBanner(): Promise<void> {
  const banner = byId<HTMLElement>("pending-handoff");
  const text = byId<HTMLElement>("pending-handoff-text");
  const resp = await rpc<{ ok: boolean; pending: { id: number; url: string; filename?: string } | null }>({
    type: "get_pending_handoff",
  });
  if (!resp.pending) {
    banner.hidden = true;
    return;
  }
  banner.hidden = false;
  text.textContent = `Hand off browser download #${resp.pending.id} (${resp.pending.filename ?? resp.pending.url}) to JDownloader? Browser download stays active until JDownloader accepts it.`;
}

async function refreshSettings(): Promise<void> {
  const toggle = byId<HTMLInputElement>("toggle-handoff");
  const note = byId<HTMLElement>("handoff-note");
  const resp = await rpc<{
    ok: boolean;
    settings: { handoffEnabled: boolean };
    hasDownloads: boolean;
  }>({ type: "get_settings" });
  toggle.checked = resp.settings.handoffEnabled;
  note.textContent = resp.hasDownloads
    ? "Opt-in transfer handoff requires confirmation and never cancels before host acceptance."
    : "Disabled by default. Enabling requests optional downloads permission.";
}

function renderAttention(result: HostCallResult | null): void {
  const section = byId<HTMLElement>("attention-section");
  const countEl = byId<HTMLElement>("attention-count");
  const listEl = byId<HTMLElement>("attention-list");
  if (
    !result ||
    !result.connected ||
    !result.response ||
    !result.response.ok ||
    result.response.payload.kind !== "attention"
  ) {
    section.hidden = true;
    return;
  }
  const report: AttentionReport = result.response.payload;
  countEl.textContent = String(report.pending);
  listEl.replaceChildren();
  section.hidden = report.items.length === 0;
  for (const item of report.items) {
    const li = document.createElement("li");
    li.className = "job-row";
    const info = document.createElement("div");
    info.className = "job-info";
    info.textContent = `${item.id} [${item.detection}] ${item.reason}`;
    const actions = document.createElement("div");
    actions.className = "job-actions";
    const openBtn = document.createElement("button");
    openBtn.type = "button";
    openBtn.className = "btn-small";
    openBtn.textContent = "Open Page";
    openBtn.addEventListener("click", () => {
      void rpc({
        type: "attention_navigate",
        attention_id: item.id,
        job_id: item.job_id,
        confirmed: true,
      });
    });
    const retryBtn = document.createElement("button");
    retryBtn.type = "button";
    retryBtn.className = "btn-small";
    retryBtn.textContent = "Notify Retry";
    retryBtn.addEventListener("click", () => {
      void (async () => {
        await rpc({
          type: "attention_retry",
          attention_id: item.id,
          job_id: item.job_id,
          confirmed: true,
        });
        await refreshAll();
      })();
    });
    actions.append(openBtn, retryBtn);
    li.append(info, actions);
    listEl.appendChild(li);
  }
}

async function refreshAll(): Promise<void> {
  const ping = await rpc<HostCallResult>({ type: "ping" });
  const status = ping.connected
    ? await rpc<HostCallResult>({ type: "status" })
    : null;
  renderStatus(ping, status);
  const att = ping.connected
    ? await rpc<{ ok: boolean; result: HostCallResult }>({ type: "attention_list" })
    : null;
  renderAttention(att && att.ok ? att.result : null);
  await refreshSettings();
  await refreshHandoffBanner();
}

function init(): void {
  byId<HTMLButtonElement>("btn-refresh").addEventListener("click", () => {
    void refreshAll();
  });
  byId<HTMLButtonElement>("btn-collect-page").addEventListener("click", () => {
    void rpc({ type: "collect_active_tab", scope: "page" });
  });
  byId<HTMLButtonElement>("btn-collect-selection").addEventListener("click", () => {
    void rpc({ type: "collect_active_tab", scope: "selection" });
  });
  byId<HTMLButtonElement>("btn-stop-daemon").addEventListener("click", () => {
    void (async () => {
      await rpc({ type: "control", command: { action: "daemon_stop" } });
      await refreshAll();
    })();
  });
  byId<HTMLInputElement>("toggle-handoff").addEventListener("change", (event) => {
    const input = event.currentTarget as HTMLInputElement;
    void (async () => {
      const result = await rpc<{ ok: boolean; error?: string }>({
        type: "set_handoff_enabled",
        enabled: input.checked,
      });
      if (!result.ok) {
        input.checked = false;
        byId<HTMLElement>("handoff-note").textContent =
          result.error ?? "Could not update transfer handoff setting.";
      } else {
        await refreshSettings();
      }
    })();
  });
  byId<HTMLButtonElement>("btn-handoff-confirm").addEventListener("click", () => {
    void (async () => {
      await rpc({ type: "confirm_pending_handoff", accept: true });
      await refreshAll();
    })();
  });
  byId<HTMLButtonElement>("btn-handoff-decline").addEventListener("click", () => {
    void (async () => {
      await rpc({ type: "confirm_pending_handoff", accept: false });
      await refreshAll();
    })();
  });
  void refreshAll();
}

document.addEventListener("DOMContentLoaded", init);
