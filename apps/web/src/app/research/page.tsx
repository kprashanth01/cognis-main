"use client";

import { Suspense, lazy, useEffect, useMemo, useRef, useState } from "react";

const ReportRenderer = lazy(() => import("@/components/research/ReportRenderer"));

type ClarifyQuestion = {
  id: string;
  label: string;
  question: string;
  options: string[];
};

type ResearchStep = {
  name: string;
  status: "pending" | "running" | "done" | "failed" | string;
  message?: string;
  payload?: Record<string, unknown>;
  updated_at?: string;
};

type ResearchRun = {
  id: string;
  status: string;
  message?: string;
  steps?: ResearchStep[];
  report_md?: string;
  plan?: Record<string, unknown> | null;
};

const STAGE_ORDER = [
  "planner",
  "search",
  "scrape",
  "index",
  "outline",
  "write",
  "verify",
  "assemble",
] as const;

const STAGE_LABELS: Record<string, string> = {
  planner: "Plan",
  search: "Search",
  scrape: "Scrape",
  index: "Index",
  outline: "Outline",
  write: "Write",
  verify: "Verify",
  assemble: "Assemble",
};

const AGENTS = ["Planner", "Search", "Scrape", "Index", "Outline", "Write", "Verify", "Assemble"];

async function readJsonResponse(res: Response) {
  const text = await res.text();
  if (!text.trim()) throw new Error(`Empty response (${res.status}).`);
  try {
    return JSON.parse(text);
  } catch {
    throw new Error(`Invalid JSON response (${res.status}): ${text.slice(0, 160)}`);
  }
}

