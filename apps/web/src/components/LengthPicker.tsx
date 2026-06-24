"use client";

import type { LengthMode } from "@/lib/types";

const OPTIONS: { value: LengthMode; label: string; desc: string }[] = [
  { value: "short", label: "Short", desc: "~100 tokens" },
  { value: "medium", label: "Medium", desc: "~400 tokens" },
  { value: "long", label: "Long", desc: "~1000 tokens" },
];

type Props = {
  value: LengthMode;
  onChange: (v: LengthMode) => void;
};

export default function LengthPicker({ value, onChange }: Props) {
  return (
    <div className="flex items-center gap-1 rounded-full border border-[var(--border)] bg-[var(--surface-2)] p-0.5">
      {OPTIONS.map((o) => (
        <button
          key={o.value}
          type="button"
          onClick={() => onChange(o.value)}
          title={o.desc}
          className={`rounded-full px-2.5 py-1 text-[11px] font-medium transition ${
            value === o.value
              ? "bg-[var(--accent)] text-[#0a0a0a]"
              : "text-[var(--muted)] hover:text-[var(--foreground)]"
          }`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}
