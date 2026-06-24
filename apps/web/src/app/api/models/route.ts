import { NextResponse } from "next/server";
import type { OllamaModel } from "@/lib/types";

export const dynamic = "force-dynamic";
export const runtime = "nodejs";

const OLLAMA_URLS = (process.env.OLLAMA_URLS ?? "http://127.0.0.1:11434")
  .split(",")
  .map((u) => u.trim())
  .filter(Boolean);

const EMBED_PATTERNS = /embed|embedding/i;

const FALLBACK_MODELS: OllamaModel[] = [
  { name: "qwen2.5:1.5b" },
  { name: "qwen3:1.7b" },
  { name: "qwen3max:latest" },
  { name: "gemma4:e2b" },
];

export async function GET() {
  for (const base of OLLAMA_URLS) {
    try {
      const res = await fetch(`${base}/api/tags`, {
        next: { revalidate: 30 },
        signal: AbortSignal.timeout(3000),
      });
      if (!res.ok) continue;

      const data = await res.json();
      const models: OllamaModel[] = (data.models ?? [])
        .filter((m: { name: string }) => !EMBED_PATTERNS.test(m.name))
        .map((m: { name: string; size?: number }) => ({
          name: m.name,
          size: m.size,
        }));

      if (models.length > 0) {
        return NextResponse.json(models);
      }
    } catch {
      // try next URL
    }
  }

  return NextResponse.json(FALLBACK_MODELS);
}
