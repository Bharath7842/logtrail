"use client";
import { ArrowUp, CircleCheck, OctagonAlert, RefreshCw, Sparkles, Square, TriangleAlert, X } from "lucide-react";
import * as React from "react";
import { Answer, EngineHelp, EnginePicker, useEngines } from "@/components/ask-ai";
import { api, apiLines } from "@/lib/api";
import type { Health, Level, Server } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Badge, Button, Input, Notice, Tabs, TabsList, TabsTrigger } from "./ui";

export const LEVELS = {
  ok: { label: "No problems found", badge: "success", icon: CircleCheck, ink: "text-foreground", fill: "bg-foreground", track: "bg-foreground/10" },
  warning: { label: "Needs attention", badge: "warning", icon: TriangleAlert, ink: "text-warning", fill: "bg-warning", track: "bg-warning/15" },
  critical: { label: "Critical", badge: "danger", icon: OctagonAlert, ink: "text-danger", fill: "bg-danger", track: "bg-danger/15" },
} as const;

export function size(kb: number) {
  const [value, unit] = kb >= 1024 ** 3 ? [kb / 1024 ** 3, "TB"] : kb >= 1024 ** 2 ? [kb / 1024 ** 2, "GB"] : [kb / 1024, "MB"];
  return `${value >= 100 || unit === "MB" ? Math.round(value) : value.toFixed(1)} ${unit}`;
}

function upFor(seconds: number) {
  const [days, hours, minutes] = [Math.floor(seconds / 86400), Math.floor((seconds % 86400) / 3600), Math.floor((seconds % 3600) / 60)];
  const say = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;
  return days ? say(days, "day") : hours ? say(hours, "hour") : say(minutes, "minute");
}

/** Fills from empty when it first shows, and moves to the new value on a refresh. */
function useFill(percent: number) {
  const [shown, setShown] = React.useState(0);
  React.useEffect(() => { const id = requestAnimationFrame(() => setShown(percent)); return () => cancelAnimationFrame(id); }, [percent]);
  return Math.min(100, Math.max(0, shown));
}

export function Ring({ percent, level }: { percent: number; level: Level }) {
  const shown = useFill(percent);
  const round = 2 * Math.PI * 42;
  return (
    <div className={cn("relative size-28 shrink-0", LEVELS[level].ink)}>
      <svg viewBox="0 0 100 100" className="size-full -rotate-90" aria-hidden>
        <circle cx="50" cy="50" r="42" fill="none" stroke="currentColor" strokeWidth="7" opacity="0.12" />
        {percent > 0 && <circle cx="50" cy="50" r="42" fill="none" stroke="currentColor" strokeWidth="7" strokeLinecap="round" strokeDasharray={round} strokeDashoffset={round * (1 - shown / 100)} className="transition-[stroke-dashoffset] duration-700 ease-out" />}
      </svg>
      <span className="absolute inset-0 flex items-center justify-center text-2xl font-semibold tracking-tight text-foreground">{Math.round(percent)}<span className="text-sm font-medium text-muted-foreground">%</span></span>
    </div>
  );
}

export function Tile({ label, level, detail, children }: { label: string; level: Level; detail: string; children: React.ReactNode }) {
  const Icon = LEVELS[level].icon;
  return (
    <div className="flex min-w-0 flex-col items-center gap-2 px-2 py-4 text-center" data-testid="health-tile">
      <div className="flex h-28 items-center justify-center">{children}</div>
      <div className="w-full min-w-0">
        <p className="flex items-center justify-center gap-1 text-sm font-medium">{level !== "ok" && <Icon className={cn("size-3.5 shrink-0", LEVELS[level].ink)} aria-label={LEVELS[level].label} />}<span className="truncate" title={label}>{label}</span></p>
        <p className="text-xs text-muted-foreground">{detail}</p>
      </div>
    </div>
  );
}

export const Missing = () => <span className="text-sm text-muted-foreground">Not available</span>;

export function Bar({ percent, level = "ok" }: { percent: number; level?: Level }) {
  const shown = useFill(percent);
  return <div className={cn("h-1.5 overflow-hidden rounded-full", LEVELS[level].track)} aria-hidden><div className={cn("h-full rounded-full transition-[width] duration-700 ease-out", LEVELS[level].fill)} style={{ width: `${shown}%` }} /></div>;
}

