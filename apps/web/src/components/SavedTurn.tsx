"use client";

import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import Sparkle from "./Sparkle";
import SourceCard from "./SourceCard";
import type { ImageResult, Source } from "@/lib/types";

export default function SavedTurn({
  question,
  answer,
  sources = [],
  images = [],
}: {
  question: string;
  answer: string;
  sources?: Source[];
  images?: ImageResult[];
}) {
  const rendered = renderAnswer(answer, sources);

  return (
    <article className="flex flex-col gap-6 border-b border-[var(--border)] pb-10 last:border-b-0">
      <h2 className="text-xl font-medium leading-snug text-[var(--foreground)]">{question}</h2>

      {sources.length > 0 && (
        <section className="anim-fade-in-up">
          <h3 className="mb-3 text-xs font-semibold uppercase tracking-wider text-[var(--muted)]">
            Sources ({sources.length})
          </h3>
          <div className="flex gap-3 overflow-x-auto pb-2 -mx-1 px-1 scrollbar-thin">
            {sources.map((s) => (
              <div key={s.id} className="shrink-0">
                <SourceCard source={s} />
              </div>
            ))}
          </div>
        </section>
      )}

      {images.length > 0 && (
        <section className="anim-fade-in-up">
          <h3 className="mb-3 text-xs font-semibold uppercase tracking-wider text-[var(--muted)]">
            Images ({images.length})
          </h3>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4 lg:grid-cols-5">
            {images.slice(0, 15).map((img, i) => (
              <a
                key={`${img.thumbnail}-${i}`}
                href={img.url}
                target="_blank"
                rel="noopener noreferrer"
                className="group relative aspect-square overflow-hidden rounded-lg border border-[var(--border)] bg-[var(--surface)]"
                title={img.title}
              >
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={img.thumbnail}
                  alt={img.title}
                  loading="lazy"
                  referrerPolicy="no-referrer"
                  className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105"
                />
              </a>
            ))}
          </div>
        </section>
      )}

      <section>
        <h3 className="mb-3 flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-[var(--muted)]">
          <span className="text-[var(--accent)]"><Sparkle size={13} /></span>
          Answer
        </h3>
        <div className="prose-cognis">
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
            {rendered}
          </ReactMarkdown>
          <CitationsRow sources={sources} text={answer} />
        </div>
      </section>
    </article>
  );
}

function renderAnswer(text: string, sources: Source[]): string {
  if (!text || sources.length === 0) return text;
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
    <div className="mt-6 border-t border-[var(--border)] pt-4">
      <p className="mb-2 text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
        Citations
      </p>
      <ol className="flex flex-col gap-1 text-xs text-[var(--muted)]">
        {cited.map((s) => (
          <li key={s.id} className="truncate">
            <span className="mr-2 font-mono text-[var(--accent)]">[{s.id}]</span>
            <a href={s.url} target="_blank" rel="noopener noreferrer" className="hover:text-[var(--accent)] transition-colors">
              {s.title}
            </a>
          </li>
        ))}
      </ol>
    </div>
  );
}
