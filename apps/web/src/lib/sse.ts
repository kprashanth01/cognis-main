import type { StreamEvent, LengthMode } from "./types";

export async function* streamAsk(
  query: string,
  sessionId?: string,
  signal?: AbortSignal,
  model?: string,
  length: LengthMode = "medium",
): AsyncGenerator<StreamEvent> {
  const res = await fetch("/api/ask", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ query, session_id: sessionId, model, length }),
    signal,
  });

  if (!res.ok || !res.body) {
    yield { type: "error", data: `HTTP ${res.status}` };
    return;
  }

  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";

  while (true) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });

    const events = buffer.split("\n\n");
    buffer = events.pop() ?? "";

    for (const raw of events) {
      const lines = raw.split("\n");
      let event = "message";
      const dataParts: string[] = [];
      for (const line of lines) {
        if (line.startsWith("event:")) {
          event = line.slice(6).trim();
        } else if (line.startsWith("data:")) {
          // SSE spec: strip exactly ONE leading space if present.
          // Preserves whitespace inside tokens (e.g. " Rust" stays " Rust").
          dataParts.push(line.startsWith("data: ") ? line.slice(6) : line.slice(5));
        }
      }
      // Multi-line data fields are joined with newline per spec.
      const data = dataParts.join("\n");
      if (!data && event !== "done") continue;

      switch (event) {
        case "status":
          yield { type: "status", data };
          break;
        case "sources":
          try {
            yield { type: "sources", data: JSON.parse(data) };
          } catch {
            yield { type: "error", data: "bad sources payload" };
          }
          break;
        case "source_progress":
          try {
            yield { type: "source_progress", data: JSON.parse(data) };
          } catch {
            // ignore
          }
          break;
        case "images":
          try {
            yield { type: "images", data: JSON.parse(data) };
          } catch {
            // ignore
          }
          break;
        case "followups":
          try {
            yield { type: "followups", data: JSON.parse(data) };
          } catch {
            // ignore
          }
          break;
        case "token":
          yield { type: "token", data };
          break;
        case "error":
          yield { type: "error", data };
          break;
        case "done":
          yield { type: "done", data };
          return;
        default:
          break;
      }
    }
  }
}
