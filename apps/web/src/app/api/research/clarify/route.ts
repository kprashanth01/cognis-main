import { NextRequest, NextResponse } from "next/server";

export const dynamic = "force-dynamic";
export const runtime = "nodejs";

const CORE_URL = process.env.CORE_URL ?? "http://127.0.0.1:8080";

export async function POST(req: NextRequest) {
  try {
    const body = await req.json();
    const res = await fetch(`${CORE_URL}/research/clarify`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(20_000),
    });

    return NextResponse.json(await res.json(), { status: res.status });
  } catch (e) {
    const msg = e instanceof Error ? e.message : "core unreachable";
    return NextResponse.json({ error: msg, questions: [] }, { status: 200 });
  }
}
