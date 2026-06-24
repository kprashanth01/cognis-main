"use client";

import { useEffect, useRef, useState } from "react";
import Link from "next/link";
import Conversation from "@/components/Conversation";
import type { LengthMode, SavedMessage } from "@/lib/types";

type LoadedState = {
  query: string | null;
  model: string | undefined;
  length: LengthMode;
};

export default function ThreadClient({
  id,
  initialQuery,
}: {
  id: string;
  initialQuery?: string;
}) {
  const [loaded, setLoaded] = useState<LoadedState | null>(null);
  const [sessionReady, setSessionReady] = useState(false);
  const [existingMessages, setExistingMessages] = useState<SavedMessage[] | null>(null);
  const sessionCreated = useRef(false);

  useEffect(() => {
    sessionCreated.current = false;

    const timer = window.setTimeout(() => {
      setLoaded(null);
      setExistingMessages(null);
      setSessionReady(false);

      const storedQuery = initialQuery ?? sessionStorage.getItem(`thread:${id}:query`);
      const storedModel = sessionStorage.getItem(`thread:${id}:model`) ?? undefined;
      const storedLength =
        (sessionStorage.getItem(`thread:${id}:length`) as LengthMode | null) ?? "medium";
      setLoaded({ query: storedQuery ?? null, model: storedModel, length: storedLength });
    }, 0);

    return () => window.clearTimeout(timer);
  }, [id, initialQuery]);

  useEffect(() => {
    if (!loaded || sessionCreated.current) return;
    sessionCreated.current = true;

    const ensureSession = loaded.query
      ? fetch("/api/sessions", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            id,
            title: loaded.query.length > 60 ? loaded.query.slice(0, 60) + "..." : loaded.query,
          }),
        }).catch(() => {})
      : Promise.resolve();

    ensureSession
      .finally(() => {
        fetch(`/api/sessions/${id}/messages`)
          .then((r) => r.json())
          .then((msgs: SavedMessage[]) => setExistingMessages(Array.isArray(msgs) ? msgs : []))
          .catch(() => setExistingMessages([]))
          .finally(() => setSessionReady(true));
      });
  }, [id, loaded]);

  if (loaded === null || existingMessages === null) {
    return (
      <div className="flex flex-col items-center gap-4 py-20 text-[var(--muted)]">
        <div className="flex items-center gap-1.5">
          <span className="thinking-dot inline-block h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
          <span className="thinking-dot inline-block h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
          <span className="thinking-dot inline-block h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
          <span className="ml-2 text-xs">Loading thread...</span>
        </div>
      </div>
    );
  }

  const firstSavedQuery = existingMessages.find((m) => m.role === "user")?.content;
  const displayQuery = loaded.query ?? firstSavedQuery ?? null;

  if (!displayQuery) {
    return (
      <div className="flex flex-col items-center gap-4 py-20 text-[var(--muted)]">
        <p>No query found for this thread.</p>
        <Link
          href="/"
          className="rounded-full border border-[var(--border)] px-4 py-2 text-sm hover:border-[var(--accent)]"
        >
          New thread
        </Link>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-6">
      <div className="flex items-center justify-between">
        <Link
          href="/"
          className="flex items-center gap-1.5 rounded-full border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs text-[var(--muted)] transition hover:border-[var(--accent)] hover:text-[var(--foreground)]"
          title="Start a new chat"
        >
          <PlusIcon /> New chat
        </Link>
        <span className="font-mono text-[10px] text-[var(--muted)]">{id.slice(0, 8)}</span>
      </div>

      {sessionReady && (
        <Conversation
          initialQuery={displayQuery}
          sessionId={id}
          model={loaded.model}
          length={loaded.length}
          existingMessages={existingMessages}
        />
      )}
    </div>
  );
}

function PlusIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round">
      <path d="M12 5v14M5 12h14" />
    </svg>
  );
}
