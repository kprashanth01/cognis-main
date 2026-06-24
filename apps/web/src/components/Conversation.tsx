"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import Turn from "./Turn";
import SavedTurn from "./SavedTurn";
import FollowupInput from "./FollowupInput";
import type { LengthMode, SavedMessage } from "@/lib/types";

type TurnRef = {
  id: string;
  query: string;
  model?: string;
  length?: LengthMode;
};

type Props = {
  initialQuery: string;
  sessionId: string;
  model?: string;
  length?: LengthMode;
  /** Existing messages loaded from DB — if non-empty, skip initial generation */
  existingMessages?: SavedMessage[];
};

export default function Conversation({
  initialQuery,
  sessionId,
  model,
  length,
  existingMessages = [],
}: Props) {
  const hasHistory = existingMessages.length > 0;

  // Pair up user/assistant messages from history
  const savedPairs = (() => {
    const pairs: {
      question: string;
      answer: string;
      sources: SavedMessage["sources"];
      images: SavedMessage["images"];
    }[] = [];
    for (let i = 0; i < existingMessages.length - 1; i += 2) {
      const u = existingMessages[i];
      const a = existingMessages[i + 1];
      if (u?.role === "user" && a?.role === "assistant") {
        pairs.push({
          question: u.content,
          answer: a.content,
          sources: a.sources,
          images: a.images,
        });
      }
    }
    return pairs;
  })();

  // Live turns appended by the user after history
  const [turns, setTurns] = useState<TurnRef[]>(
    // If no history: start immediately with initial query
    hasHistory ? [] : [{ id: crypto.randomUUID(), query: initialQuery, model, length }],
  );
  const [activeStreaming, setActiveStreaming] = useState(!hasHistory);
  const [stopFn, setStopFn] = useState<(() => void) | null>(null);
  const bottomRef = useRef<HTMLDivElement>(null);

  const lastTurn = turns[turns.length - 1];
  const lastModel = lastTurn?.model ?? model ?? "qwen2.5:1.5b";
  const lastLength = lastTurn?.length ?? length ?? "medium";

  const addTurn = useCallback((query: string, turnModel: string, turnLength: LengthMode) => {
    setTurns((prev) => [
      ...prev,
      { id: crypto.randomUUID(), query, model: turnModel, length: turnLength },
    ]);
    setActiveStreaming(true);
    setStopFn(null);
  }, []);

  const onTurnComplete = useCallback(() => {
    setActiveStreaming(false);
    setStopFn(null);
  }, []);

  // Called by the active Turn when it starts streaming
  const onStreamStart = useCallback((abort: () => void) => {
    setStopFn(() => abort);
  }, []);

  const handleStop = useCallback(() => {
    stopFn?.();
    setActiveStreaming(false);
    setStopFn(null);
  }, [stopFn]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [turns.length, savedPairs.length]);

  return (
    <div className="flex flex-col gap-10">
      {/* Historic turns (loaded from DB, no streaming) */}
      {savedPairs.map((pair, i) => (
        <SavedTurn
          key={i}
          question={pair.question}
          answer={pair.answer}
          sources={pair.sources}
          images={pair.images}
        />
      ))}

      {/* Live turns */}
      <div className="flex flex-col gap-10">
        {turns.map((t, idx) => (
          <Turn
            key={t.id}
            query={t.query}
            sessionId={sessionId}
            model={t.model}
            length={t.length}
            onComplete={idx === turns.length - 1 ? onTurnComplete : undefined}
            onFollowup={
              idx === turns.length - 1
                ? (q) => addTurn(q, lastModel, lastLength)
                : undefined
            }
            onStreamStart={idx === turns.length - 1 ? onStreamStart : undefined}
          />
        ))}
      </div>

      <div ref={bottomRef} />

      <div className="sticky bottom-4 mt-4">
        <FollowupInput
          onSubmit={addTurn}
          onStop={handleStop}
          disabled={activeStreaming && !stopFn}
          streaming={activeStreaming}
          initialModel={lastModel}
          initialLength={lastLength}
        />
      </div>
    </div>
  );
}
