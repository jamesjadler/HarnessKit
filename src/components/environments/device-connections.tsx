import { Copy, Link2, Loader2, Monitor, ShieldCheck, Unplug } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { transport } from "@/lib/transport";
import { parseError } from "@/lib/error-types";
import { useEnvironmentStore } from "@/stores/environment-store";

interface Device { id: string; name: string; address: string; error?: string | null }
interface PeerStatus {
  address: string | null;
  error: string | null;
  candidates: Device[];
  peers: Device[];
  excluded: string[];
  invitation: { code: string; seconds: number } | null;
}
const button = "inline-flex items-center justify-center gap-2 rounded-md border border-border px-3 py-2 text-xs hover:bg-accent disabled:opacity-40";
export function DeviceConnections() {
  const [status, setStatus] = useState<PeerStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [selected, setSelected] = useState("");
  const [code, setCode] = useState("");
  const [copied, setCopied] = useState(false);
  const [revoke, setRevoke] = useState<Device | null>(null);
  const pending = useRef(false);
  const mounted = useRef(true);
  const environmentData = useEnvironmentStore(s => s.data);
  const envs = environmentData?.registry.environments ?? [];
  const command = useEnvironmentStore(s => s.command);
  const run = useCallback(async (req: Record<string, unknown>) => {
    if (pending.current) return;
    pending.current = true;
    const polling = req.action === "status";
    if (!polling) { setBusy(String(req.action)); setError(null); }
    try {
      const next = await transport<PeerStatus>("peer_command", { req });
      if (mounted.current && next?.peers) {
        setStatus(next);
        if (!polling) void command({ action: "overview" }).catch(() => {});
      }
    } catch (e) {
      if (mounted.current) setError(parseError(e).message);
    } finally {
      pending.current = false;
      if (mounted.current && !polling) setBusy(null);
    }
  }, [command]);
  useEffect(() => {
    mounted.current = true;
    void run({ action: "status" });
    const timer = setInterval(() => void run({ action: "status" }), 3000);
    return () => { mounted.current = false; clearInterval(timer); };
  }, [run]);
  const candidates = status?.candidates.filter(c => !status.peers.some(p => p.id === c.id)) ?? [];
  const target = candidates.find(c => c.id === selected) ?? candidates[0];
  const sharing = envs.filter(e => ["local", "wsl", "peer"].includes(e.connection?.type ?? "local"));
  return <section className="rounded-xl border border-primary/25 bg-primary/5 p-4 space-y-4" aria-label="Device connections">
    <div className="flex items-start gap-3">
      <Link2 size={20} className="mt-0.5 text-primary" />
      <div className="flex-1">
        <h3 className="text-sm font-semibold">Connect HarnessKit devices</h3>
        <p className="mt-1 text-xs text-muted-foreground">Open HarnessKit on both devices to pair. Devices appear automatically over Tailscale. After pairing, close the windows and synchronization continues in the background.</p>
      </div>
      <span className="flex items-center gap-1 text-xs text-muted-foreground"><ShieldCheck size={14} /> Tailscale</span>
    </div>
    {(error || status?.error) && <p role="alert" className="rounded-md border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-500">{error ?? status?.error}</p>}
    <div className="grid gap-3 md:grid-cols-2">
      <div className="rounded-lg border border-border bg-background/60 p-3 space-y-3">
        <h4 className="text-xs font-semibold">Show a code on this device</h4>
        {status?.invitation ? <>
          <div className="flex items-center gap-2">
            <output aria-label="This device’s pairing code" className="font-mono text-xl tracking-wider text-primary">{status.invitation.code}</output>
            <button className="p-1.5 text-muted-foreground hover:text-foreground" aria-label="Copy device code" onClick={async () => {
              try { await navigator.clipboard.writeText(status.invitation!.code); setCopied(true); } catch { setError("Copy unavailable. Enter the displayed code on the other device."); }
            }}><Copy size={15} /></button>
          </div>
          <p className="text-xs text-muted-foreground">{copied ? "Copied. " : ""}Expires in {Math.ceil(status.invitation.seconds / 60)} min · works once.</p>
          <button className={button} disabled={!!busy} onClick={() => void run({ action: "cancel" })}>Cancel code</button>
        </> : <button className={button} disabled={!!busy || !status?.address} onClick={() => { setCopied(false); void run({ action: "generate" }); }}>
          {busy === "generate" && <Loader2 size={14} className="animate-spin" />} Generate device code
        </button>}
      </div>
      <form className="rounded-lg border border-border bg-background/60 p-3 space-y-3" onSubmit={async e => {
        e.preventDefault();
        if (!target) return;
        await run({ action: "pair", device: target.id, address: target.address, code });
        setCode("");
      }}>
        <h4 className="text-xs font-semibold">Enter a code from another device</h4>
        {candidates.length > 0 ? <label className="block text-xs">Detected device
          <select aria-label="Detected HarnessKit device" className="mt-1 w-full rounded-md border border-border bg-background px-2 py-2" value={target?.id ?? ""} onChange={e => setSelected(e.target.value)} disabled={!candidates.length || !!busy}>
            {candidates.map(c => <option key={c.id} value={c.id}>{c.name} · {c.address}</option>)}
          </select>
        </label> : <p role="status" className="flex items-center gap-2 py-2 text-xs text-muted-foreground">
          {!status && !error ? <><Loader2 size={14} className="animate-spin" /> Checking Tailscale…</> : !status?.address ? "Device discovery is waiting for Tailscale." : "No unpaired HarnessKit devices found. Open HarnessKit on the other device; this list updates automatically."}
        </p>}
        <div className="flex gap-2">
          <input aria-label="Device code" placeholder="XXXX-XXXX-XXXX" autoComplete="off" spellCheck={false} maxLength={14} value={code} onChange={e => setCode(e.target.value.toUpperCase())} className="min-w-0 flex-1 rounded-md border border-border bg-background px-2 py-2 font-mono text-sm" disabled={!!busy} />
          <button className={button} disabled={!!busy || !target || !status?.address || code.replace(/-/g, "").trim().length !== 12}>
            {busy === "pair" ? <><Loader2 size={14} className="animate-spin" /> Pairing…</> : "Pair devices"}
          </button>
        </div>
      </form>
    </div>
    {!!status?.peers.length && <div className="space-y-2">
      <h4 className="text-xs font-semibold">Paired devices</h4>
      {status.peers.map(p => <div key={p.id} className="flex flex-wrap items-center gap-2 rounded-md border border-border bg-background/60 px-3 py-2 text-xs">
        <Monitor size={14} /><strong>{p.name}</strong><span className="text-muted-foreground">{p.address}</span>
        <span className={`ml-auto ${p.error ? "text-amber-500" : "text-emerald-500"}`}>{p.error ? "Connection needs attention" : "Paired · automatic discovery"}</span>
        <button className="p-1.5 text-muted-foreground hover:text-destructive" aria-label={`Remove pairing with ${p.name}`} onClick={() => setRevoke(p)}><Unplug size={14} /></button>
        {p.error && <p className="w-full text-amber-500">{p.error}</p>}
      </div>)}
    </div>}
    {revoke && <div role="alertdialog" aria-label="Remove device pairing" className="rounded-md border border-destructive/30 bg-background p-3 text-xs space-y-2">
      <p>Remove pairing with <strong>{revoke.name}</strong>? File access stops and cached environments are paused. Files and versions stay intact. You can pair again with a new code.</p>
      <div className="flex gap-2"><button className={button} disabled={!!busy} onClick={async () => { await run({action:"revoke",device:revoke.id}); setRevoke(null); }}>Remove pairing</button><button className={button} onClick={() => setRevoke(null)}>Cancel</button></div>
    </div>}
    {!!sharing.length && <details className="rounded-md border border-border bg-background/60 p-3">
      <summary className="cursor-pointer text-xs font-semibold">Included environments · {sharing.filter(e => !status?.excluded.includes(e.id)).length}</summary>
      <p className="mt-2 text-xs text-muted-foreground">New environments are included automatically. Turn one off to exclude it from device connections and pause its synchronization. Your choice survives rescans and reconnects.</p>
      <div className="mt-2 grid gap-2 sm:grid-cols-2">{sharing.map(e => <label key={e.id} className="flex items-center gap-2 text-xs">
        <input type="checkbox" checked={!status?.excluded.includes(e.id)} disabled={!status || !!busy} onChange={event => void run({action:"exclude", environment:e.id, excluded:!event.target.checked})} />
        {e.machine} / {e.name}
      </label>)}</div>
    </details>}
    <details className="text-xs text-muted-foreground">
      <summary className="cursor-pointer">Setup and how pairing works</summary>
      <ol className="mt-2 list-decimal space-y-1 pl-4"><li>Connect both devices to the same Tailscale network. Open both HarnessKit windows for pairing; afterward, HarnessKit stays in the tray or menu bar when you close its window.</li><li>Allow TCP port 47831 between the devices in Tailscale access rules and their firewalls.</li><li>Generate a device code here. On the other device, select this device and enter the code.</li></ol>
      <p className="mt-2">Pairing grants access to configured agent and project files. Existing sync rules and conflict checks still apply. Add new project locations on the device that owns them. SSH connections are not forwarded.</p>
      <p className="mt-2">Persistent device tokens use the OS credential vault (Windows-protected encryption in WSL). Only token hashes and credential references appear in settings. Traffic stays on Tailscale. No SSH login or Python is needed for native device connections. Quitting HarnessKit or shutting down a device stops its background connection until HarnessKit is started again.</p>
      <p className="mt-2">In WSL, use the Windows portable app for the host’s Tailscale connection, or install Tailscale inside WSL. If a device is offline, its inventory stays cached until it reconnects.</p>
    </details>
  </section>;
}