export default function ResearchPage() {
  const [topic, setTopic] = useState("");
  const [questions, setQuestions] = useState<ClarifyQuestion[]>([]);
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [activeIndex, setActiveIndex] = useState(0);
  const [loading, setLoading] = useState(false);
  const [prepared, setPrepared] = useState(false);
  const [run, setRun] = useState<ResearchRun | null>(null);
  const [error, setError] = useState<string | null>(null);

  const answered = questions.filter((q) => answers[q.id]?.trim()).length;
  const activeQuestion = questions[activeIndex];
  const activeValue = activeQuestion ? answers[activeQuestion.id] ?? "" : "";
  const canAsk = topic.trim().length > 8 && !loading;
  const canPrepare = questions.length >= 3 && answered === questions.length;
  const canContinue = Boolean(activeQuestion && activeValue.trim());
  const isLastQuestion = activeIndex === questions.length - 1;

  const brief = useMemo(() => {
    const lines = questions.map((q) => `- ${q.label}: ${answers[q.id] ?? ""}`).join("\n");
    return `# Deep Research Brief\n\n## Topic\n${topic.trim()}\n\n## Clarifications\n${lines}\n\n## Output\n- Markdown report with cited claims\n- Per-section evidence\n- Verification report\n- Source appendix\n`;
  }, [answers, questions, topic]);

  async function generateQuestions() {
    if (!canAsk) return;
    setLoading(true);
    setError(null);
    setPrepared(false);
    setRun(null);
    setQuestions([]);
    setAnswers({});
    setActiveIndex(0);
    try {
      const res = await fetch("/api/research/clarify", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ topic }),
      });
      const data = await readJsonResponse(res);
      if (!res.ok) throw new Error(data.error ?? `Planner failed (${res.status}).`);
      if (!Array.isArray(data.questions) || data.questions.length < 3) {
        throw new Error(data.error ?? "Planner did not return enough questions.");
      }
      setQuestions(data.questions.slice(0, 5));
      setActiveIndex(0);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not generate questions.");
    } finally {
      setLoading(false);
    }
  }

  async function startRun() {
    setError(null);
    setRun(null);
    try {
      const res = await fetch("/api/research/start", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ topic, brief, answers }),
      });
      const data = await readJsonResponse(res);
      if (!res.ok) throw new Error(data.error ?? `Could not start research run (${res.status}).`);
      if (!data.id) throw new Error(data.error ?? "Could not start research run.");
      setRun(data);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not start research run.");
    }
  }

  useEffect(() => {
    if (!run?.id || ["completed", "failed"].includes(run.status)) return;
    let cancelled = false;
    const timer = window.setInterval(async () => {
      try {
        const res = await fetch(`/api/research/${run.id}`, { cache: "no-store" });
        const data = await readJsonResponse(res);
        if (!res.ok) throw new Error(data.error ?? `Could not load run (${res.status}).`);
        if (!cancelled) setRun((prev) => ({ ...prev, ...data }));
      } catch (e) {
        if (!cancelled) setError(e instanceof Error ? e.message : "Could not refresh research run.");
      }
    }, 2500);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [run?.id, run?.status]);

  function setAnswer(id: string, value: string) {
    setAnswers((prev) => ({ ...prev, [id]: value }));
  }
  function goForward() {
    if (!canContinue || isLastQuestion) return;
    setActiveIndex((prev) => Math.min(prev + 1, questions.length - 1));
  }
  function prepareBrief() {
    if (!canPrepare) return;
    setPrepared(true);
    setError(null);
  }

  return (
    <main className="min-h-full overflow-y-auto px-6 py-10">
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-6">
        {!prepared && (
          <header className="anim-fade-in-up">
            <p className="mb-2 flex items-center gap-2 text-xs font-semibold uppercase tracking-widest text-[var(--accent)]">
              <SparklesIcon /> Deep Research
            </p>
            <h1 className="text-3xl font-semibold tracking-tight">What should Cognis research?</h1>
            <p className="mt-2 max-w-2xl text-sm leading-6 text-[var(--muted)]">
              Start with a topic. Cognis asks one useful question at a time, drafts a brief, then runs an
              8-stage pipeline that writes a cited Markdown report.
            </p>
          </header>
        )}

        {!prepared && questions.length === 0 && (
          <section className="anim-fade-in-up rounded-2xl border border-[var(--border)] bg-[var(--surface)] p-4 shadow-lg">
            <textarea
              value={topic}
              onChange={(e) => setTopic(e.target.value)}
              placeholder="Example: Build a system design for a local deep research agent using Ollama, Qdrant, and Postgres."
              className="min-h-32 w-full resize-none bg-transparent text-base leading-7 outline-none placeholder:text-[var(--muted)]"
            />
            <div className="mt-4 flex items-center justify-between gap-3 border-t border-[var(--border)] pt-3">
              <div className="flex flex-wrap gap-1.5">
                {AGENTS.map((agent, i) => (
                  <span
                    key={agent}
                    className="anim-fade-in-up rounded-full border border-[var(--border)] px-2.5 py-1 text-[10px] uppercase tracking-wider text-[var(--muted)]"
                    style={{ animationDelay: `${i * 30}ms` }}
                  >
                    {agent}
                  </span>
                ))}
              </div>
              <button
                disabled={!canAsk}
                onClick={generateQuestions}
                className="shrink-0 rounded-full bg-[var(--accent)] px-4 py-2 text-sm font-semibold text-black transition hover:bg-[var(--accent-hover)] disabled:cursor-not-allowed disabled:opacity-30"
              >
                {loading ? (
                  <span className="flex items-center gap-2">
                    <Spinner /> Thinking
                  </span>
                ) : (
                  "Start"
                )}
              </button>
            </div>
          </section>
        )}

        {error && (
          <div className="anim-fade-in rounded-xl border border-red-900/50 bg-red-950/30 p-3 text-sm text-red-300">
            {error}
          </div>
        )}

        {!prepared && activeQuestion && (
          <section className="anim-fade-in-up flex flex-col gap-4">
            <div className="flex items-center justify-between gap-4">
              <div>
                <p className="text-xs font-semibold uppercase tracking-widest text-[var(--accent)]">
                  Clarify
                </p>
                <h2 className="mt-1 text-xl font-semibold">
                  Question {activeIndex + 1} of {questions.length}
                </h2>
              </div>
              <span className="font-mono text-xs text-[var(--accent)]">
                {answered}/{questions.length}
              </span>
            </div>

            <div className="h-1 overflow-hidden rounded-full bg-[var(--surface-2)]">
              <div
                className="h-full bg-[var(--accent)] transition-all duration-500 ease-out"
                style={{ width: `${((activeIndex + 1) / questions.length) * 100}%` }}
              />
            </div>

            <ClarifyCard
              key={activeQuestion.id}
              question={activeQuestion}
              index={activeIndex + 1}
              value={activeValue}
              onChange={(value) => setAnswer(activeQuestion.id, value)}
            />

            <div className="flex items-center justify-between gap-3">
              <button
                disabled={activeIndex === 0}
                onClick={() => setActiveIndex((prev) => Math.max(prev - 1, 0))}
                className="rounded-full border border-[var(--border)] px-4 py-2 text-sm font-medium text-[var(--muted)] transition hover:border-[var(--accent)] hover:text-[var(--foreground)] disabled:cursor-not-allowed disabled:opacity-30"
              >
                Back
              </button>
              {isLastQuestion ? (
                <button
                  disabled={!canPrepare}
                  onClick={prepareBrief}
                  className="rounded-full bg-[var(--accent)] px-4 py-2 text-sm font-semibold text-black transition hover:bg-[var(--accent-hover)] disabled:cursor-not-allowed disabled:opacity-30"
                >
                  Prepare Brief →
                </button>
              ) : (
                <button
                  disabled={!canContinue}
                  onClick={goForward}
                  className="rounded-full bg-[var(--accent)] px-4 py-2 text-sm font-semibold text-black transition hover:bg-[var(--accent-hover)] disabled:cursor-not-allowed disabled:opacity-30"
                >
                  Next →
                </button>
              )}
            </div>
          </section>
        )}

        {prepared && (
          <section className="anim-fade-in-up rounded-2xl border border-[var(--accent)]/40 bg-[var(--surface)] p-5 shadow-lg">
            <div className="mb-3 flex items-center justify-between gap-3">
              <div>
                <p className="text-xs font-semibold uppercase tracking-widest text-[var(--accent)]">
                  Ready
                </p>
                <h1 className="mt-1 text-2xl font-semibold">Research Brief</h1>
              </div>
              {!run && (
                <button
                  onClick={startRun}
                  className="rounded-full bg-[var(--accent)] px-4 py-2 text-sm font-semibold text-black transition hover:bg-[var(--accent-hover)]"
                >
                  Start Research Run
                </button>
              )}
            </div>

            <CollapsiblePre title="Brief" content={brief} />

            {run && (
              <div className="mt-5 border-t border-[var(--border)] pt-5">
                <div className="mb-3 flex items-center justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <p className="text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
                      Run
                    </p>
                    <h2 className="mt-0.5 truncate font-mono text-xs text-[var(--accent)]">{run.id}</h2>
                  </div>
                  <RunStatusBadge status={run.status} />
                </div>
                <ResearchProgress run={run} />
              </div>
            )}
          </section>
        )}
      </div>
    </main>
  );
}

