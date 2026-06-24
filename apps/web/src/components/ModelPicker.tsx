"use client";

import { useEffect, useRef, useState } from "react";
import type { OllamaModel } from "@/lib/types";

const FALLBACK: OllamaModel[] = [
  { name: "qwen2.5:1.5b" },
  { name: "qwen3:1.7b" },
  { name: "qwen3max:latest" },
  { name: "gemma4:e2b" },
];

type Props = {
  value: string;
  onChange: (model: string) => void;
};

export default function ModelPicker({ value, onChange }: Props) {
  const [models, setModels] = useState<OllamaModel[]>(FALLBACK);
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    fetch("/api/models")
      .then((r) => r.json())
      .then((data: OllamaModel[]) => {
        if (Array.isArray(data) && data.length > 0) setModels(data);
      })
      .catch(() => {});
  }, []);

  // Close on outside click
  useEffect(() => {
    function onDown(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) {
        setOpen(false);
      }
    }
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, []);

  const current = models.find((m) => m.name === value)?.name ?? value;

  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className="flex items-center gap-1.5 rounded-full border border-[var(--border)] bg-[var(--surface-2)] px-3 py-1 text-xs text-[var(--muted)] transition hover:border-[var(--accent)] hover:text-[var(--foreground)]"
      >
        <CpuIcon />
        <span className="max-w-[110px] truncate">{friendlyName(current)}</span>
        <ChevronIcon open={open} />
      </button>

      {open && (
        <div className="absolute bottom-full left-0 z-50 mb-2 w-56 overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--surface)] shadow-2xl">
          <p className="px-3 py-2 text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
            Model
          </p>
          {models.map((m) => (
            <button
              key={m.name}
              onClick={() => { onChange(m.name); setOpen(false); }}
              className={`flex w-full items-center gap-2 px-3 py-2.5 text-left text-sm transition hover:bg-[var(--surface-2)] ${
                m.name === value
                  ? "text-[var(--accent)]"
                  : "text-[var(--foreground)]"
              }`}
            >
              <span className="flex-1 truncate">{m.name}</span>
              {m.size && (
                <span className="text-[10px] text-[var(--muted)]">
                  {formatBytes(m.size)}
                </span>
              )}
              {m.name === value && <CheckIcon />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function friendlyName(name: string) {
  return name.replace(/:/, " ").replace(/\b\w/g, (c) => c.toUpperCase());
}

function formatBytes(b: number) {
  if (b >= 1e9) return `${(b / 1e9).toFixed(1)}G`;
  if (b >= 1e6) return `${(b / 1e6).toFixed(0)}M`;
  return `${b}B`;
}

function CpuIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <rect x="4" y="4" width="16" height="16" rx="2" />
      <rect x="9" y="9" width="6" height="6" />
      <path d="M9 2v2M15 2v2M9 20v2M15 20v2M2 9h2M2 15h2M20 9h2M20 15h2" />
    </svg>
  );
}

function ChevronIcon({ open }: { open: boolean }) {
  return (
    <svg
      width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5"
      style={{ transition: "transform 150ms", transform: open ? "rotate(180deg)" : "rotate(0deg)" }}
    >
      <path d="m6 9 6 6 6-6" />
    </svg>
  );
}

function CheckIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round">
      <path d="m5 12 5 5L20 7" />
    </svg>
  );
}
