"use client";

import { useState } from "react";
import ModelPicker from "./ModelPicker";
import LengthPicker from "./LengthPicker";
import type { LengthMode } from "@/lib/types";

type Props = {
  onSubmit: (query: string, model: string, length: LengthMode) => void;
  onStop?: () => void;
  disabled?: boolean;
  streaming?: boolean;
  initialModel?: string;
  initialLength?: LengthMode;
};

export default function FollowupInput({
  onSubmit,
  onStop,
  disabled,
  streaming,
  initialModel = "qwen2.5:1.5b",
  initialLength = "medium",
}: Props) {
  const [q, setQ] = useState("");
  const [model, setModel] = useState(initialModel);
  const [length, setLength] = useState<LengthMode>(initialLength);

  function go() {
    const t = q.trim();
    if (!t || disabled) return;
    onSubmit(t, model, length);
    setQ("");
  }

  const ring = "focus-within:ring-2 focus-within:ring-[var(--accent)]/30 focus-within:border-[var(--accent)]";

  return (
    <div
      className={`flex w-full flex-col rounded-2xl border border-[var(--border)] bg-[var(--surface)] transition shadow-lg ${ring}`}
    >
      <div className="flex items-center gap-3 px-5 py-3">
        <ChatIcon />
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              go();
            }
          }}
          placeholder={streaming ? "Generating answer…" : "Ask a follow-up…"}
          disabled={disabled}
          className="flex-1 bg-transparent outline-none placeholder:text-[var(--muted)] text-sm disabled:cursor-not-allowed"
        />

        {/* Stop button — shown while streaming */}
        {streaming && onStop ? (
          <button
            onClick={onStop}
            className="flex h-8 w-8 items-center justify-center rounded-full border-2 border-[var(--accent)] text-[var(--accent)] transition hover:bg-[var(--accent)] hover:text-[#0a0a0a]"
            title="Stop generation"
            aria-label="Stop generation"
          >
            <StopIcon />
          </button>
        ) : (
          <button
            onClick={go}
            disabled={!q.trim() || disabled}
            className="flex h-8 w-8 items-center justify-center rounded-full bg-[var(--accent)] text-[#0a0a0a] disabled:opacity-30 disabled:cursor-not-allowed hover:bg-[var(--accent-hover)] transition"
            aria-label="Send follow-up"
          >
            <ArrowIcon />
          </button>
        )}
      </div>

      <div className="flex items-center justify-between gap-2 border-t border-[var(--border)] px-4 py-2">
        <ModelPicker value={model} onChange={setModel} />
        <LengthPicker value={length} onChange={setLength} />
      </div>
    </div>
  );
}

function ChatIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" className="shrink-0 text-[var(--muted)]">
      <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
    </svg>
  );
}

function ArrowIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M5 12h14" />
      <path d="m13 6 6 6-6 6" />
    </svg>
  );
}

function StopIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor">
      <rect x="4" y="4" width="16" height="16" rx="2" />
    </svg>
  );
}
