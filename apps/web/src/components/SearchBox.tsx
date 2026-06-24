"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import ModelPicker from "./ModelPicker";
import LengthPicker from "./LengthPicker";
import type { LengthMode } from "@/lib/types";

const DEFAULT_MODEL = "qwen2.5:1.5b";
const DEFAULT_LENGTH: LengthMode = "medium";

type Props = {
  autoFocus?: boolean;
  size?: "lg" | "md";
};

export default function SearchBox({ autoFocus = true, size = "lg" }: Props) {
  const router = useRouter();
  const [q, setQ] = useState("");
  const [busy, setBusy] = useState(false);
  const [model, setModel] = useState(DEFAULT_MODEL);
  const [length, setLength] = useState<LengthMode>(DEFAULT_LENGTH);

  function submit() {
    const query = q.trim();
    if (!query || busy) return;
    setBusy(true);
    const id = crypto.randomUUID();
    sessionStorage.setItem(`thread:${id}:query`, query);
    sessionStorage.setItem(`thread:${id}:model`, model);
    sessionStorage.setItem(`thread:${id}:length`, length);
    router.push(`/thread/${id}`);
  }

  const ring =
    "focus-within:ring-2 focus-within:ring-[var(--accent)]/30 focus-within:border-[var(--accent)]";
  const padY = size === "lg" ? "py-4" : "py-3";

  return (
    <div
      className={`flex w-full flex-col rounded-2xl border border-[var(--border)] bg-[var(--surface)] transition ${ring}`}
    >
      <div className={`flex items-center gap-3 px-5 ${padY}`}>
        <SearchIcon />
        <input
          autoFocus={autoFocus}
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              submit();
            }
          }}
          placeholder="Ask anything…"
          className="flex-1 bg-transparent outline-none placeholder:text-[var(--muted)] text-base"
        />
        <button
          onClick={submit}
          disabled={!q.trim() || busy}
          className="flex h-9 w-9 items-center justify-center rounded-full bg-[var(--accent)] text-[#0a0a0a] disabled:opacity-30 disabled:cursor-not-allowed hover:bg-[var(--accent-hover)] transition"
          aria-label="Send"
        >
          <ArrowIcon />
        </button>
      </div>

      <div className="flex items-center justify-between gap-2 border-t border-[var(--border)] px-4 py-2">
        <ModelPicker value={model} onChange={setModel} />
        <LengthPicker value={length} onChange={setLength} />
      </div>
    </div>
  );
}

function SearchIcon() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" className="shrink-0 text-[var(--muted)]">
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-3.5-3.5" />
    </svg>
  );
}

function ArrowIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M5 12h14" />
      <path d="m13 6 6 6-6 6" />
    </svg>
  );
}
