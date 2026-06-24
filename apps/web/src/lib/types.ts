export type Source = {
  id: number;
  url: string;
  title: string;
  snippet?: string;
  domain?: string;
  favicon?: string;
};

export type SourceProgress = {
  id: number;
  url: string;
  domain: string;
  phase: "done" | "snippet" | "failed";
  chars: number;
  completed: number;
  total: number;
};

export type ImageResult = {
  url: string;
  title: string;
  thumbnail: string;
  source: string;
};

export type SavedMessage = {
  role: string;
  content: string;
  sources?: Source[];
  images?: ImageResult[];
};

export type StreamEvent =
  | { type: "status"; data: string }
  | { type: "sources"; data: Source[] }
  | { type: "source_progress"; data: SourceProgress }
  | { type: "images"; data: ImageResult[] }
  | { type: "followups"; data: string[] }
  | { type: "token"; data: string }
  | { type: "done"; data: string }
  | { type: "error"; data: string };

export type LengthMode = "short" | "medium" | "long";

export type AskRequest = {
  query: string;
  session_id?: string;
  model?: string;
  length?: LengthMode;
};

export type Session = {
  id: string;
  title: string;
  pinned: boolean;
  archived: boolean;
  message_count: number;
  model: string | null;
  last_message_at: string | null;
  created_at: string;
  updated_at: string;
};

export type OllamaModel = {
  name: string;
  size?: number;
};
