import { NextRequest, NextResponse } from "next/server";

const CORE_URL = process.env.CORE_URL ?? "http://127.0.0.1:8080";

// GET /api/sessions  → list sessions for sidebar
export async function GET() {
  try {
    const res = await fetch(`${CORE_URL}/sessions`, { cache: "no-store" });
    if (!res.ok) return NextResponse.json([], { status: 200 });
    const data = await res.json();
    return NextResponse.json(data);
  } catch {
    return NextResponse.json([], { status: 200 });
  }
}

// POST /api/sessions  → create session, returns {id, title}
export async function POST(req: NextRequest) {
  try {
    const body = await req.json();
    const res = await fetch(`${CORE_URL}/sessions`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      const fallback = { id: crypto.randomUUID(), title: body.title ?? "New thread" };
      return NextResponse.json(fallback, { status: 201 });
    }
    return NextResponse.json(await res.json(), { status: 201 });
  } catch {
    const fallback = { id: crypto.randomUUID(), title: "New thread" };
    return NextResponse.json(fallback, { status: 201 });
  }
}
