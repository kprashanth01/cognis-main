"use client";

import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { useCallback, useEffect, useRef, useState } from "react";
import type { Session } from "@/lib/types";

export default function Sidebar() {
  const [sessions, setSessions] = useState<Session[]>([]);
  const [collapsed, setCollapsed] = useState(false);
  const pathname = usePathname();
  const router = useRouter();
  const hasFetched = useRef(false);

  const fetchSessions = useCallback(async () => {
    try {
      const res = await fetch("/api/sessions");
      if (res.ok) setSessions(await res.json());
    } catch {
      /* backend not up yet */
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      if (!hasFetched.current) {
        hasFetched.current = true;
        fetchSessions();
        return;
      }
      // Re-fetch when navigating to a new thread (sidebar picks up newly created session)
      if (pathname.startsWith("/thread/")) fetchSessions();
    }, 0);

    return () => window.clearTimeout(timer);
  }, [fetchSessions, pathname]);

  async function deleteSession(id: string, e: React.MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    setSessions((s) => s.filter((x) => x.id !== id));
    await fetch(`/api/sessions/${id}`, { method: "DELETE" });
    if (pathname === `/thread/${id}`) router.push("/");
  }

  async function pinSession(id: string, pinned: boolean, e: React.MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    setSessions((s) => s.map((x) => (x.id === id ? { ...x, pinned: !pinned } : x)));
    await fetch(`/api/sessions/${id}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ pinned: !pinned }),
    });
  }

  const pinned = sessions.filter((s) => s.pinned);
  const recent = sessions.filter((s) => !s.pinned);
  const activeId = pathname.startsWith("/thread/") ? pathname.split("/")[2] : null;

  if (collapsed) {
    return (
      <aside className="flex w-12 flex-col items-center gap-4 border-r border-[var(--border)] bg-[var(--surface)] py-4">
        <button
          onClick={() => setCollapsed(false)}
          className="text-[var(--muted)] hover:text-[var(--foreground)]"
          title="Expand sidebar"
        >
          <ChevronRightIcon />
        </button>
        <Link href="/" className="text-[var(--muted)] hover:text-[var(--accent)]" title="New thread">
          <PlusIcon />
        </Link>
      </aside>
    );
  }

  return (
    <aside className="flex w-64 flex-shrink-0 flex-col border-r border-[var(--border)] bg-[var(--surface)]">
      {/* Header */}
      <div className="flex items-center justify-between px-4 py-4">
        <Link href="/" className="flex items-center gap-2 text-sm font-semibold">
          <LogoIcon />
          <span>Cognis</span>
        </Link>
        <div className="flex items-center gap-1">
          <Link
            href="/research"
            className="flex h-7 w-7 items-center justify-center rounded-lg text-[var(--muted)] hover:bg-[var(--surface-2)] hover:text-[var(--accent)]"
            title="Deep Research"
          >
            <ResearchIcon />
          </Link>
          <Link
            href="/"
            className="flex h-7 w-7 items-center justify-center rounded-lg text-[var(--muted)] hover:bg-[var(--surface-2)] hover:text-[var(--foreground)]"
            title="New thread"
          >
            <PlusIcon />
          </Link>
          <button
            onClick={() => setCollapsed(true)}
            className="flex h-7 w-7 items-center justify-center rounded-lg text-[var(--muted)] hover:bg-[var(--surface-2)]"
            title="Collapse"
          >
            <ChevronLeftIcon />
          </button>
        </div>
      </div>

      {/* Thread list */}
      <div className="flex-1 overflow-y-auto px-2 pb-4">
        {sessions.length === 0 && (
          <p className="px-2 py-6 text-center text-xs text-[var(--muted)]">
            No threads yet. Ask something!
          </p>
        )}

        {pinned.length > 0 && (
          <SectionLabel label="Pinned" />
        )}
        {pinned.map((s) => (
          <ThreadRow
            key={s.id}
            session={s}
            active={s.id === activeId}
            onDelete={deleteSession}
            onPin={pinSession}
          />
        ))}

        {recent.length > 0 && (
          <SectionLabel label={pinned.length > 0 ? "Recent" : "Threads"} />
        )}
        {recent.map((s) => (
          <ThreadRow
            key={s.id}
            session={s}
            active={s.id === activeId}
            onDelete={deleteSession}
            onPin={pinSession}
          />
        ))}
      </div>
    </aside>
  );
}

function ThreadRow({
  session: s,
  active,
  onDelete,
  onPin,
}: {
  session: Session;
  active: boolean;
  onDelete: (id: string, e: React.MouseEvent) => void;
  onPin: (id: string, pinned: boolean, e: React.MouseEvent) => void;
}) {
  return (
    <Link
      href={`/thread/${s.id}`}
      className={`group flex items-center gap-2 rounded-lg px-2 py-2 text-sm transition ${
        active
          ? "bg-[var(--surface-2)] text-[var(--foreground)]"
          : "text-[var(--muted)] hover:bg-[var(--surface-2)] hover:text-[var(--foreground)]"
      }`}
    >
      <span className="flex-1 truncate">{s.title}</span>
      <div className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition">
        <button
          onClick={(e) => onPin(s.id, s.pinned, e)}
          className="flex h-5 w-5 items-center justify-center rounded hover:text-[var(--accent)]"
          title={s.pinned ? "Unpin" : "Pin"}
        >
          <PinIcon filled={s.pinned} />
        </button>
        <button
          onClick={(e) => onDelete(s.id, e)}
          className="flex h-5 w-5 items-center justify-center rounded hover:text-red-400"
          title="Delete"
        >
          <TrashIcon />
        </button>
      </div>
    </Link>
  );
}

function SectionLabel({ label }: { label: string }) {
  return (
    <p className="mb-1 mt-3 px-2 text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
      {label}
    </p>
  );
}

function LogoIcon() {
  return (
    <div className="flex h-6 w-6 items-center justify-center rounded-md bg-[var(--accent)] text-[#0a0a0a]">
      <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5">
        <circle cx="12" cy="12" r="3" />
        <path d="M12 3v3M12 18v3M3 12h3M18 12h3" />
      </svg>
    </div>
  );
}

function PlusIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <path d="M12 5v14M5 12h14" />
    </svg>
  );
}

function ResearchIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M9 3h6" />
      <path d="M10 3v5l-5 9a3 3 0 0 0 2.6 4.5h8.8A3 3 0 0 0 19 17l-5-9V3" />
      <path d="M8 14h8" />
    </svg>
  );
}

function ChevronLeftIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <path d="m15 18-6-6 6-6" />
    </svg>
  );
}

function ChevronRightIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <path d="m9 18 6-6-6-6" />
    </svg>
  );
}

function PinIcon({ filled }: { filled: boolean }) {
  return (
    <svg width="11" height="11" viewBox="0 0 24 24" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <path d="M12 17v5" />
      <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
    </svg>
  );
}

function TrashIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <path d="M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
    </svg>
  );
}
