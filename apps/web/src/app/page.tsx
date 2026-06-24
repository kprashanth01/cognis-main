"use client";

import { useRouter } from "next/navigation";
import Link from "next/link";
import SearchBox from "@/components/SearchBox";

const SUGGESTIONS = [
  "Explain how Perplexity ranks sources",
  "What's new in Rust 1.85",
  "Compare Qdrant vs pgvector for RAG",
  "Best local LLMs for cited Q&A in 2026",
];

export default function Home() {
  return (
    <main className="flex flex-1 items-center justify-center px-6 py-16">
      <div className="w-full" style={{ maxWidth: "var(--thread-max-width)" }}>
        <div className="mb-12 flex flex-col items-center gap-3">
          <Logo />
          <h1 className="text-3xl font-semibold tracking-tight">Cognis</h1>
          <p className="text-sm text-[var(--muted)]">
            Local answer engine. Search the web, cite sources, run on your machine.
          </p>
        </div>

        <SearchBox />

        <div className="mt-4 flex justify-center">
          <Link
            href="/research"
            className="rounded-full border border-[var(--accent)]/40 bg-[var(--accent)]/10 px-4 py-2 text-sm font-medium text-[var(--foreground)] transition hover:border-[var(--accent)] hover:bg-[var(--accent)]/15"
          >
            Deep Research
          </Link>
        </div>

        <div className="mt-6 flex flex-wrap justify-center gap-2">
          {SUGGESTIONS.map((s) => (
            <SuggestionChip key={s} text={s} />
          ))}
        </div>
      </div>
    </main>
  );
}

function SuggestionChip({ text }: { text: string }) {
  const router = useRouter();

  function navigate() {
    const id = crypto.randomUUID();
    sessionStorage.setItem(`thread:${id}:query`, text);
    sessionStorage.setItem(`thread:${id}:model`, "qwen2.5:1.5b");
    sessionStorage.setItem(`thread:${id}:length`, "medium");
    router.push(`/thread/${id}`);
  }

  return (
    <button
      onClick={navigate}
      className="rounded-full border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs text-[var(--muted)] transition hover:border-[var(--accent)] hover:text-[var(--foreground)]"
    >
      {text}
    </button>
  );
}

function Logo() {
  return (
    <div className="flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent)] text-[#0a0a0a]">
      <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="12" cy="12" r="3" />
        <path d="M12 3v3" />
        <path d="M12 18v3" />
        <path d="M3 12h3" />
        <path d="M18 12h3" />
      </svg>
    </div>
  );
}
