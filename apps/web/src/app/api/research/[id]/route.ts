import { NextRequest, NextResponse } from "next/server";

export const dynamic = "force-dynamic";
export const runtime = "nodejs";

const CORE_URL = process.env.CORE_URL ?? "http://127.0.0.1:8080";

export async function GET(
  _req: NextRequest,
  { params }: { params: Promise<{ id: string }> },
) {
  try {
    const { id } = await params;
    const res = await fetch(`${CORE_URL}/research/${id}`, {
      method: "GET",
      signal: AbortSignal.timeout(10_000),
    });
    const text = await res.text();
    if (!text.trim()) {
      return NextResponse.json(
        { error: `Core returned an empty response from /research/${id} (${res.status}).` },
        { status: res.status || 502 },
      );
    }
    try {
      return NextResponse.json(JSON.parse(text), { status: res.status });
    } catch {
      return NextResponse.json(
        {
          error: `Core returned non-JSON from /research/${id} (${res.status}).`,
          detail: text.slice(0, 500),
        },
        { status: res.status || 502 },
      );
    }
  } catch (e) {
    const msg = e instanceof Error ? e.message : "core unreachable";
    return NextResponse.json({ error: msg }, { status: 502 });
  }
}