function Tiles({ h }: { h: Health }) {
  const level = (about: string): Level => h.problems.find((p) => p.about === about)?.level ?? "ok";
  const cores = h.cores ? `${h.cores} core${h.cores === 1 ? "" : "s"}` : "";
  const disk = h.disks[0];
  return (
    <div className="grid grid-cols-2 rounded-xl border sm:grid-cols-4">
      <Tile label="CPU" level={level("cpu")} detail={cores}>{h.cpu_percent === null ? <Missing /> : <Ring percent={h.cpu_percent} level={level("cpu")} />}</Tile>
      <Tile label="Memory" level={level("memory")} detail={h.memory ? `${size(h.memory.used_kb)} of ${size(h.memory.total_kb)}` : ""}>{h.memory ? <Ring percent={h.memory.percent} level={level("memory")} /> : <Missing />}</Tile>
      <Tile label={disk ? `Disk ${disk.mount}` : "Disk"} level={disk?.level ?? "ok"} detail={disk ? `${size(disk.used_kb)} of ${size(disk.total_kb)}` : ""}>{disk ? <Ring percent={disk.percent} level={disk.level} /> : <Missing />}</Tile>
      <Tile label="Load" level={level("load")} detail={h.load ? `over 5 minutes${cores && `, for ${cores}`}` : ""}>
        {h.load ? (
          <div>
            <p className="text-4xl font-semibold tracking-tight">{h.load[1].toFixed(1)}</p>
            <p className="mt-1 text-xs text-muted-foreground">1 min {h.load[0].toFixed(1)}<br />15 min {h.load[2].toFixed(1)}</p>
          </div>
        ) : <Missing />}
      </Tile>
    </div>
  );
}

function Disks({ h }: { h: Health }) {
  return (
    <section className="min-w-0">
      <h3 className="mb-3 flex h-9 items-center text-sm font-semibold">Disks</h3>
      <ul className="flex flex-col gap-3.5">
        {h.disks.map((d) => (
          <li key={d.mount}>
            <div className="mb-1.5 flex items-baseline justify-between gap-3 text-sm">
              <span className="truncate font-mono text-xs" title={d.mount}>{d.mount}</span>
              <span className="shrink-0 text-xs text-muted-foreground tabular-nums">{size(d.used_kb)} of {size(d.total_kb)} <span className="ml-1 inline-block w-9 text-right text-sm font-medium text-foreground">{Math.round(d.percent)}%</span></span>
            </div>
            <Bar percent={d.percent} level={d.level} />
          </li>
        ))}
      </ul>
      {!h.disks.length && <p className="text-sm text-muted-foreground">The disks could not be read.</p>}
      {h.memory && h.memory.swap_total_kb > 0 && <p className="mt-4 text-xs text-muted-foreground">Swap: {size(h.memory.swap_used_kb)} of {size(h.memory.swap_total_kb)} used</p>}
      {h.failed_services === null && <p className="mt-4 text-xs text-muted-foreground">Failed services can&apos;t be listed: systemd is not running or not readable.</p>}
      {h.failed_services?.length === 0 && <p className="mt-4 text-xs text-muted-foreground">No failed services.</p>}
    </section>
  );
}