function ResearchProgress({ run }: { run: ResearchRun }) {
  const reportRef = useRef<HTMLDivElement>(null);
  const stepMap = new Map((run.steps ?? []).map((s) => [s.name, s]));
  const queries =
    (stepMap.get("planner")?.payload as { queries?: string[] } | undefined)?.queries ?? [];
  const outline =
    (stepMap.get("outline")?.payload as { sections?: string[] } | undefined)?.sections ?? [];

  const overall = computeOverallProgress(stepMap);

  useEffect(() => {
    if (run.report_md && reportRef.current) {
      reportRef.current.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  }, [run.report_md]);

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2 text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
          <span>Pipeline</span>
          <span className="font-mono text-[var(--accent)]">{Math.round(overall * 100)}%</span>
        </div>
        <div className="h-1.5 overflow-hidden rounded-full bg-[var(--surface-2)]">
          <div
            className="h-full bg-gradient-to-r from-[var(--accent)] to-[var(--accent-hover)] transition-all duration-700 ease-out"
            style={{ width: `${overall * 100}%` }}
          />
        </div>
        <StageStrip stepMap={stepMap} />
      </div>

      {queries.length > 0 && (
        <CollapsibleCard title="Search Queries" count={queries.length}>
          <div className="flex flex-wrap gap-1.5">
            {queries.map((q, i) => (
              <span
                key={q}
                className="anim-fade-in-up rounded-full border border-[var(--border)] bg-[var(--surface)] px-2 py-0.5 font-mono text-[10px] text-[var(--muted)]"
                style={{ animationDelay: `${i * 40}ms` }}
              >
                {q}
              </span>
            ))}
          </div>
        </CollapsibleCard>
      )}

      {outline.length > 0 && (
        <CollapsibleCard title="Report Outline" count={outline.length}>
          <ol className="ml-4 list-decimal text-xs leading-6 text-[var(--foreground)]">
            {outline.map((s, i) => (
              <li
                key={s}
                className="anim-fade-in-up"
                style={{ animationDelay: `${i * 50}ms` }}
              >
                {s}
              </li>
            ))}
          </ol>
        </CollapsibleCard>
      )}

      <StepList steps={run.steps ?? []} />

      {run.report_md && (
        <div ref={reportRef} className="anim-fade-in-up border-t border-[var(--border)] pt-4">
          <div className="mb-2 flex items-center justify-between gap-3">
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <DocIcon /> Final Report
            </h2>
            <div className="flex items-center gap-2">
              <button
                onClick={() => downloadReport(run)}
                className="rounded-full border border-[var(--border)] px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-[var(--muted)] hover:border-[var(--accent)] hover:text-[var(--accent)]"
                title="Download Markdown"
              >
                Export .md
              </button>
              <RunStatusBadge status={run.status} />
            </div>
          </div>
          <Suspense fallback={<ReportSkeleton />}>
            <div className="prose-cognis max-h-[36rem] overflow-auto rounded-xl border border-[var(--border)] bg-[var(--background)] p-5 text-sm leading-6 anim-fade-in">
              <ReportRenderer markdown={run.report_md} />
            </div>
          </Suspense>
        </div>
      )}
    </div>
  );
}

