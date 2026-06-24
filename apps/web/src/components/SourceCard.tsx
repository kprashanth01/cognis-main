import type { Source } from "@/lib/types";

export default function SourceCard({ source }: { source: Source }) {
  const domain = source.domain ?? safeDomain(source.url);
  const favicon =
    source.favicon ?? `https://www.google.com/s2/favicons?domain=${domain}&sz=32`;

  return (
    <a
      href={source.url}
      target="_blank"
      rel="noopener noreferrer"
      className="group flex flex-col gap-2 rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3 transition hover:border-[var(--accent)] min-w-[200px] max-w-[260px]"
    >
      <div className="flex items-center gap-2">
        <div className="inline-flex h-5 w-5 items-center justify-center rounded bg-[var(--surface-2)] text-[10px] font-semibold text-[var(--accent)]">
          {source.id}
        </div>
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img
          src={favicon}
          alt=""
          width={14}
          height={14}
          className="h-3.5 w-3.5 rounded-sm"
          onError={(e) => { (e.currentTarget as HTMLImageElement).style.display = "none"; }}
        />
        <span className="truncate text-xs text-[var(--muted)]">{domain}</span>
      </div>
      <div className="text-xs leading-snug text-[var(--foreground)] line-clamp-3 group-hover:text-[var(--accent)] transition">
        {source.title || source.url}
      </div>
    </a>
  );
}

function safeDomain(u: string): string {
  try {
    return new URL(u).hostname.replace(/^www\./, "");
  } catch {
    return u;
  }
}
