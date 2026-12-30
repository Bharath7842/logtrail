"use client";
import { ArrowUp, Check, ChevronRight, ListChecks, Sparkles, Square, TriangleAlert, Wrench } from "lucide-react";
import * as React from "react";
import { when } from "@/components/results";
import { api, apiLines } from "@/lib/api";
import type { Project, ProjectPod, Results } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Badge, Button, Notice, Select, Textarea } from "./ui";

type Engine = { id: string; label: string; local: boolean; ready: boolean; help: string };
type Tool = { name: string; input: Record<string, unknown>; result?: string; ok?: boolean };
type Step = ProjectPod & { log: string; timestamp: string | null; text: string; error: boolean };
type Message = { role: "user" | "assistant"; content: string; tools: Tool[]; steps?: Step[]; leftOut?: string[] };

const STARTERS = [
  "What happened, and at what time?",
  "Build the steps from these logs",
  "Where did it fail, and why?",
  "Search all logs for errors around that time",
];
const REMEMBER = "logtrail-ai-model";
const DOING: Record<string, string> = { timeline: "Read the timeline", list_logs: "Listed the logs", open_log: "Opened", grep_logs: "Searched all logs for", propose_steps: "Built the steps" };

/** **bold** and `code`; everything else stays plain text, so nothing in a log can become a link or HTML. */
function inline(text: string) {
  return text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).map((p, i) =>
    p.startsWith("**") && p.length > 4 ? <strong key={i}>{p.slice(2, -2)}</strong>
      : p.startsWith("`") && p.length > 2 ? <code key={i} className="rounded bg-muted px-1 font-mono text-[0.85em] [overflow-wrap:anywhere]">{p.slice(1, -1)}</code>
        : p);
}

/** The model's answer: headings, lists and paragraphs, line by line. */
export function Answer({ text }: { text: string }) {
  return (
    <div className="flex flex-col gap-1.5 text-sm leading-6 [overflow-wrap:anywhere]">
      {text.split("\n").filter((l) => l.trim()).map((line, i) => {
        const heading = /^\s*#{1,6}\s+(.*)/.exec(line);
        if (heading) return <p key={i} className="mt-1 font-semibold">{inline(heading[1])}</p>;
        const item = /^(\s*)([-*•]|\d+[.)])\s+(.*)/.exec(line);
        if (item) return <div key={i} className={cn("flex gap-2", item[1].length > 1 && "pl-6")}><span className="min-w-4 shrink-0 text-right text-muted-foreground">{/\d/.test(item[2]) ? item[2] : "•"}</span><span className="min-w-0">{inline(item[3])}</span></div>;
        return <p key={i}>{inline(line)}</p>;
      })}
    </div>
  );
}

function ToolRow({ tool, busy }: { tool: Tool; busy: boolean }) {
  const what = tool.input.text ?? tool.input.log ?? tool.input.name_has ?? "";
  return (
    <li className="flex items-baseline gap-2 text-xs text-muted-foreground" data-testid="ai-tool">
      {tool.ok === false ? <TriangleAlert className="size-3 shrink-0 translate-y-0.5 text-warning" /> : <Wrench className="size-3 shrink-0 translate-y-0.5" />}
      <span className="min-w-0 [overflow-wrap:anywhere]">
        {DOING[tool.name] ?? tool.name}{what !== "" && tool.name !== "propose_steps" && <> <code className="font-mono text-foreground">{String(what).split("\n").join(" | ")}</code></>}
        {tool.result ? (tool.name === "grep_logs" || tool.ok === false) && <>: {tool.result}</> : busy && "…"}
      </span>
    </li>
  );
}

