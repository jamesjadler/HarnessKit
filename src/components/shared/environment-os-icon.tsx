import { Apple, Monitor, Terminal } from "lucide-react";

export function EnvironmentOsIcon({ os, size = 18 }: { os?: string; size?: number }) {
  const platform = os?.toLowerCase();
  if (platform === "macos" || platform === "darwin") return <Apple size={size} aria-hidden="true" />;
  if (platform === "windows") return <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M3 3h8v8H3zm10 0h8v8h-8zM3 13h8v8H3zm10 0h8v8h-8z" /></svg>;
  return platform === "linux" ? <Terminal size={size} aria-hidden="true" /> : <Monitor size={size} aria-hidden="true" />;
}
