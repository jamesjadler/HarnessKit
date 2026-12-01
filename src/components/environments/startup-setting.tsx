import { useEffect, useState } from "react";
import { isDesktop, transport } from "@/lib/transport";
import { parseError } from "@/lib/error-types";

export function StartupSetting() {
  const [enabled, setEnabled] = useState(false);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!isDesktop()) return;
    let active = true;
    transport<boolean>("startup_setting").then(value => {
      if (active) setEnabled(value);
    }).catch(e => { if (active) setError(parseError(e).message); })
      .finally(() => { if (active) setBusy(false); });
    return () => { active = false; };
  }, []);
  if (!isDesktop()) return null;
  return <div className="rounded-lg border border-border p-3 space-y-2">
    <label className="flex items-center gap-2 text-sm font-medium">
      <input type="checkbox" checked={enabled} disabled={busy} onChange={async event => {
        const next = event.target.checked;
        setBusy(true); setError(null);
        try { setEnabled(await transport<boolean>("startup_setting", { enabled: next })); }
        catch (e) { setError(parseError(e).message); }
        finally { setBusy(false); }
      }} />
      Launch on startup
    </label>
    <p className="text-xs text-muted-foreground">Start HarnessKit in the background when you sign in to this computer. Paired devices can reconnect when Tailscale is running. Keep the portable app in a permanent location; if you move it, turn this setting off and on again.</p>
    {error && <p role="alert" className="text-xs text-destructive">{error}</p>}
  </div>;
}
