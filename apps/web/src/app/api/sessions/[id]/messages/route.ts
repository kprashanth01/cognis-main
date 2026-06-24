import { NextRequest, NextResponse } from "next/server";

const CORE_URL = process.env.CORE_URL ?? "http://127.0.0.1:8080";

export async function GET(
  _req: NextRequest,
  { params }: { params: Promise<{ id: string }> },
) {
  const { id } = await params;
  try {
    const res = await fetch(`${CORE_URL}/sessions/${id}/messages`, {
      cache: "no-store",
    });
    if (!res.ok) return NextResponse.json([]);
    return NextResponse.json(await res.json());
  } catch {
    return NextResponse.json([]);
  }
}
