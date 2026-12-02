import { useEffect, useState } from "react";
import { Loader2 } from "lucide-react";
import { Modal } from "@/components/ui/modal";
import { EnvironmentOsIcon } from "@/components/shared/environment-os-icon";
import { useEnvironmentStore } from "@/stores/environment-store";
import { useDeviceInstallStore, subscribeDeviceInstallPolling, type InstallPreview } from "@/stores/device-install-store";
import { transport } from "@/lib/transport";
import { parseError } from "@/lib/error-types";
import type { GroupedExtension } from "@/lib/types";

export function DeviceInstallTargets({group, detailed = false}: {group: GroupedExtension; detailed?: boolean}) {
  const data = useEnvironmentStore(s => s.data);
  const {deployments, agentJobs, presence, loaded, error: inventoryError, refresh, command} = useDeviceInstallStore();
  const [mode, setMode] = useState<"queue" | "direct">(group.kind === "mcp" ? "queue" : "direct");
  const [target, setTarget] = useState("");
  const [agent, setAgent] = useState("");
  const [installer, setInstaller] = useState("");
  const [keepSynced, setKeepSynced] = useState(true);
  const [override, setOverride] = useState("");
  const [preview, setPreview] = useState<InstallPreview | null>(null);
  const [checking, setChecking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const source = group.instances.find(i => !i.environment_id || i.environment_id === "local");
  const envs = data?.registry.environments ?? [];
  const destination = envs.find(e => e.id === target);
  const installed = deployments.filter(d => group.instances.some(i => i.id === d.extension_id));
  const deployment = installed.find(d => d.environment === target);
  const agents = [...new Set((data?.registry.catalog ?? []).filter(c => c.environment === target && c.enabled && c.home_enabled !== false && c.detected).map(c => c.name))];
  const currentAgents = [...new Set(group.instances.flatMap(i => i.agents ?? group.agents ?? []))];
  const defaultAgent = currentAgents.length > 1 ? "all" : currentAgents.find(a => agents.includes(a)) ?? agents[0] ?? "";
  const chosenAgent = agent === "all" || agents.includes(agent) ? agent : defaultAgent;
  const selectedAgents = chosenAgent === "all" ? agents : chosenAgent ? [chosenAgent] : [];
  const selectionKey = selectedAgents.join(",");
  const installers: string[] = agents.filter(a => a === "codex" || a === "claude");
  const chosenInstaller = installers.includes(installer) ? installer : installers.includes(chosenAgent) ? chosenAgent : installers[0] ?? "";
  const queued = agentJobs.filter(j => j.environment === target && group.instances.some(i => i.id === j.extension_id));
  const targetPresence = presence.find(p => p.environment === target);
  const globalCopies = targetPresence?.entries.filter(p => p.kind === group.kind && p.name === group.name) ?? [];
  const configured = queued.some(j => j.status === "configured") || globalCopies.length > 0;
  const queuePending = queued.some(j => j.status === "queued" || j.status === "claimed");
  useEffect(() => source ? subscribeDeviceInstallPolling() : undefined, [source?.id]);
  useEffect(() => { if (source) void refresh(); }, [data, source?.id, refresh]);
  useEffect(() => {
    setPreview(null); setError(""); setChecking(false);
    if (!target || !source || !chosenAgent || deployment || mode !== "direct") return;
    let active = true;
    setChecking(true);
    Promise.all(selectedAgents.map(a => transport<InstallPreview>("extension_device_install", {req:{action:"preview",extension_id:source.id,environment:target,agent:a,command_override:override || undefined}})))
      .then(values => { if (active) setPreview({...values[0], supported: values.every(v => v.supported), reason: values.filter(v => v.reason).map(v => v.reason).join("; "), warnings: [...new Set(values.flatMap(v => v.warnings))], requires_command_override: values.some(v => v.requires_command_override)}); })
      .catch(e => { if (active) setError(parseError(e).message); })
      .finally(() => { if (active) setChecking(false); });
    return () => { active = false; };
  }, [target, source?.id, selectionKey, override, deployment?.id, mode]);
  const open = (id: string) => {setTarget(id);setMode(group.kind === "mcp" ? "queue" : "direct");setAgent("");setInstaller("");setKeepSynced(true);setOverride("");setError("");void refresh();};
  return <span className={detailed ? "block space-y-2" : "inline-flex gap-2"} onClick={e => e.stopPropagation()}>
    {detailed && <span className="block text-xs font-semibold uppercase text-muted-foreground">Install on device</span>}
    {envs.filter(e => group.instances.some(i => (i.environment_id ?? "local") === e.id) || e.connection?.type === "peer").map(e => {
      const record = installed.find(d => d.environment === e.id);
      const job = agentJobs.find(j => j.environment === e.id && j.status === "configured" && group.instances.some(i => i.id === j.extension_id));
      const snapshot = presence.find(p => p.environment === e.id);
      const copies = snapshot?.entries.filter(p => p.kind === group.kind && p.name === group.name) ?? [];
      const present = copies.length > 0 || !!job || !!record?.accepted || group.instances.some(i => (i.environment_id ?? "local") === e.id);
      const label = `${e.machine} / ${e.name} · ${record?.error ? record.error : present ? record ? record.keep_synced ? "Installed · keep synchronized" : "Installed · independent copy" : copies.length ? `Installed globally · ${copies.map(p => p.agent + (p.enabled ? "" : " (disabled)")).join(", ")} · synchronization not verified` : job ? "Installed · synchronization not verified" : "Installed" : record ? `Installation ${record.status}` : loaded ? snapshot && !snapshot.error ? "Not installed · click to check installation" : "Installation unknown · click to refresh" : "Checking installation status"}`;
      return <button type="button" key={e.id} aria-label={label} title={label} disabled={!source || (present && !record && !job && !copies.length) || !loaded}
        className={`${detailed ? "mr-2 inline-flex items-center gap-2 rounded border border-border px-2 py-1 text-xs" : "inline-flex"} ${record?.error ? "text-warning" : present ? "text-[var(--trust-safe)]" : "text-muted-foreground opacity-45 hover:opacity-100"}`}
        onClick={() => open(e.id)}><EnvironmentOsIcon os={e.os} />{detailed && `${e.machine} / ${e.name}`}</button>;
    })}
    {detailed && inventoryError && <span role="alert" className="block text-xs text-destructive">{inventoryError}</span>}
    {target && destination && <Modal ariaLabel={`Install on ${destination.name}`} onClose={() => setTarget("")} busy={busy}>
      <div className="min-h-0 space-y-4 overflow-y-auto p-5">
        <h2 className="text-lg font-semibold">{deployment?.accepted || configured ? "Installed on" : "Install on"} {destination.machine} / {destination.name}</h2>
        <p className="text-sm">{group.name} · {group.kind}</p>
        {globalCopies.length > 0 && <p role="status" className="text-sm text-[var(--trust-safe)]">Already installed globally in {globalCopies.map(p => p.agent + (p.enabled ? "" : " (disabled)")).join(", ")}. Synchronization has not been verified.</p>}
        {targetPresence?.error && <p role="status" className="text-xs text-muted-foreground">Installation status unavailable. Refresh when the target device is reachable.</p>}
        {deployment ? <>
          <p className="text-xs text-muted-foreground">{deployment.agent} · {deployment.status}</p>
          {deployment.error && <p role="alert" className="text-xs text-warning">{deployment.error}</p>}
          <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={deployment.keep_synced} disabled={busy} onChange={async e => {
            setBusy(true);setError("");
            try {await command({action:"set_sync",id:deployment.id,keep_synced:e.target.checked});}
            catch (e) {setError(parseError(e).message);} finally {setBusy(false);}
          }} />Keep synchronized</label>
          {!deployment.accepted && <button type="button" disabled={busy} className="rounded border border-border px-3 py-2 text-xs" onClick={async () => {
            setBusy(true);setError("");
            try {await command({action:"install",extension_id:deployment.extension_id,environment:target,agent:deployment.agent,keep_synced:deployment.keep_synced,command_override:override || undefined});}
            catch (e) {setError(parseError(e).message);} finally {setBusy(false);}
          }}>{busy ? "Retrying…" : "Retry installation"}</button>}
          <p className="text-xs text-muted-foreground">Turning this off leaves the installed copy in place and stops future updates.</p>
        </> : <>
          {group.kind === "mcp" && <fieldset className="flex gap-4 text-sm" disabled={busy}>
            <legend className="mb-2 font-medium">Installation method</legend>
            <label className="flex items-center gap-2"><input type="radio" name={`install-method-${group.groupKey ?? group.name}`} checked={mode === "queue"} onChange={() => setMode("queue")} />Queue with an agent</label>
            <label className="flex items-center gap-2"><input type="radio" name={`install-method-${group.groupKey ?? group.name}`} checked={mode === "direct"} onChange={() => setMode("direct")} />Install directly</label>
          </fieldset>}
          <label className="block text-sm">Target agent<select aria-label="Target agent" className="mt-1 block w-full rounded border border-border bg-background p-2" value={chosenAgent} disabled={busy} onChange={e => setAgent(e.target.value)}>
            {!agents.length && <option value="">No available agents detected</option>}
            {agents.length > 0 && <option value="all">All</option>}
            {agents.map(a => <option key={a} value={a}>{a}</option>)}
          </select></label>
          <p className="text-xs text-muted-foreground">Installs into the target agent’s global configuration.</p>
        {!deployment && group.kind === "mcp" && mode === "queue" && !configured && <div className="space-y-2 border-t border-border pt-3">
          <label className="block text-sm">Agent performing installation<select aria-label="Agent performing installation" className="mt-1 block w-full rounded border border-border bg-background p-2" value={chosenInstaller} disabled={busy} onChange={e => setInstaller(e.target.value)}>
            {!installers.length && <option value="">No supported installer detected</option>}
            {installers.map(a => <option key={a} value={a}>{a}</option>)}
          </select></label>
          <p className="text-xs text-muted-foreground">Place a one-time request in this agent’s startup instructions on the target device. Open a new session there. The agent will ask once whether now is a good time. Declining leaves the request queued; after an agreed attempt, the agent removes it.</p>
          <button type="button" className="rounded border border-border px-3 py-2 text-xs disabled:opacity-40" disabled={busy || queuePending || !source || !chosenInstaller || !selectedAgents.length} onClick={async () => {
            if (!source) return;
            setBusy(true);setError("");
            try {await command({action:"queue",extension_id:source.id,environment:target,installer:chosenInstaller,agents:selectedAgents});}
            catch(e){setError(parseError(e).message);} finally{setBusy(false);}
          }}>Queue install for next agent session</button>
        </div>}
          {mode === "direct" && <>
          {group.kind === "mcp" && <label className="block text-sm">Executable on target (if different)<input aria-label="Executable on target" value={override} onChange={e => setOverride(e.target.value)} disabled={busy} placeholder="Use the destination machine’s executable path" className="mt-1 block w-full rounded border border-border bg-background p-2 text-xs" /></label>}
          <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={keepSynced} onChange={e => setKeepSynced(e.target.checked)} disabled={busy} />Keep synchronized</label>
          <p className="text-xs text-muted-foreground">Future source changes update this copy. Conflicting destination changes need attention; they won’t be silently overwritten.</p>
          {checking && <p role="status" className="flex items-center gap-2 text-xs"><Loader2 size={14} className="animate-spin" />Checking destination…</p>}
          {preview?.reason && <p className="text-xs text-warning">{preview.reason}</p>}
          {preview?.warnings.map(w => <p key={w} className="text-xs text-warning">{w}</p>)}
          <button type="button" disabled={busy || checking || !preview?.supported || !chosenAgent || (preview.requires_command_override && !override.trim())} className="rounded bg-primary px-3 py-2 text-xs text-primary-foreground disabled:opacity-40" onClick={async () => {
            if (!source) return;
            setBusy(true);setError("");
            try {for (const a of selectedAgents) await command({action:"install",extension_id:source.id,environment:target,agent:a,keep_synced:keepSynced,command_override:override || undefined});}
            catch (e) {setError(parseError(e).message);} finally {setBusy(false);}
          }}>{busy ? "Installing…" : "Install on target"}</button>
          </>}
        </>}
        {queued.map(job => <div key={job.id} className="space-y-2 rounded border border-border p-3 text-xs">
          {job.status === "queued" && <div role="status" className="space-y-2"><p className="font-semibold">Installation queued on {destination.machine}.</p><p>On that device, open a new {job.installer} session and send a message. The agent will ask once this session whether now is a good time to install.</p><p>Say yes to start an attempt, or not now to leave it queued for another session. After an agreed attempt, the agent removes the startup request. Return here and refresh the status. If cleanup is blocked, use Cancel request to remove it.</p></div>}
          <p>Agent install: {job.status} · {job.installer} → {job.agents.join(", ")}</p>
          {job.outcome && <p>{job.outcome}</p>}
          {job.status === "claimed" && <p>This request has been claimed. Retry only after its agent session has stopped; cancellation does not stop work already running.</p>}
          <button type="button" disabled={busy} onClick={() => void refresh()}>Refresh request status</button>
          {["failed","claimed","cancelled","attempted"].includes(job.status) && <button type="button" disabled={busy} className="ml-3" onClick={async () => {
            setBusy(true);setError("");try{await command({action:"queue_retry",id:job.id});}catch(e){setError(parseError(e).message);}finally{setBusy(false);}
          }}>Retry request</button>}
          {["queued","claimed"].includes(job.status) && <button type="button" disabled={busy} className="ml-3" onClick={async () => {
            setBusy(true);setError("");try{await command({action:"queue_cancel",id:job.id});}catch(e){setError(parseError(e).message);}finally{setBusy(false);}
          }}>Cancel request</button>}
        </div>)}
        {error && <p role="alert" className="text-xs text-destructive">{error}</p>}
        <button type="button" className="block text-xs text-muted-foreground" disabled={busy} onClick={() => setTarget("")}>Close</button>
      </div>
    </Modal>}
  </span>;
}
