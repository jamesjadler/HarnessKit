import { useEffect, useRef, useState } from "react";
import { Modal } from "@/components/ui/modal";
import { TextComparison, type ComparisonSide } from "@/components/shared/text-comparison";
import { snapshotFor } from "@/lib/directory-comparison";
import type { ManagedSkill } from "@/lib/environments";
import { useEnvironmentStore } from "@/stores/environment-store";

export function TrackedSkillUpdate({skill, onClose}: {skill: ManagedSkill; onClose: () => void}) {
  const {data, command, busy} = useEnvironmentStore();
  const [source, setSource] = useState(data?.registry.skill_identity_sources?.[skill.id] ?? "");
  const [memberId, setMemberId] = useState(skill.members.find(m => !m.error && !m.excluded && m.fingerprint)?.id ?? "");
  const [file, setFile] = useState("SKILL.md");
  const [error, setError] = useState("");
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void command({action:"preview_skill_update",skill:skill.id,source}).catch(e => setError(e instanceof Error ? e.message : String(e)));
  }, [command, skill.id, source]);
  const preview = data?.registry.skill_update_previews?.[skill.id];
  const member = skill.members.find(m => m.id === memberId);
  const current = member ? snapshotFor(skill, member) : null;
  const files = [...new Set([...Object.keys(current?.files ?? {}), ...Object.keys(preview?.snapshot.files ?? {})])].sort();
  const run = async (req: Record<string, unknown>, close = false) => {
    setError("");
    try { await command(req); if (close) onClose(); }
    catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };
  const side = (remote: boolean): ComparisonSide => ({
    id: remote ? "source" : memberId,
    environment: remote ? "Proposed source" : data?.registry.environments.find(e => e.id === member?.environment)?.name ?? "Installed",
    provider: remote ? "Repository" : member?.provider ?? "",
    path: remote ? `${preview?.source}/${file}` : `${member?.path}/${file}`,
    revision: remote ? preview?.snapshot.fingerprint ?? "" : current?.fingerprint ?? "",
    readOnly: true,
    content: new TextDecoder().decode(new Uint8Array((remote ? preview?.snapshot.files : current?.files)?.[file] ?? [])),
  });
  const button = "rounded border border-border px-3 py-2 text-sm disabled:opacity-40";
  const discard = () => { void run({action:"discard_skill_update", skill:skill.id}, true); };
  return <Modal containerClassName="max-h-[90vh] w-[min(90vw,1200px)] rounded-xl border border-border bg-background shadow-xl" ariaLabel={`Update ${skill.name}`} onClose={discard} busy={busy}>
    <div className="max-h-[85vh] w-[min(80vw,1100px)] space-y-4 overflow-auto p-4">
      <h2 className="text-lg font-semibold">Update {skill.name}</h2>
      <label className="block text-sm">Source URL
        <input className="mt-1 block w-full rounded border border-border bg-background p-2" value={source} onChange={e => setSource(e.target.value)} list="update-recent-sources" disabled={busy} />
        <datalist id="update-recent-sources">{data?.registry.recent_skill_sources?.map(url => <option key={url} value={url} />)}</datalist>
      </label>
      <button className={button} disabled={busy || !source.trim()} onClick={() => void run({action:"preview_skill_update",skill:skill.id,source:source.trim()})}>{busy ? "Working…" : "Fetch and compare"}</button>
      <label className="block text-sm">Installed copy
        <select className="ml-2 rounded border border-border bg-background p-2" value={memberId} onChange={e => setMemberId(e.target.value)} disabled={busy}>
          {skill.members.filter(m => !m.excluded && !m.error && m.fingerprint).map(m => <option value={m.id} key={m.id}>{data?.registry.environments.find(e => e.id === m.environment)?.name} · {m.provider} · {m.path}</option>)}
        </select>
      </label>
      {preview && <>
        <p className="text-xs text-muted-foreground">Reviewing {preview.source}. Keeping this version replaces the selected copy’s folder, including added and removed files. Normal synchronization rules apply afterward.</p>
        <label className="block text-sm">File <select className="rounded border border-border bg-background p-2" value={file} onChange={e => setFile(e.target.value)}>{files.map(path => <option key={path} value={path}>{path}{!current?.files[path] ? " (added)" : !preview.snapshot.files[path] ? " (removed)" : ""}</option>)}</select></label>
        <TextComparison key={`${memberId}:${file}:${preview.snapshot.fingerprint}`} left={side(false)} right={side(true)} onSave={async s => s} />
        <p className="text-sm">Keep the proposed version?</p>
        <div className="flex gap-2"><button className={button} disabled={busy || !member || source.trim().replace(/\/$/, "") !== preview.source.replace(/\/$/, "") && !preview.source.startsWith(source.trim().replace(/\/$/, "") + "/")} onClick={() => void run({action:"apply_skill_update",skill:skill.id,member:memberId,fingerprint:preview.snapshot.fingerprint}, true)}>Yes, keep update</button><button className={button} disabled={busy} onClick={discard}>No, keep current</button></div>
      </>}
      {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
      {!preview && <button className={button} disabled={busy} onClick={discard}>Cancel</button>}
    </div>
  </Modal>;
}