function StageStrip({ stepMap }: { stepMap: Map<string, ResearchStep> }) {
  return (
    <div className="mt-2 flex items-center gap-1 overflow-x-auto pb-1 scrollbar-thin">
      {STAGE_ORDER.map((name, i) => {
        const step = stepMap.get(name);
        const status = step?.status ?? "pending";
        const isRunning = status === "running";
        const isDone = status === "done";
        const isFailed = status === "failed";
        return (
          <div
            key={name}
            className="flex items-center gap-1"
            title={step?.message ?? STAGE_LABELS[name]}
          >
            <span
              className={`flex h-5 min-w-[60px] items-center justify-center gap-1 rounded-full border px-2 text-[9px] font-semibold uppercase tracking-wider transition-all duration-300 ${
                isDone
                  ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                  : isFailed
                    ? "border-red-500/40 bg-red-500/15 text-red-300"
                    : isRunning
                      ? "border-[var(--accent)] bg-[var(--accent)]/20 text-[var(--accent)] thinking-dot"
                      : "border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]"
              }`}
            >
              {isRunning && <Spinner />}
              {isDone && <CheckTinyIcon />}
              {isFailed && <span>×</span>}
              <span>{STAGE_LABELS[name]}</span>
            </span>
            {i < STAGE_ORDER.length - 1 && (
              <span
                className={`h-px w-3 transition-colors duration-300 ${
                  isDone ? "bg-emerald-500/40" : "bg-[var(--border)]"
                }`}
              />
            )}
          </div>
        );
      })}
    </div>
  );
}