function Processes({ h }: { h: Health }) {
  const [by, setBy] = React.useState<"cpu" | "memory">("cpu");
  const rows = [...h.processes].sort((a, b) => (by === "cpu" ? b.cpu_percent - a.cpu_percent || b.memory_kb - a.memory_kb : b.memory_kb - a.memory_kb)).slice(0, 6);
  return (
    <section className="min-w-0">
      <div className="mb-3 flex items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">Top processes</h3>
        <Tabs value={by} onValueChange={(v) => setBy(v as "cpu" | "memory")}><TabsList aria-label="Sort processes by"><TabsTrigger value="cpu">CPU</TabsTrigger><TabsTrigger value="memory">Memory</TabsTrigger></TabsList></Tabs>
      </div>
      <table className="w-full table-fixed text-sm">
        <thead className="sr-only"><tr><th>Process</th><th>CPU</th><th>Memory</th></tr></thead>
        <tbody>
          {rows.map((p) => (
            <tr key={p.pid} className="border-b last:border-0">
              <td className="truncate py-1.5 pr-2" title={`${p.name}, process ${p.pid}`}>{p.name}</td>
              <td className={cn("w-16 py-1.5 text-right tabular-nums", by !== "cpu" && "text-muted-foreground")}>{p.cpu_percent.toFixed(1)}%</td>
              <td className={cn("w-20 py-1.5 text-right tabular-nums", by !== "memory" && "text-muted-foreground")}>{size(p.memory_kb)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {!h.all_processes && <p className="mt-2 text-xs text-muted-foreground">This user sees only its own processes on the server.</p>}
    </section>
  );
}

const SHOWN = 8;
type Message = { role: "user" | "assistant"; content: string };

type Reading = { checked_at: string; level: Level; problems: { level: Level; text: string }[] };
/** `sent` is what else goes to the model besides the numbers. */
type Asking = { what: "server" | "cluster"; example: string; sent: string };

/** Explains the reading on the screen, and nothing else. The model runs only when asked. */
function Explain({ path, what, example, sent, health }: Asking & { path: string; health: Reading }) {
  const ai = useEngines();
  const [messages, setMessages] = React.useState<Message[]>([]);
  const [draft, setDraft] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const stop = React.useRef<AbortController | null>(null);
  React.useEffect(() => () => stop.current?.abort(), []);

  async function ask(question: string) {
    if (!question.trim() || busy || !ai.picked?.ready) return;
    const talk: Message[] = [...messages.filter((m) => m.content), { role: "user", content: question.trim() }];
    let answer = "";
    const show = () => setMessages([...talk, { role: "assistant", content: answer }]);
    show();
    setDraft(""); setError(""); setBusy(true);
    const abort = (stop.current = new AbortController());
    try {
      await apiLines(`${path}/ask`, { engine: ai.engine, messages: talk, health }, (e) => {
        if (e.text) { answer += e.text; show(); }
      }, abort.signal);
    } catch (e: any) {
      if (abort.signal.aborted) { answer = `${answer}\n\n(Stopped)`.trim(); show(); }
      else setError(e.message);
    }
    setBusy(false);
  }

  return (
    <section className="flex flex-col gap-3 rounded-xl bg-muted/60 p-4" data-testid="health-ai">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="mr-auto flex items-center gap-2 text-sm font-semibold"><Sparkles className="size-4" /> What does this mean?</h3>
        <EnginePicker ai={ai} disabled={busy} className="w-full sm:w-56" />
        {!messages.length && <Button disabled={!ai.picked?.ready} onClick={() => ask(`Explain the health of this ${what}.`)}>Explain with AI</Button>}
      </div>
      <EngineHelp ai={ai} />
      {messages.length > 0 && (
        <div className="flex flex-col gap-3" aria-live="polite" aria-busy={busy}>
          {messages.map((m, i) => m.role === "user" ? (
            i > 0 && <p key={i} className="max-w-[80%] self-end rounded-2xl border bg-background px-3 py-2 text-sm [overflow-wrap:anywhere]">{m.content}</p>
          ) : m.content ? <div key={i} className="max-w-[75ch]" data-testid="health-answer"><Answer text={m.content} /></div>
            : busy && <p key={i} className="flex items-center gap-2 text-sm text-muted-foreground"><span className="size-3 animate-spin rounded-full border-2 border-primary border-t-transparent" /> Reading the numbers…</p>)}
        </div>
      )}
      <Notice strong>{error || ai.error}</Notice>
      <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); ask(draft); }}>
        <Input aria-label={`Question about this ${what}`} value={draft} onChange={(e) => setDraft(e.target.value)} placeholder={messages.length ? "Ask a follow-up question" : `Or ask, like: ${example}`} />
        {busy ? <Button variant="outline" onClick={() => stop.current?.abort()}><Square /> Stop</Button>
          : <Button type="submit" variant="outline" disabled={!draft.trim() || !ai.picked?.ready}><ArrowUp /> Ask</Button>}
      </form>
      {ai.picked && <p className="text-xs text-muted-foreground">{ai.picked.local ? "These numbers stay with your own Ollama." : `These numbers and ${sent} are sent to Anthropic when you ask.`} The AI can&apos;t run anything on the {what}.</p>}
    </section>
  );
}

function Loading({ what }: { what: string }) {
  return (
    <div role="status" aria-label={`Reading the ${what}`} className="flex animate-pulse flex-col gap-5">
      <div className="grid grid-cols-2 rounded-xl border sm:grid-cols-4">
        {[0, 1, 2, 3].map((i) => <div key={i} className="flex flex-col items-center gap-3 px-2 py-4"><div className="size-28 rounded-full border-8 border-muted" /><div className="h-3 w-16 rounded bg-muted" /><div className="h-3 w-24 rounded bg-muted" /></div>)}
      </div>
      <div className="grid gap-8 sm:grid-cols-2">{[0, 1].map((i) => <div key={i} className="flex flex-col gap-4">{[0, 1, 2, 3].map((k) => <div key={k} className="h-4 rounded bg-muted" />)}</div>)}</div>
    </div>
  );
}

/** One server's or cluster's health in a pop-up, read when it opens and on Refresh. */
export function HealthDialog<H extends Reading>({ name, path, reading, facts, onClose, children, ...asking }: Asking & {
  name: string; path: string; reading: string; facts: (h: H) => (string | false | null)[]; onClose: () => void; children: (h: H) => React.ReactNode;
}) {
  const [health, setHealth] = React.useState<H | null>(null);
  const [all, setAll] = React.useState(false);
  const [busy, setBusy] = React.useState(true);
  const [error, setError] = React.useState("");
  const dialog = React.useRef<HTMLDialogElement>(null);

  const load = React.useCallback(async () => {
    setBusy(true); setError("");
    try { setHealth(await api<H>(path, "POST")); } catch (e: any) { setError(e.message); }
    setBusy(false);
  }, [path]);
  React.useEffect(() => { load(); }, [load]);
  // The browser keeps the focus inside, and closing before it goes away gives the focus back to the button.
  React.useLayoutEffect(() => {
    const d = dialog.current;
    if (d && !d.open) d.showModal();
    return () => d?.close();
  }, []);

  const level = health && LEVELS[health.level];
  return (
    <dialog ref={dialog} aria-label={`Health of ${name}`} data-testid="health"
      className="m-0 h-dvh max-h-none w-screen max-w-none overflow-y-auto overscroll-contain bg-transparent p-3 text-foreground backdrop:bg-black/40 md:p-8"
      onCancel={(e) => { e.preventDefault(); onClose(); }} onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="mx-auto flex w-full max-w-4xl animate-rise flex-col gap-5 rounded-2xl border bg-background p-4 shadow-xl md:p-6">
        <header className="flex items-start gap-2">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <h2 className="text-xl font-semibold tracking-tight [overflow-wrap:anywhere]">{name}</h2>
              {level && <Badge variant={level.badge} data-testid="health-level"><level.icon /> {level.label}</Badge>}
            </div>
            <p className="mt-1 text-sm text-muted-foreground">
              {health ? [...facts(health), `checked at ${new Date(health.checked_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}`].filter(Boolean).join(", ") : busy ? reading : "Not checked"}
            </p>
          </div>
          <Button variant="outline" size="sm" disabled={busy} onClick={load}><RefreshCw className={cn(busy && "animate-spin")} /><span className="sr-only sm:not-sr-only">{busy ? "Checking…" : "Refresh"}</span></Button>
          <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}><X /></Button>
        </header>

        {error && <Notice strong><span className="flex flex-wrap items-center gap-3"><span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{health && "Could not refresh, so these are the earlier numbers. "}{error}</span><Button size="sm" variant="outline" className="text-foreground" disabled={busy} onClick={load}>Try again</Button></span></Notice>}
        {!health && busy && <Loading what={asking.what} />}
        {health && (
          <>
            <div className={cn("flex flex-col gap-5 transition-opacity", busy && "opacity-60")}>
              {health.problems.length > 0 && (
                <ul className={cn("flex flex-col gap-1.5 rounded-xl border px-4 py-3 text-sm font-medium", health.level === "critical" ? "border-danger/25 bg-danger/5" : "border-warning/25 bg-warning/5")} data-testid="health-problems">
                  {(all ? health.problems : health.problems.slice(0, SHOWN)).map((p) => {
                    const { icon: Icon, ink, label } = LEVELS[p.level];
                    return <li key={p.text} className="flex items-start gap-2"><Icon className={cn("mt-0.5 size-4 shrink-0", ink)} aria-label={label} /><span className="[overflow-wrap:anywhere]">{p.text}</span></li>;
                  })}
                  {health.problems.length > SHOWN && <li><button type="button" aria-expanded={all} className="cursor-pointer text-xs underline underline-offset-4" onClick={() => setAll(!all)}>{all ? "Show fewer" : `Show all ${health.problems.length}`}</button></li>}
                </ul>
              )}
              {children(health)}
            </div>
            {/* A new reading starts a new talk: the old one was about other numbers. */}
            <Explain key={health.checked_at} path={path} health={health} {...asking} />
          </>
        )}
      </div>
    </dialog>
  );
}

export function ServerHealth({ server, onClose }: { server: Server; onClose: () => void }) {
  return (
    <HealthDialog<Health> name={server.name} path={`/servers/${server.id}/health`} reading="Reading CPU, memory, disks and processes…" onClose={onClose}
      facts={(h) => [h.os, h.uptime_seconds !== null && `up ${upFor(h.uptime_seconds)}`]}
      what="server" example="why is memory high?" sent="the names of processes, folders and services">
      {(h) => (
        <>
          <Tiles h={h} />
          <div className="grid gap-x-10 gap-y-6 sm:grid-cols-2"><Disks h={h} /><Processes h={h} /></div>
        </>
      )}
    </HealthDialog>
  );
}
