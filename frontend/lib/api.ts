export class ApiError extends Error {
  constructor(message: string, public status: number) {
    super(message);
  }
}

/** Reads an answer that comes as one JSON object per line, handing over each as it arrives. */
export async function apiLines(path: string, body: unknown, onLine: (line: any) => void, signal?: AbortSignal): Promise<void> {
  const res = await fetch(`/api${path}`, { method: "POST", credentials: "same-origin", signal, headers: { "x-requested-with": "logtrail", "content-type": "application/json" }, body: JSON.stringify(body) });
  if (!res.ok || !res.body) throw new ApiError((await res.json().catch(() => null))?.error || res.statusText, res.status);
  const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
  let rest = "";
  let done = false;
  for (;;) {
    const part = await reader.read();
    if (part.done) break;
    const lines = (rest + part.value).split("\n");
    rest = lines.pop() ?? "";
    for (const line of lines.filter(Boolean)) {
      const data = JSON.parse(line);
      if (data.error) throw new ApiError(data.error, 200);
      done ||= !!data.done;
      onLine(data);
    }
  }
  if (!done) throw new ApiError("Lost the connection before the answer was complete", 0);
}

export async function api<T = any>(path: string, method = "GET", body?: unknown): Promise<T> {
  const res = await fetch(`/api${path}`, {
    method,
    credentials: "same-origin",
    headers: { "x-requested-with": "logtrail", ...(body !== undefined ? { "content-type": "application/json" } : {}) },
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  let data: any = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = { error: text };
  }
  if (!res.ok) {
    if (res.status === 401 && !path.startsWith("/auth/") && typeof window !== "undefined") window.location.href = "/login/";
    throw new ApiError(data?.error || res.statusText, res.status);
  }
  return data as T;
}