function StepList({ steps }: { steps: ResearchStep[] }) {
  if (steps.length === 0) {
    return (
      <div className="flex items-center gap-2 rounded-xl border border-[var(--border)] bg-[var(--background)] px-3 py-3 text-xs text-[var(--muted)]">
        <Spinner /> Waiting for the worker to start…
      </div>
    );
  }
  return (
    <div className="grid gap-2">
      {steps.map((step, i) => {
        const isRunning = step.status === "running";
        const isDone = step.status === "done";
        const isFailed = step.status === "failed";
        return (
          <div
            key={step.name}
            className="anim-fade-in-up flex items-start justify-between gap-3 rounded-xl border border-[var(--border)] bg-[var(--background)] px-3 py-2.5 transition-colors hover:border-[var(--accent)]/50"
            style={{ animationDelay: `${i * 50}ms` }}
          >
            <div className="flex flex-1 items-start gap-3">
              <div
                className={`mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[10px] font-bold ${
                  isDone
                    ? "bg-emerald-500/20 text-emerald-300"
                    : isFailed
                      ? "bg-red-500/20 text-red-300"
                      : isRunning
                        ? "bg-[var(--accent)]/20 text-[var(--accent)]"
                        : "bg-[var(--surface-2)] text-[var(--muted)]"
                }`}
              >
                {isDone ? "✓" : isFailed ? "✗" : isRunning ? <Spinner /> : i + 1}
              </div>
              <div className="min-w-0 flex-1">
                <p className="text-sm font-medium capitalize">{step.name}</p>
                {step.message && (
                  <p className="mt-0.5 text-xs leading-5 text-[var(--muted)]">{step.message}</p>
                )}
              </div>
            </div>
            <span
              className={`shrink-0 rounded-full px-2 py-1 text-[10px] font-semibold uppercase tracking-wider ${
                isDone
                  ? "bg-emerald-500/15 text-emerald-300"
                  : isFailed
                    ? "bg-red-500/15 text-red-300"
                    : "bg-[var(--accent)]/15 text-[var(--accent)]"
              }`}
            >
              {step.status}
            </span>
          </div>
        );
      })}
    </div>
  );
}

function CollapsibleCard({
  title,
  count,
  children,
}: {
  title: string;
  count?: number;
  children: React.ReactNode;
}) {
  const [open, setOpen] = useState(true);
  return (
    <div className="anim-fade-in-up rounded-xl border border-[var(--border)] bg-[var(--background)]">
      <button
        onClick={() => setOpen((o) => !o)}
        className="flex w-full items-center justify-between gap-3 px-3 py-2.5 text-left"
      >
        <p className="flex items-center gap-2 text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
          {title}
          {count !== undefined && (
            <span className="rounded-full bg-[var(--surface-2)] px-1.5 py-0.5 font-mono text-[var(--accent)]">
              {count}
            </span>
          )}
        </p>
        <ChevronIcon open={open} />
      </button>
      <div
        style={{
          maxHeight: open ? "1200px" : "0",
          opacity: open ? 1 : 0,
          transition: "max-height 280ms ease-in-out, opacity 200ms ease-in-out",
          overflow: "hidden",
        }}
      >
        <div className="border-t border-[var(--border)] p-3">{children}</div>
      </div>
    </div>
  );
}

function CollapsiblePre({ title, content }: { title: string; content: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="rounded-xl border border-[var(--border)] bg-[var(--background)]">
      <button
        onClick={() => setOpen((o) => !o)}
        className="flex w-full items-center justify-between gap-3 px-3 py-2"
      >
        <p className="text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
          {title}
        </p>
        <ChevronIcon open={open} />
      </button>
      <div
        style={{
          maxHeight: open ? "32rem" : "0",
          transition: "max-height 280ms ease-in-out",
          overflow: "hidden",
        }}
      >
        <pre className="overflow-auto whitespace-pre-wrap border-t border-[var(--border)] p-3 text-xs leading-5">
          {content}
        </pre>
      </div>
    </div>
  );
}

