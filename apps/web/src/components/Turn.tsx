"use client";

import { useEffect, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { streamAsk } from "@/lib/sse";
import type { Source, SourceProgress, LengthMode, ImageResult } from "@/lib/types";
import Sparkle from "./Sparkle";
import SourceCard from "./SourceCard";

type Props = {
  query: string;
  sessionId: string;
  model?: string;
  length?: LengthMode;
  onComplete?: () => void;
  onFollowup?: (q: string) => void;
  /** Called when first token arrives — passes an abort() function to parent */
  onStreamStart?: (abort: () => void) => void;
};

function splitFollowups(text: string): { answer: string; followups: string[] } {
  const m = text.match(/<followups>([\s\S]*?)<\/followups>/i);
  if (!m) {
    const open = text.indexOf("<followups>");
    if (open !== -1) return { answer: text.slice(0, open).trimEnd(), followups: [] };
    return { answer: text, followups: [] };
  }
  const answer = (text.slice(0, m.index) + text.slice((m.index ?? 0) + m[0].length)).trimEnd();
  const followups = m[1]
    .split("\n")
    .map((l) => l.replace(/^[\s\-*\d.]+/, "").trim())
    .filter((l) => l.length > 0 && l.length < 200)
    .slice(0, 5);
  return { answer, followups };
}

export default function Turn({ query, sessionId, model, length, onComplete, onFollowup, onStreamStart }: Props) {
  const [status, setStatus] = useState("Searching the web");
  const [sources, setSources] = useState<Source[]>([]);
  const [images, setImages] = useState<ImageResult[]>([]);
  const [progress, setProgress] = useState<Map<number, SourceProgress>>(new Map());
  const [tokens, setTokens] = useState("");
  const [serverFollowups, setServerFollowups] = useState<string[]>([]);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const abort = new AbortController();
    let cancelled = false;
    let streamStarted = false;

    (async () => {
      try {
        for await (const ev of streamAsk(query, sessionId, abort.signal, model, length)) {
          if (cancelled) break;
          switch (ev.type) {
            case "status": setStatus(ev.data); break;
            case "sources": setSources(ev.data); break;
            case "images": setImages(ev.data); break;
            case "followups": setServerFollowups(ev.data); break;
            case "source_progress":
              setProgress((prev) => {
                const next = new Map(prev);
                next.set(ev.data.id, ev.data);
                return next;
              });
              break;
            case "token":
              if (!streamStarted) {
                streamStarted = true;
                onStreamStart?.(() => abort.abort());
              }
              setTokens((t) => t + ev.data);
              break;
            case "done":
              setDone(true);
              onComplete?.();
              break;
            case "error":
              setError(ev.data);
              setDone(true);
              onComplete?.();
              break;
          }
        }
      } catch (e) {
        const err = e as Error;
        if (err.name === "AbortError") {
          if (!cancelled) setDone(true);
        } else if (!cancelled) {
          setError(err.message);
          setDone(true);
          onComplete?.();
        }
      }
    })();

    return () => {
      cancelled = true;
      abort.abort();
    };
  }, [query, sessionId, model, length]); // eslint-disable-line react-hooks/exhaustive-deps

  const { answer: cleanAnswer, followups: inlineFollowups } = splitFollowups(tokens);
  const followups = serverFollowups.length > 0 ? serverFollowups : inlineFollowups;
  const rendered = renderAnswer(cleanAnswer, sources);
  const isStreaming = !done && tokens.length > 0;

  return (
    <article className="flex flex-col gap-6 border-b border-[var(--border)] pb-10 last:border-b-0">
      <h2 className="text-xl font-medium leading-snug">{query}</h2>

      {/* Sources row */}
      {sources.length > 0 && (
        <section className="anim-fade-in-up" style={{ animationDelay: "0ms" }}>
          <SectionLabel icon={<LinkIcon />} label="Sources" count={sources.length} />
          <div className="flex gap-3 overflow-x-auto pb-2 -mx-1 px-1 scrollbar-thin">
            {sources.map((s, i) => {
              const p = progress.get(s.id);
              return (
                <div
                  key={s.id}
                  className="relative shrink-0 anim-fade-in-up"
                  style={{ animationDelay: `${Math.min(i * 35, 500)}ms` }}
                >
                  <SourceCard source={s} />
                  {p && (
                    <span
                      className={`absolute right-1.5 top-1.5 h-2 w-2 rounded-full transition-colors ${
                        p.phase === "done"
                          ? "bg-[var(--accent)]"
                          : p.phase === "failed"
                          ? "bg-red-500"
                          : "bg-yellow-400"
                      }`}
                      title={`${p.phase} · ${p.chars} chars`}
                    />
                  )}
                </div>
              );
            })}
          </div>
        </section>
      )}

      {/* Images grid */}
      {images.length > 0 && (
        <section className="anim-fade-in-up" style={{ animationDelay: "80ms" }}>
          <SectionLabel icon={<ImageIcon />} label="Images" count={images.length} />
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4 lg:grid-cols-5">
            {images.slice(0, 15).map((img, i) => (
              <a
                key={i}
                href={img.url}
                target="_blank"
                rel="noopener noreferrer"
                className="group relative aspect-square overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--surface)] anim-scale-in"
                style={{ animationDelay: `${i * 50}ms` }}
                title={img.title}
              >
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={img.thumbnail}
                  alt={img.title}
                  loading="lazy"
                  referrerPolicy="no-referrer"
                  className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-110"
                  onError={(e) => {
                    (e.currentTarget as HTMLImageElement).parentElement!.style.display = "none";
                  }}
                />
                <div className="absolute inset-0 bg-gradient-to-t from-black/70 via-transparent to-transparent opacity-0 transition-opacity duration-200 group-hover:opacity-100">
                  <p className="absolute bottom-0 left-0 right-0 p-2 line-clamp-2 text-[10px] leading-tight text-white">
                    {img.title}
                  </p>
                </div>
              </a>
            ))}
          </div>
        </section>
      )}

      {/* Answer */}
      <section>
        <div className="mb-3 flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-[var(--muted)]">
          <span className="text-[var(--accent)]"><Sparkle size={13} /></span>
          <span>Answer</span>
          <span className="ml-auto flex items-center gap-2 font-normal normal-case tracking-normal text-[10px] text-[var(--muted)]">
            {model && <span>{model}</span>}
            {length && <span>· {length}</span>}
          </span>
        </div>

        {/* Loading indicator */}
        {!done && tokens.length === 0 && !error && (
          <div className="flex flex-col gap-2 text-[var(--muted)]">
            <div className="flex items-center gap-1.5">
              <span className="thinking-dot inline-block h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
              <span className="thinking-dot inline-block h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
              <span className="thinking-dot inline-block h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
              <span className="ml-2 text-xs">{status}…</span>
              {progress.size > 0 && sources.length > 0 && (
                <span className="ml-1 text-[10px] tabular-nums">
                  ({progress.size}/{sources.length} read)
                </span>
              )}
            </div>
            {progress.size > 0 && (
              <div className="ml-5 flex flex-col gap-0.5 text-[10px] font-mono opacity-50">
                {[...progress.values()].slice(-3).map((p) => (
                  <div key={p.id} className="truncate anim-fade-in">
                    {p.phase === "done" ? "✓" : p.phase === "failed" ? "✗" : "·"} {p.domain}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {done && tokens.length === 0 && !error && (
          <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-4 text-sm text-[var(--muted)] anim-fade-in">
            No answer was returned.
          </div>
        )}

        {error && (
          <div className="rounded-xl border border-red-900/50 bg-red-950/30 p-4 text-sm text-red-300 anim-fade-in">
            {error}
          </div>
        )}

        {tokens.length > 0 && (
          <div className="prose-cognis anim-fade-in">
            <ReactMarkdown
              remarkPlugins={[remarkGfm]}
              components={{
                a: ({ href, children, ...rest }) => (
                  <a href={href} target="_blank" rel="noopener noreferrer" {...rest}>
                    {children}
                  </a>
                ),
              }}
            >
              {isStreaming ? rendered + " " : rendered}
            </ReactMarkdown>
            {/* Typing cursor while streaming */}
            {isStreaming && (
              <span
                className="inline-block h-4 w-0.5 bg-[var(--accent)] ml-0.5 align-middle"
                style={{ animation: "cursor-blink 0.7s step-end infinite" }}
              />
            )}
            <CitationsRow sources={sources} text={cleanAnswer} />
            {done && followups.length > 0 && onFollowup && (
              <FollowupsList followups={followups} onClick={onFollowup} />
            )}
          </div>
        )}
      </section>
    </article>
  );
}

function SectionLabel({ icon, label, count }: { icon: React.ReactNode; label: string; count?: number }) {
  return (
    <h3 className="mb-3 flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-[var(--muted)]">
      {icon}
      {label}
      {count !== undefined && (
        <span className="font-normal normal-case tracking-normal text-[var(--muted)]">
          ({count})
        </span>
      )}
    </h3>
  );
}

function FollowupsList({ followups, onClick }: { followups: string[]; onClick: (q: string) => void }) {
  return (
    <div className="mt-6 border-t border-[var(--border)] pt-4">
      <p className="mb-3 flex items-center gap-2 text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
        <SparkPlusIcon />
        Continue exploring
      </p>
      <div className="flex flex-col gap-1.5">
        {followups.map((q, i) => (
          <button
            key={i}
            onClick={() => onClick(q)}
            className="group flex items-center justify-between gap-2 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-4 py-2.5 text-left text-sm text-[var(--foreground)] transition-all hover:border-[var(--accent)] hover:bg-[var(--surface-2)] hover:translate-x-0.5 anim-fade-in-up"
            style={{ animationDelay: `${i * 60}ms` }}
          >
            <span className="flex-1">{q}</span>
            <span className="text-[var(--muted)] transition group-hover:text-[var(--accent)]">
              <ChevronRightIcon />
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

function renderAnswer(text: string, sources: Source[]): string {
  if (!text) return "";
  return text.replace(/\[(\d+)\]/g, (full, num) => {
    const id = parseInt(num, 10);
    const src = sources.find((s) => s.id === id);
    if (!src) return full;
    const safeTitle = src.title
      .replace(/&/g, "&amp;")
      .replace(/"/g, "&quot;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
    return `[\\[${id}\\]](${src.url} "${safeTitle}")`;
  });
}

function CitationsRow({ sources, text }: { sources: Source[]; text: string }) {
  const used = new Set<number>();
  for (const m of text.matchAll(/\[(\d+)\]/g)) used.add(parseInt(m[1], 10));
  const cited = sources.filter((s) => used.has(s.id));
  if (cited.length === 0) return null;
  return (
    <div className="mt-6 border-t border-[var(--border)] pt-4 anim-fade-in">
      <p className="mb-2 text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
        Citations
      </p>
      <ol className="flex flex-col gap-1 text-xs text-[var(--muted)]">
        {cited.map((s) => (
          <li key={s.id} className="truncate">
            <span className="mr-2 font-mono text-[var(--accent)]">[{s.id}]</span>
            <a href={s.url} target="_blank" rel="noopener noreferrer" className="hover:text-[var(--accent)] transition-colors">
              {s.title} <span className="opacity-50">— {s.domain}</span>
            </a>
          </li>
        ))}
      </ol>
    </div>
  );
}

function SparkPlusIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1" />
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

function ImageIcon() {
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <rect x="3" y="3" width="18" height="18" rx="2" />
      <circle cx="9" cy="9" r="2" />
      <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />
    </svg>
  );
}

function LinkIcon() {
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
      <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
    </svg>
  );
}
