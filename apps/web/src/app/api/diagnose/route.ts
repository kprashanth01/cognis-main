import { NextResponse } from "next/server";

export const dynamic = "force-dynamic";
export const runtime = "nodejs";

const CORE_URL = process.env.CORE_URL ?? "http://127.0.0.1:8080";

export async function GET() {
  try {
    const res = await fetch(`${CORE_URL}/diagnose`, {
      signal: AbortSignal.timeout(15_000),
    });
    return NextResponse.json(await res.json(), { status: res.status });
  } catch (e) {
    const msg = e instanceof Error ? e.message : "core unreachable";
    return NextResponse.json({ error: msg }, { status: 502 });
  }
}
