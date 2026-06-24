import { NextRequest, NextResponse } from "next/server";

const CORE_URL = process.env.CORE_URL ?? "http://127.0.0.1:8080";

// PATCH /api/sessions/[id]  → rename, pin, archive
export async function PATCH(
  req: NextRequest,
  { params }: { params: Promise<{ id: string }> },
) {
  const { id } = await params;
  try {
    const body = await req.json();
    const res = await fetch(`${CORE_URL}/sessions/${id}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) return NextResponse.json({ ok: true });
    return NextResponse.json(await res.json());
  } catch {
    return NextResponse.json({ ok: true });
  }
}

// DELETE /api/sessions/[id]
export async function DELETE(
  _req: NextRequest,
  { params }: { params: Promise<{ id: string }> },
) {
  const { id } = await params;
  try {
    await fetch(`${CORE_URL}/sessions/${id}`, { method: "DELETE" });
  } catch { /* ignore */ }
  return NextResponse.json({ ok: true });
}