/** The steps the model built, checked against the logs. They become the project's steps only when the user says so. */
function StepsCard({ steps, leftOut = [], project, onSaved }: { steps: Step[]; leftOut?: string[]; project?: Project; onSaved: () => void }) {
  const [before, setBefore] = React.useState<ProjectPod[] | null>(null);
  const [saving, setSaving] = React.useState(false);
  const [error, setError] = React.useState("");
  async function save(pods: ProjectPod[], undo: ProjectPod[] | null) {
    setSaving(true); setError("");
    try {
      await api(`/projects/${project!.id}`, "PUT", { ...project, pods });
      setBefore(undo);
      onSaved();
    } catch (e: any) {
      setError(e.message);
    }
    setSaving(false);
  }
  return (
    <section className="rounded-xl border" data-testid="ai-steps">
      <header className="flex items-center gap-2 border-b px-3 py-2 text-sm font-medium"><ListChecks className="size-4" /> {steps.length} step{steps.length === 1 ? "" : "s"} from the logs</header>
      <ol className="flex flex-col p-3">
        {steps.map((s, i) => (
          <li key={i} className="relative pb-3 pl-8 last:pb-0">
            {i < steps.length - 1 && <span className="absolute top-5 bottom-0 left-[0.6rem] w-px bg-border" />}
            <span className={cn("absolute top-0.5 left-0 flex size-5 items-center justify-center rounded-full bg-foreground text-[10px] font-semibold text-background", s.error && "bg-danger")}>{i + 1}</span>
            <div className="flex items-start gap-3">
              <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                <div className="text-xs text-muted-foreground">{s.name || s.log}</div>
                <div className="text-sm">{s.text}</div>
                <div className="text-xs text-muted-foreground">{s.log} · line has <code className="font-mono">{s.line_has}</code></div>
              </div>
              <span className="flex items-center gap-2 font-mono text-xs whitespace-nowrap">{when(s.timestamp)}{s.error && <Badge variant="danger">error</Badge>}</span>
            </div>
          </li>
        ))}
      </ol>
      {leftOut.length > 0 && (
        <details className="border-t px-3 py-2 text-xs text-muted-foreground">
          <summary className="cursor-pointer">{leftOut.length} left out: a project step needs a line with the searched ID</summary>
          <ul className="mt-1 list-disc pl-4 [overflow-wrap:anywhere]">{leftOut.map((l, i) => <li key={i}>{l}</li>)}</ul>
        </details>
      )}
      {project && (
        <footer className="flex flex-wrap items-center gap-2 border-t px-3 py-2 text-xs text-muted-foreground">
          {before ? (
            <>
              <span className="flex items-center gap-1 font-medium text-foreground" role="status"><Check className="size-3" /> Saved in {project.name}. Search again to see them.</span>
              <Button size="sm" variant="outline" disabled={saving} onClick={() => save(before, null)}>Undo</Button>
            </>
          ) : (
            <>
              <Button size="sm" disabled={saving} onClick={() => save(steps.map(({ workload, name, script, line_has }) => ({ workload, name, script, line_has })), project.pods)}>Use as project steps</Button>
              <span>Replaces the {project.pods.length} step{project.pods.length === 1 ? "" : "s"} of {project.name}. You can undo it here.</span>
            </>
          )}
          {error && <span className="w-full font-medium text-danger" role="alert">{error}</span>}
        </footer>
      )}
    </section>
  );
}

/** The models that can answer, and the one last picked in this browser. */
export function useEngines() {
  const [engines, setEngines] = React.useState<Engine[] | null>(null);
  const [engine, setEngine] = React.useState("");
  const [error, setError] = React.useState("");
  const load = React.useCallback(() => {
    api<Engine[]>("/ai/models").then((list) => {
      setEngines(list);
      const saved = localStorage.getItem(REMEMBER);
      setEngine((now) => now || (list.find((e) => e.id === saved && e.ready) ?? list.find((e) => e.local && e.ready))?.id || list[0]?.id || "");
    }).catch((e) => setError(e.message));
  }, []);
  React.useEffect(load, [load]);
  const pick = (id: string) => { setEngine(id); localStorage.setItem(REMEMBER, id); };
  return { engines, engine, pick, load, error, picked: engines?.find((e) => e.id === engine) };
}

export function EnginePicker({ ai, disabled, className }: { ai: ReturnType<typeof useEngines>; disabled: boolean; className?: string }) {
  return (
    <Select aria-label="AI model" className={cn("w-60", className)} value={ai.engine} disabled={disabled} onChange={(e) => ai.pick(e.target.value)}>
      {!ai.engines && <option value="">{ai.error ? "No models" : "Loading models…"}</option>}
      {ai.engines?.map((e) => <option key={e.id} value={e.id}>{e.label}{e.ready ? "" : " - not set up"}</option>)}
    </Select>
  );
}

/** What to do when the picked model can't be used yet. */
export function EngineHelp({ ai }: { ai: ReturnType<typeof useEngines> }) {
  if (!ai.picked || ai.picked.ready) return null;
  return <Notice><span className="flex flex-wrap items-center gap-2">{ai.picked.help} <Button size="sm" variant="outline" onClick={ai.load}>Check again</Button></span></Notice>;
}

