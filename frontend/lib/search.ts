import { api } from "./api";
import type { Progress, Results } from "./types";

/** Starts a search, reports progress, and resolves with the results. */
export async function runSearch(request: unknown, onProgress: (p: Progress) => void, onStart?: (id: string) => void): Promise<Results> {
  const { id } = await api<{ id: string }>("/search/execute", "POST", request);
  onStart?.(id);
  await new Promise<void>((resolve, reject) => {
    const events = new EventSource(`/api/search/${id}/events`);
    events.onmessage = (e) => {
      const p: Progress = JSON.parse(e.data);
      onProgress(p);
      if (p.finished) {
        events.close();
        if (p.error && !p.error.includes("history")) reject(new Error(p.error));
        else resolve();
      }
    };
    events.onerror = () => {
      events.close();
      reject(new Error("Lost the connection to the server"));
    };
  });
  return api<Results>(`/search/results/${id}`);
}
