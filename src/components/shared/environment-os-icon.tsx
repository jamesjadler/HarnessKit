import { Monitor, Terminal } from "lucide-react";

export function EnvironmentOsIcon({ os, size = 18 }: { os?: string; size?: number }) {
  const platform = os?.toLowerCase();
  if (platform === "macos" || platform === "darwin") return <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M17.05 12.54c.03 3.23 2.83 4.3 2.86 4.31-.02.08-.45 1.54-1.48 3.05-.9 1.3-1.83 2.6-3.3 2.63-1.44.03-1.9-.85-3.55-.85-1.64 0-2.15.82-3.52.88-1.42.05-2.5-1.42-3.4-2.72-1.85-2.67-3.26-7.55-1.36-10.85.94-1.64 2.63-2.68 4.46-2.7 1.39-.03 2.7.94 3.55.94.85 0 2.44-1.16 4.11-.99.7.03 2.67.28 3.94 2.14-.1.06-2.35 1.37-2.31 4.16ZM14.35 4.47c.75-.91 1.26-2.17 1.12-3.43-1.08.04-2.4.72-3.18 1.63-.7.8-1.32 2.1-1.15 3.33 1.21.09 2.45-.62 3.21-1.53Z" /></svg>;
  if (platform === "windows") return <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M3 3h8v8H3zm10 0h8v8h-8zM3 13h8v8H3zm10 0h8v8h-8z" /></svg>;
  return platform === "linux" ? <Terminal size={size} aria-hidden="true" /> : <Monitor size={size} aria-hidden="true" />;
}