/** A chat about one search. The model looks through the logs itself, read-only, and shows what it is doing. */
export function AskAi({ results, project, onSaved }: { results: Results; project?: Project; onSaved: () => void }) {
  const ai = useEngines();
  const { engine, picked } = ai;
  const [messages, setMessages] = React.useState<Message[]>([]);
  const [draft, setDraft] = React.useState("");
  const [thinking, setThinking] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const stop = React.useRef<AbortController | null>(null);
  const end = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => () => stop.current?.abort(), []);
  React.useEffect(() => { if (messages.length) end.current?.scrollIntoView({ block: "nearest" }); }, [messages]);

  async function ask(question: string) {
    if (!question.trim() || busy || !picked?.ready) return;
    const talk = [...messages, { role: "user" as const, content: question.trim(), tools: [] }];
    // Only this answer changes from here on.
    let answer: Message = { role: "assistant", content: "", tools: [] };
    const show = (next: Partial<Message>) => { answer = { ...answer, ...next }; setMessages([...talk, answer]); };
    show({});
    setDraft(""); setError(""); setThinking(""); setBusy(true);
    const abort = (stop.current = new AbortController());
    try {
      await apiLines(`/search/${results.id}/ask`, { engine, messages: talk.filter((m) => m.content || m.steps).map(({ role, content, steps }) => ({ role, content: steps ? `[The user was shown a card with ${steps.length} steps.]\n${content}` : content })) }, (e) => {
        if (e.thinking) setThinking((t) => (t + e.thinking).slice(-300));
        if (e.text) show({ content: answer.content + e.text });
        if (e.clear) { show({ content: "" }); setThinking(""); }
        if (e.tool) show({ tools: [...answer.tools, { name: e.tool, input: e.input ?? {} }] });
        if ("result" in e) show({ tools: answer.tools.map((t, i) => (i === answer.tools.length - 1 ? { ...t, result: e.result, ok: e.ok } : t)) });
        if (e.steps) show({ steps: e.steps, leftOut: e.left_out });
      }, abort.signal);
    } catch (e: any) {
      if (abort.signal.aborted) show({ content: `${answer.content}\n\n(Stopped)`.trim() });
      else setError(e.message);
    }
    setBusy(false);
  }

  return (
    <div className="flex flex-1 flex-col gap-3" data-testid="ask-ai">
      <div className="flex flex-wrap items-center gap-2">
        <EnginePicker ai={ai} disabled={busy} />
        <span className="min-w-0 flex-1 text-xs text-muted-foreground">
          {picked && (picked.local ? "Log lines stay with your own Ollama." : "Log lines, including phone numbers in them, are sent to Anthropic. Passwords and tokens are hidden first.")}
        </span>
        {messages.length > 0 && <Button variant="ghost" size="sm" disabled={busy} onClick={() => { setMessages([]); setError(""); }}>New chat</Button>}
      </div>
      <EngineHelp ai={ai} />

      {!messages.length && (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 py-8 text-center">
          <Sparkles className="size-6 text-muted-foreground" />
          <p className="max-w-md text-sm text-muted-foreground">Ask what happened to {results.searched.join(", ")}. The AI reads the lines found and can search every log file and pod of this search again. It only reads.</p>
          <div className="flex flex-wrap justify-center gap-2">{STARTERS.map((s) => <Button key={s} variant="outline" size="sm" disabled={!picked?.ready} onClick={() => ask(s)}>{s}</Button>)}</div>
        </div>
      )}
      <div className="flex flex-col gap-4" aria-live="polite">
        {messages.map((m, i) => m.role === "user" ? (
          <p key={i} className="max-w-[80%] self-end rounded-2xl bg-muted px-3 py-2 text-sm whitespace-pre-wrap [overflow-wrap:anywhere]">{m.content}</p>
        ) : (
          <div key={i} className="flex flex-col gap-2" data-testid="ai-answer">
            {m.tools.length > 0 && (
              <details className="group" open={busy && i === messages.length - 1}>
                <summary className="flex cursor-pointer list-none items-center gap-1 text-xs text-muted-foreground hover:text-foreground"><ChevronRight className="size-3 transition-transform group-open:rotate-90" /> Looked in the logs {m.tools.length} time{m.tools.length === 1 ? "" : "s"}</summary>
                <ul className="mt-1 ml-1.5 flex flex-col gap-1 border-l pl-3">{m.tools.map((t, k) => <ToolRow key={k} tool={t} busy={busy} />)}</ul>
              </details>
            )}
            {m.steps && <StepsCard steps={m.steps} leftOut={m.leftOut} project={project} onSaved={onSaved} />}
            {m.content && <Answer text={m.content} />}
            {busy && i === messages.length - 1 && !m.content && (
              <div className="flex items-center gap-2 text-xs text-muted-foreground"><span className="size-3 shrink-0 animate-spin rounded-full border-2 border-primary border-t-transparent" /><span className="line-clamp-1">{thinking ? `Thinking: ${thinking.slice(-120)}` : "Thinking…"}</span></div>
            )}
          </div>
        ))}
        <div ref={end} />
      </div>
      <Notice strong>{error || ai.error}</Notice>
      <form className="sticky bottom-0 mt-auto flex items-end gap-2 bg-background pt-2" onSubmit={(e) => { e.preventDefault(); ask(draft); }}>
        <Textarea aria-label="Question" className="min-h-11" rows={1} value={draft} placeholder="Ask about these logs" onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); ask(draft); } }} />
        {busy ? <Button variant="outline" className="h-11" onClick={() => stop.current?.abort()}><Square /> Stop</Button>
          : <Button type="submit" className="h-11" disabled={!draft.trim() || !picked?.ready}><ArrowUp /> Ask</Button>}
      </form>
    </div>
  );
}