function RunStatusBadge({ status }: { status: string }) {
  const isDone = status === "completed";
  const isFailed = status === "failed";
  return (
    <span
      className={`flex items-center gap-1 rounded-full px-2 py-1 text-[10px] font-semibold uppercase tracking-wider ${
        isDone
          ? "bg-emerald-500/15 text-emerald-300"
          : isFailed
            ? "bg-red-500/15 text-red-300"
            : "bg-[var(--accent)]/15 text-[var(--accent)]"
      }`}
    >
      {!isDone && !isFailed && <Spinner />}
      {status}
    </span>
  );
}

function ReportSkeleton() {
  return (
    <div className="flex flex-col gap-3 rounded-xl border border-[var(--border)] bg-[var(--background)] p-5">
      <div className="skeleton h-5 w-2/3 rounded" />
      <div className="skeleton h-3 w-full rounded" />
      <div className="skeleton h-3 w-11/12 rounded" />
      <div className="skeleton h-3 w-9/12 rounded" />
      <div className="skeleton h-3 w-10/12 rounded" />
    </div>
  );
}

function ClarifyCard({
  question,
  index,
  value,
  onChange,
}: {
  question: ClarifyQuestion;
  index: number;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <article className="anim-fade-in-up rounded-2xl border border-[var(--border)] bg-[var(--surface)] p-4 shadow-md">
      <div className="mb-3 flex gap-3">
        <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md bg-[var(--surface-2)] font-mono text-xs text-[var(--accent)]">
          {index}
        </span>
        <div>
          <p className="text-xs font-semibold uppercase tracking-widest text-[var(--muted)]">
            {question.label}
          </p>
          <h3 className="mt-1 text-sm font-medium">{question.question}</h3>
        </div>
      </div>
      <div className="mb-3 flex flex-wrap gap-2">
        {question.options.map((option, i) => (
          <button
            key={option}
            onClick={() => onChange(option)}
            style={{ animationDelay: `${i * 60}ms` }}
            className={`anim-fade-in-up rounded-full border px-3 py-1.5 text-xs transition hover:translate-y-[-1px] ${
              value === option
                ? "border-[var(--accent)] bg-[var(--accent)]/15 text-[var(--foreground)]"
                : "border-[var(--border)] bg-[var(--background)] text-[var(--muted)] hover:border-[var(--accent)]"
            }`}
          >
            {option}
          </button>
        ))}
      </div>
      <input
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder="Or write your own answer…"
        className="w-full rounded-md border border-[var(--border)] bg-[var(--background)] px-3 py-2 text-sm outline-none transition placeholder:text-[var(--muted)] focus:border-[var(--accent)] focus:ring-2 focus:ring-[var(--accent)]/30"
      />
    </article>
  );
}

function computeOverallProgress(stepMap: Map<string, ResearchStep>): number {
  const total = STAGE_ORDER.length;
  let progress = 0;
  for (const name of STAGE_ORDER) {
    const s = stepMap.get(name);
    if (s?.status === "done") progress += 1;
    else if (s?.status === "running") progress += 0.5;
  }
  return progress / total;
}

function downloadReport(run: ResearchRun) {
  if (!run.report_md) return;
  const blob = new Blob([run.report_md], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `cognis-research-${run.id.slice(0, 8)}.md`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

function Spinner() {
  return (
    <svg
      width="10"
      height="10"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="3"
      strokeLinecap="round"
      style={{ animation: "spin 0.9s linear infinite" }}
    >
      <path d="M21 12a9 9 0 1 1-6.22-8.55" />
    </svg>
  );
}

function CheckTinyIcon() {
  return (
    <svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round">
      <path d="m5 12 5 5L20 7" />
    </svg>
  );
}

function ChevronIcon({ open }: { open: boolean }) {
  return (
    <svg
      width="12"
      height="12"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.5"
      style={{
        transition: "transform 200ms",
        transform: open ? "rotate(180deg)" : "rotate(0deg)",
      }}
    >
      <path d="m6 9 6 6 6-6" />
    </svg>
  );
}

function SparklesIcon() {
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1" />
    </svg>
  );
}

function DocIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z" />
      <path d="M14 3v6h6" />
      <path d="M9 13h6M9 17h6" />
    </svg>
  );
}
