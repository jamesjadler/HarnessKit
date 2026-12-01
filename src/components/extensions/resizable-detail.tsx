import { useEffect, useRef, useState, type ReactNode } from "react";
const key = "hk-extension-detail-width";
const minimum = 320;
const initial = 480;
export function ResizableDetail({children}: {children: ReactNode}) {
  const panel = useRef<HTMLDivElement>(null);
  const drag = useRef<{x:number;width:number} | null>(null);
  const [width, setWidth] = useState(() => {
    try { const saved = Number(localStorage.getItem(key)); return Number.isFinite(saved) && saved >= minimum ? saved : initial; }
    catch { return initial; }
  });
  const [available, setAvailable] = useState(window.innerWidth);
  useEffect(() => {
    const parent = panel.current?.parentElement;
    if (!parent) return;
    const observer = new ResizeObserver(() => setAvailable(parent.clientWidth));
    setAvailable(parent.clientWidth);
    observer.observe(parent);
    return () => observer.disconnect();
  }, []);
  const maximum = Math.max(minimum, available - 32);
  const actual = Math.min(width, maximum, available);
  const resize = (next: number) => {
    const value = Math.max(minimum, Math.min(next, maximum));
    setWidth(value);
    try { localStorage.setItem(key, String(value)); } catch { /* Session resizing still works. */ }
  };
  return <div ref={panel} className="absolute right-0 top-0 bottom-0 z-10 max-w-full" style={{width:actual}}>
    <div role="separator" aria-label="Resize extension details" aria-orientation="vertical" aria-valuemin={Math.min(minimum, available)} aria-valuemax={maximum} aria-valuenow={actual} tabIndex={0}
      className="absolute -left-1 top-3 bottom-3 z-20 w-2 cursor-col-resize touch-none rounded hover:bg-primary/40 focus-visible:bg-primary/40 focus-visible:outline-none"
      onDoubleClick={() => resize(initial)}
      onKeyDown={e => {if (e.key === "ArrowLeft" || e.key === "ArrowRight") {e.preventDefault();resize(actual + (e.key === "ArrowLeft" ? 32 : -32));}}}
      onPointerDown={e => {e.preventDefault();drag.current={x:e.clientX,width:actual};e.currentTarget.setPointerCapture(e.pointerId);}}
      onPointerMove={e => {if (drag.current) resize(drag.current.width + drag.current.x - e.clientX);}}
      onPointerUp={e => {drag.current=null;e.currentTarget.releasePointerCapture(e.pointerId);}}
      onPointerCancel={() => {drag.current=null;}}
      onLostPointerCapture={() => {drag.current=null;}}
    />
    {children}
  </div>;
}
