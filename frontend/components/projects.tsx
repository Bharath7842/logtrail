"use client";
import { closestCenter, DndContext, KeyboardSensor, PointerSensor, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import { arrayMove, SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { ChevronRight, CopyPlus, FileDown, FileUp, GripVertical, Pencil, Plus, RefreshCw, Search, Server as ServerIcon, SlidersHorizontal, Sparkles, X } from "lucide-react";
import Link from "next/link";
import * as React from "react";
import { createPortal } from "react-dom";
import { AskAi } from "@/components/ask-ai";
import { DateTimePicker } from "@/components/date-time";
import { Shell } from "@/components/shell";
import { LogLine, ResultsView, when } from "@/components/results";
import { Badge, Button, Card, CardTitle, CheckRow, Input, Label, Notice, Select, Table, Td, Textarea, Th } from "@/components/ui";
import { api, apiLines } from "@/lib/api";
import { runSearch } from "@/lib/search";
import { importSteps, serverStep, skillMarkdown, stepLabel } from "@/lib/steps";
import type { Cluster, Hit, Pod, Progress, Project, ProjectPod, Results, Server, Source } from "@/lib/types";
import { cn } from "@/lib/utils";

const short = (workload: string) => stepLabel(workload);
/** The source a step reads: a pod, or a server's log files. */
const LabelContext = React.createContext<(w: string) => string>(short);
const COLUMNS = "grid-cols-[auto_1.5rem_minmax(8rem,1fr)_minmax(7rem,0.8fr)_minmax(12rem,2fr)_auto_auto]";
/** A step while it is edited; the key lets one pod have several steps. */
type Step = ProjectPod & { key: string };
let counter = 0;
const keyed = (p: ProjectPod): Step => ({ ...p, line_has: p.line_has ?? "", key: `s${++counter}` });
/** How long the request took, from the first step found to the last. */
function span(lines: { timestamp: string | null }[]): string {
  const times = lines.map((l) => (l.timestamp ? Date.parse(l.timestamp) : NaN)).filter((t) => !Number.isNaN(t));
  if (times.length < 2) return "-";
  const ms = Math.max(...times) - Math.min(...times);
  if (ms < 1000) return `${ms} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`;
  if (ms < 3_600_000) return `${Math.floor(ms / 60_000)} min ${Math.round((ms % 60_000) / 1000)} s`;
  return `${Math.floor(ms / 3_600_000)} h ${Math.round((ms % 3_600_000) / 60_000)} min`;
}

function PodRow({ pod, n, change, copy, remove }: { pod: Step; n: number; change: (p: Partial<ProjectPod>) => void; copy: () => void; remove: () => void }) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: pod.key });
  const label = React.useContext(LabelContext);
  const server = !!serverStep(pod.workload);
  return (
    <div ref={setNodeRef} style={{ transform: CSS.Transform.toString(transform), transition }} data-testid="project-pod"
      className={cn("grid items-center gap-2 rounded-lg border bg-background p-2", COLUMNS, isDragging && "relative z-10 shadow-lg")}>
      <button {...attributes} {...listeners} aria-label={`Move ${label(pod.workload)}`} className="cursor-grab touch-none text-muted-foreground active:cursor-grabbing">
        <GripVertical className="size-4" />
      </button>
      <span className="text-sm font-semibold">{n}</span>
      <div className="relative min-w-0">
        {server && <ServerIcon className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground" aria-hidden />}
        <Input aria-label={server ? "Log files name" : "Pod name"} title={server ? `Log files: ${label(pod.workload)}` : pod.workload} placeholder={label(pod.workload)} value={pod.name}
          className={cn(server && "pl-7")} onChange={(e) => change({ name: e.target.value })} />
      </div>
      <Input aria-label="Line has" placeholder="any line" value={pod.line_has} onChange={(e) => change({ line_has: e.target.value })} />
      <Input aria-label="Script" placeholder="Request @id received" value={pod.script} onChange={(e) => change({ script: e.target.value })} />
      <Button variant="ghost" size="icon" aria-label={`Add a step for ${label(pod.workload)}`} title={server ? "Add another step for these log files" : "Add another step for this pod"} onClick={copy}><CopyPlus /></Button>
      <Button variant="ghost" size="icon" aria-label={`Remove step ${n}`} onClick={remove}><X /></Button>
    </div>
  );
}

const EXAMPLE = `{
  "version": 1,
  "steps": [
    { "pod": "order-service", "line_has": "ORDER_CREATED", "script": "Order @id created", "name": "Created" }
  ]
}`;
const ROW_BADGE = { ok: "success", tidied: "default", skipped: "danger", duplicate: "muted" } as const;

/** Paste or upload a logtrail-steps.json; it is checked as it changes, and only valid steps can be imported. */
function ImportDialog({ workloads, labels, current, onImport, onClose }: { workloads: () => Promise<string[]>; labels: Record<string, string>; current: number; onImport: (steps: ProjectPod[], note: string) => void; onClose: () => void }) {
  const [text, setText] = React.useState("");
  const [known, setKnown] = React.useState<string[] | null>(null);
  const [loadError, setLoadError] = React.useState("");
  const file = React.useRef<HTMLInputElement>(null);
  React.useEffect(() => { workloads().then(setKnown).catch((e) => setLoadError(`Could not read the pods: ${e.message}`)); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const check = React.useMemo(() => {
    if (!text.trim() || !known) return null;
    let json: unknown;
    try {
      json = JSON.parse(text);
    } catch (e: any) {
      return { error: `This is not valid JSON: ${e.message}` };
    }
    try {
      return { result: importSteps(json, known, labels) };
    } catch (e: any) {
      return { error: e.message as string };
    }
  }, [text, known, labels]);
  const result = check && "result" in check ? check.result : null;
  const ready = result?.steps.length ?? 0;

  function confirmImport() {
    if (!result || !ready) return;
    if (current && !confirm(`Replace the current steps with ${ready} imported step(s)?`)) return;
    const skipped = result.rows.filter((r) => r.status === "skipped").length;
    onImport(result.steps, [`${ready} step(s) imported. Check them, then save.`, skipped && `${skipped} skipped.`].filter(Boolean).join(" "));
  }

  // Drawn at the page's top level, so the setup pop-up around it can't clip it.
  return createPortal(
    <div className="fixed inset-0 z-[60] flex items-start justify-center overflow-y-auto bg-black/40 p-4 md:p-10" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <Card className="w-full max-w-4xl" role="dialog" aria-modal="true" aria-label="Import steps" data-testid="import-dialog">
        <div className="mb-3 flex items-center">
          <CardTitle className="mb-0 flex-1">Import steps from JSON</CardTitle>
          <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}><X /></Button>
        </div>
        <p className="mb-3 text-sm text-muted-foreground">Paste the <b>logtrail-steps.json</b> that the skill wrote, or upload the file. It is checked as you go, and pod names are matched to this cluster's pods. Server log files go by their name, like <b>orders-vm:/var/log/order-service/*.log</b>.</p>
        <div className="mb-2 flex flex-wrap items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => file.current?.click()}><FileUp /> Upload file</Button>
          <input ref={file} type="file" accept=".json,application/json" className="hidden" data-testid="import-file"
            onChange={async (e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) setText(await f.text()); }} />
          {text && <Button size="sm" variant="ghost" onClick={() => setText("")}>Clear</Button>}
          <span className="ml-auto text-xs text-muted-foreground">{known ? `${known.length} pods and log folders` : loadError ? "" : "Reading the pods…"}</span>
        </div>
        <Textarea value={text} onChange={(e) => setText(e.target.value)} placeholder={EXAMPLE} spellCheck={false} className="h-48 font-mono text-xs" data-testid="import-text" />
        <Notice strong>{loadError || (check && "error" in check ? check.error : "")}</Notice>
        {result && (
          <div className="mt-3" data-testid="import-preview">
            <Table className="table-fixed">
              <colgroup><col className="w-8" /><col className="w-40" /><col className="w-36" /><col /><col className="w-48" /></colgroup>
              <thead><tr><Th>#</Th><Th>Pod</Th><Th>Line has</Th><Th>Script</Th><Th>Check</Th></tr></thead>
              <tbody>
                {result.rows.map((r, i) => (
                  <tr key={i} className={cn(r.status === "skipped" && "text-muted-foreground", r.status === "duplicate" && "text-muted-foreground line-through")}>
                    <Td className="text-xs">{i + 1}</Td>
                    <Td className="truncate font-mono text-xs" title={r.pod}>{r.matched ?? r.pod ?? "-"}</Td>
                    <Td className="truncate font-mono text-xs" title={r.line_has}>{r.line_has || <span className="text-muted-foreground">any line</span>}</Td>
                    <Td className="text-xs [overflow-wrap:anywhere]">{r.script || <span className="text-muted-foreground">(none)</span>}</Td>
                    <Td className="text-xs"><Badge variant={ROW_BADGE[r.status]}>{r.status === "ok" ? "OK" : r.status}</Badge> <span className="text-muted-foreground">{r.notes.join("; ")}</span></Td>
                  </tr>
                ))}
              </tbody>
            </Table>
          </div>
        )}
        <div className="mt-4 flex flex-wrap items-center gap-2">
          <Button onClick={confirmImport} disabled={!ready} data-testid="import-confirm"><FileUp /> {ready ? `Import ${ready} step(s)` : "Import"}</Button>
          <Button variant="outline" onClick={onClose}>Cancel</Button>
          {result && <span className="text-sm text-muted-foreground">{ready} ready{result.rows.some((r) => r.status === "skipped") ? `, ${result.rows.filter((r) => r.status === "skipped").length} skipped` : ""}</span>}
        </div>
      </Card>
    </div>,
    document.body,
  );
}

const SHOWN_FILES = 200;
const MAX_STEPS = 300;

/** The log files of one server folder: search them, keep the ones that matter and make steps of only those.
 *  Dropping a file here takes it off this list; nothing on the server is changed. */
function FilePicker({ folder, have, room, onAdd, onClose }: { folder: { workload: string; server: string; path: string }; have: Set<string>; room: number; onAdd: (paths: string[]) => void; onClose: () => void }) {
  const [files, setFiles] = React.useState<string[]>([]);
  const [total, setTotal] = React.useState(0);
  const [name, setName] = React.useState("");
  const [text, setText] = React.useState("");
  const [inside, setInside] = React.useState("");
  const [busy, setBusy] = React.useState(true);
  const [error, setError] = React.useState("");
  const id = serverStep(folder.workload)!.id;
  const [searched, setSearched] = React.useState(0);
  const running = React.useRef<AbortController | null>(null);
  // Files show as the server finds them.
  const load = React.useCallback(async (wanted: string) => {
    running.current?.abort();
    const mine = new AbortController();
    running.current = mine;
    setBusy(true); setError(""); setFiles([]); setSearched(0); setInside(wanted);
    try {
      await apiLines(`/servers/${id}/files`, { path: folder.path, text: wanted }, (r) => {
        if (mine.signal.aborted) return;
        if (r.total !== undefined) { setTotal(r.total); setError(r.warnings.join(" ")); }
        if (r.files) setFiles((now) => [...now, ...r.files].sort());
        if (r.searched) setSearched((n) => n + r.searched);
      }, mine.signal);
    } catch (e: any) {
      if (mine.signal.aborted) return;
      setError(e.message);
    }
    if (!mine.signal.aborted) setBusy(false);
  }, [id, folder.path]);
  React.useEffect(() => () => running.current?.abort(), []);
  React.useEffect(() => { load(""); }, [load]);

  const words = name.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = files.filter((f) => words.every((w) => f.toLowerCase().includes(w)));
  const fresh = shown.filter((f) => !have.has(`server:${id}:${f}`));
  return (
    <div className="mt-2 rounded-lg border bg-background p-3" data-testid="file-picker">
      <div className="mb-2 flex items-center gap-2 text-sm">
        <span className="min-w-0 flex-1 break-all"><b>{folder.server}</b> <span className="font-mono text-xs">{folder.path}</span></span>
        <Button type="button" variant="ghost" size="icon" aria-label="Close the file list" onClick={onClose}><X /></Button>
      </div>
      <div className="flex flex-wrap items-end gap-2">
        <Label className="min-w-48 flex-1">File name has<Input value={name} onChange={(e) => setName(e.target.value)} placeholder="order" /></Label>
        <form className="flex min-w-64 flex-1 items-end gap-2" onSubmit={(e) => { e.preventDefault(); load(text.trim()); }}>
          <Label className="flex-1">Text or ID inside the log<Input value={text} onChange={(e) => setText(e.target.value)} placeholder="any text" /></Label>
          <Button type="submit" variant="outline" disabled={busy}><Search /> {busy ? "Searching…" : "Search logs"}</Button>
        </form>
      </div>
      <Notice strong>{error}</Notice>
      <p className="mt-2 text-sm" data-testid="file-count"><b>{shown.length}</b> of {total} log files{inside && <> have <b>{inside}</b> in them</>}{busy && <span className="text-muted-foreground">{inside && total ? ` · searched ${searched} of ${total}…` : " · reading the server…"}</span>}</p>
      {shown.length > 0 && (
        <ul className="mt-1 max-h-60 overflow-auto rounded-md border text-xs">
          {shown.slice(0, SHOWN_FILES).map((f) => (
            <li key={f} className="flex items-center gap-2 border-b px-2 py-0.5 last:border-b-0">
              <span className="min-w-0 flex-1 font-mono break-all">{f}</span>
              {have.has(`server:${id}:${f}`) && <span className="text-muted-foreground">already a step</span>}
              <Button type="button" variant="ghost" size="icon" aria-label={`Take ${f} off the list`} title="Take off this list (the file stays on the server)" onClick={() => setFiles(files.filter((x) => x !== f))}><X /></Button>
            </li>
          ))}
          {shown.length > SHOWN_FILES && <li className="px-2 py-1 text-muted-foreground">and {shown.length - SHOWN_FILES} more; search to narrow the list</li>}
        </ul>
      )}
      <div className="mt-2 flex flex-wrap items-center gap-2">
        <Button type="button" size="sm" disabled={busy || !fresh.length || fresh.length > room} onClick={() => onAdd(fresh)} data-testid="add-files"><Plus /> Add only these {fresh.length} as steps</Button>
        <span className="text-xs text-muted-foreground">{fresh.length > room ? `A project can have ${MAX_STEPS} steps; search to narrow the list. ` : ""}Read only: files on the server are never changed or deleted.</span>
      </div>
      <p className="mt-1 text-xs text-muted-foreground">A step for one file does not follow it when it is renamed by log rotation. For logs that rotate, tick the whole folder instead.</p>
    </div>
  );
}

export function Setup({ project, clusters, onSaved, onDeleted, onClose }: { project: Project; clusters: Cluster[]; onSaved: (id: string) => void; onDeleted: () => void; onClose: () => void }) {
  const [draft, setDraft] = React.useState<Omit<Project, "pods"> & { pods: Step[] }>({ ...project, pods: project.pods.map(keyed) });
  const [message, setMessage] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [namespaces, setNamespaces] = React.useState<string[]>([]);
  const [servers, setServers] = React.useState<Server[]>([]);
  /** Server log folders ticked for "Get pods and log files". */
  const [ticked, setTicked] = React.useState<string[]>([]);
  React.useEffect(() => { api<Server[]>("/servers").then(setServers).catch(() => {}); }, []);
  const label = React.useCallback((w: string) => stepLabel(w, servers), [servers]);
  const folders = React.useMemo(() => servers.flatMap((s) => s.log_paths.map((path) => ({ workload: `server:${s.id}:${path}`, server: s.name, path }))), [servers]);
  const labels = React.useMemo(() => Object.fromEntries([...folders.map((f) => f.workload), ...draft.pods.map((p) => p.workload)].filter((w) => serverStep(w)).map((w) => [w, label(w)])), [folders, draft.pods, label]);
  /** Pod steps of another cluster or namespace go; server steps stay. */
  const keepServerSteps = (pods: Step[]) => pods.filter((p) => serverStep(p.workload));
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 4 } }), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }));
  React.useEffect(() => { setDraft({ ...project, pods: project.pods.map(keyed) }); setMessage(""); }, [project]);

  const setPods = (pods: Step[]) => setDraft((d) => ({ ...d, pods }));

  React.useEffect(() => {
    setNamespaces([]);
    if (!draft.cluster_id) return;
    api<string[]>(`/cluster/namespaces?cluster_id=${draft.cluster_id}`).then(setNamespaces).catch(() => {});
  }, [draft.cluster_id]);

  /** The folder whose files are being picked. */
  const [picking, setPicking] = React.useState("");
  const picked = folders.find((f) => f.workload === picking);

  /** Steps for only these files; the step for their whole folder goes, unless something was written in it. */
  function addFiles(folder: string, paths: string[]) {
    const { id } = serverStep(folder)!;
    const kept = draft.pods.filter((p) => p.workload !== folder || p.script || p.line_has || p.name);
    setPods([...kept, ...paths.map((path) => keyed({ workload: `server:${id}:${path}`, name: "", script: "", line_has: "" }))]);
    setTicked(ticked.filter((w) => w !== folder));
    setPicking("");
    setMessage(`${paths.length} log file(s) added as steps. Write a script for each, then save.`);
  }

  const [importing, setImporting] = React.useState(false);

  /** The workloads of the chosen cluster and namespace, plus any already in the list. */
  async function podWorkloads(): Promise<string[]> {
    if (!draft.cluster_id) return [];
    const data = await api<{ pods: Pod[] }>(`/cluster/pods?cluster_id=${draft.cluster_id}`);
    return data.pods.filter((p) => !draft.namespace || p.namespace === draft.namespace).map((p) => p.workload);
  }
  /** Every pod and server log folder a step can use. */
  async function workloads(): Promise<string[]> {
    const inside = await podWorkloads();
    return [...new Set([...draft.pods.map((p) => p.workload), ...inside, ...folders.map((f) => f.workload)])].sort();
  }

  /** The Claude Code skill for this project's pods, as a file to save. */
  async function downloadSkill() {
    setMessage("");
    try {
      // The pods kept in setup, in their order; with none kept yet, every pod of the namespace.
      const kept = [...new Set(draft.pods.map((p) => p.workload))];
      const md = kept.length ? skillMarkdown(draft.name, draft.namespace ?? "", kept, draft.pods, labels) : skillMarkdown(draft.name, draft.namespace ?? "", await workloads(), [], labels);
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([md], { type: "text/markdown" }));
      a.download = "SKILL.md";
      a.click();
      URL.revokeObjectURL(a.href);
      setMessage("Saved SKILL.md. Put it in .claude/skills/logtrail-steps/ in your code repository, ask Claude Code to use it, then import the logtrail-steps.json it writes.");
    } catch (e: any) {
      setMessage(e.message);
    }
  }

  /** Puts the steps from the import pop-up in place of the current ones. */
  function applyImported(steps: ProjectPod[], note: string) {
    setPods(steps.map(keyed));
    setImporting(false);
    setMessage(note);
  }

  /** Adds every pod of the cluster and every ticked log folder that is not in the list yet, at the end. */
  async function getPods() {
    if (!draft.cluster_id && !ticked.length) return;
    setBusy(true); setMessage("");
    try {
      const have = new Set(draft.pods.map((p) => p.workload));
      const pods = [...new Set(await podWorkloads())].filter((w) => !have.has(w)).sort();
      const files = ticked.filter((w) => !have.has(w));
      setPods([...draft.pods, ...[...pods, ...files].map((workload) => keyed({ workload, name: "", script: "", line_has: "" }))]);
      const said = [pods.length && `${pods.length} pod(s)`, files.length && `${files.length} log folder(s)`].filter(Boolean).join(" and ");
      setMessage(said ? `${said} added. Remove the ones you don't need.` : "Nothing new to add.");
    } catch (e: any) {
      setMessage(e.message);
    }
    setBusy(false);
  }

  function dragEnd({ active, over }: DragEndEvent) {
    if (!over || active.id === over.id) return;
    const from = draft.pods.findIndex((p) => p.key === active.id);
    const to = draft.pods.findIndex((p) => p.key === over.id);
    setPods(arrayMove(draft.pods, from, to));
  }

  async function save() {
    try {
      const body = { ...draft, pods: draft.pods.map(({ key, ...p }) => p) };
      const r = project.id ? await api(`/projects/${project.id}`, "PUT", body) : await api("/projects", "POST", body);
      onSaved(project.id || r.id);
    } catch (e: any) {
      setMessage(e.message);
    }
  }

  async function remove() {
    if (!project.id || !confirm(`Delete the project "${project.name}"?`)) return;
    await api(`/projects/${project.id}`, "DELETE").then(onDeleted).catch((e) => setMessage(e.message));
  }

  return (
    <LabelContext.Provider value={label}>
    <Card className="w-full max-w-5xl" role="dialog" aria-modal="true" aria-label="Project setup">
      {importing && <ImportDialog workloads={workloads} labels={labels} current={draft.pods.filter((p) => p.script || p.line_has).length} onImport={applyImported} onClose={() => setImporting(false)} />}
      <div className="mb-3 flex items-center">
        <CardTitle className="mb-0 flex-1">{project.id ? `Setup: ${project.name}` : "New project"}</CardTitle>
        <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}><X /></Button>
      </div>
      {!clusters.length && !servers.length && <Notice strong>Add a cluster on the <Link className="underline" href="/connections/">Clusters</Link> page, or a Linux server on the <Link className="underline" href="/servers/">Servers</Link> page, first.</Notice>}
      <div className="text-sm font-semibold">1. Where the logs are</div>
      <div className="mt-2 flex flex-wrap items-end gap-2">
        <Label>Project name<Input value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} placeholder="My project" /></Label>
        <Label>Cluster
          <Select value={draft.cluster_id ?? ""} onChange={(e) => setDraft({ ...draft, cluster_id: e.target.value, namespace: "", pods: keepServerSteps(draft.pods) })}>
            <option value="">{clusters.length ? "No cluster (server logs only)" : "No clusters yet"}</option>
            {clusters.map((c) => <option key={c.id} value={c.id}>{c.cluster_name}</option>)}
          </Select>
        </Label>
        <Label>Namespace
          <Select value={draft.namespace ?? ""} disabled={!draft.cluster_id} onChange={(e) => setDraft({ ...draft, namespace: e.target.value, pods: keepServerSteps(draft.pods) })}>
            <option value="">All namespaces</option>
            {namespaces.map((n) => <option key={n} value={n}>{n}</option>)}
          </Select>
        </Label>
        <Button variant="outline" onClick={getPods} disabled={(!draft.cluster_id && !ticked.length) || busy} data-testid="get-pods"><RefreshCw /> {busy ? "Getting…" : folders.length ? "Get pods and log files" : "Get pods"}</Button>
      </div>
      {folders.length > 0 && (
        <div className="mt-3 rounded-lg border p-2" data-testid="server-folders">
          <div className="mb-1 flex items-center gap-1.5 text-xs font-medium text-muted-foreground"><ServerIcon className="size-3.5" /> Log folders on servers: tick the ones this request goes through</div>
          <div className="flex flex-wrap gap-x-4 gap-y-1">
            {folders.map((f) => (
              <div key={f.workload} className="flex items-center gap-1.5">
              <label className="flex cursor-pointer items-center gap-1.5 text-sm">
                <input type="checkbox" className="size-4 accent-foreground" checked={ticked.includes(f.workload)}
                  onChange={(e) => setTicked(e.target.checked ? [...ticked, f.workload] : ticked.filter((w) => w !== f.workload))} />
                <span>{f.server}</span><span className="font-mono text-xs text-muted-foreground">{f.path}</span>
              </label>
              <Button type="button" size="sm" variant="ghost" aria-expanded={picking === f.workload} onClick={() => setPicking(picking === f.workload ? "" : f.workload)}><Search /> Search files</Button>
              </div>
            ))}
          </div>
          {picked && <FilePicker key={picked.workload} folder={picked} have={new Set(draft.pods.map((p) => p.workload))} room={MAX_STEPS - draft.pods.length} onAdd={(paths) => addFiles(picked.workload, paths)} onClose={() => setPicking("")} />}
        </div>
      )}
      <div className="mt-5 flex flex-wrap items-center gap-2">
        <span className="flex-1 text-sm font-semibold">2. Steps</span>
        <Button size="sm" variant="outline" onClick={downloadSkill} disabled={!draft.cluster_id && !draft.pods.length && !folders.length} title="An .md file for Claude Code that writes logtrail-steps.json from your code" data-testid="download-skill"><FileDown /> Download skill</Button>
        <Button size="sm" variant="outline" onClick={() => setImporting(true)} disabled={!draft.cluster_id && !folders.length} data-testid="import-json"><FileUp /> Import JSON</Button>
      </div>
      {message && <p className="mt-2 animate-rise rounded-lg bg-muted px-3 py-2 text-sm" data-testid="setup-message">{message}</p>}
      <p className="mt-1 text-xs text-muted-foreground">
        Remove the pods and log files you don't need and drag the rest into order. <b>Line has</b> picks the log line for a step (like <b>received</b>); leave it empty for any line with the ID.
        The script is the sentence shown when the step is found; <b>@id</b> (or <b>@search</b>) becomes what you searched. The copy button gives a pod or log folder another step.
      </p>
      <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={dragEnd}>
        <SortableContext items={draft.pods.map((p) => p.key)} strategy={verticalListSortingStrategy}>
          {draft.pods.length > 0 && (
            <div className={cn("mt-3 grid gap-2 px-2 text-xs font-medium text-muted-foreground", COLUMNS)}>
              <span className="w-4" /><span>#</span><span>Pod or log files</span><span>Line has</span><span>Script</span><span className="w-9" /><span className="w-9" />
            </div>
          )}
          <div className="mt-1 flex flex-col gap-2">
            {draft.pods.map((p, i) => (
              <PodRow key={p.key} pod={p} n={i + 1}
                change={(patch) => setPods(draft.pods.map((x) => (x.key === p.key ? { ...x, ...patch } : x)))}
                copy={() => setPods([...draft.pods.slice(0, i + 1), keyed({ workload: p.workload, name: p.name, line_has: "", script: "" }), ...draft.pods.slice(i + 1)])}
                remove={() => setPods(draft.pods.filter((x) => x.key !== p.key))} />
            ))}
          </div>
        </SortableContext>
      </DndContext>
      {!draft.pods.length && <p className="mt-3 text-sm text-muted-foreground">{folders.length ? "Pick a cluster or tick log folders, then press Get pods and log files." : "Press Get pods to list the pods of the cluster."}</p>}
      <div className="mt-4 flex flex-wrap items-center gap-2">
        <Button onClick={save} disabled={!draft.name.trim() || !draft.pods.length}>Save project</Button>
        <Button variant="outline" onClick={onClose}>Cancel</Button>
        {project.id && <Button variant="ghost" onClick={remove}>Delete</Button>}
      </div>
    </Card>
    </LabelContext.Provider>
  );
}

/** A log with the ID; a click shows its lines. */
function LogRow({ log, terms }: { log: Hit; terms: string[] }) {
  const [open, setOpen] = React.useState(false);
  return (
    <li className="animate-rise rounded-md border" data-testid="file-with-id">
      <button onClick={() => setOpen(!open)} aria-expanded={open} className="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-muted">
        <span className="min-w-0 flex-1 break-all"><span className="text-muted-foreground">{log.cluster}:</span><span className="font-mono text-xs">{log.name}</span></span>
        {log.error && <Badge variant="danger">error</Badge>}
        <span className="text-xs whitespace-nowrap text-muted-foreground">{log.count} line{log.count === 1 ? "" : "s"}</span>
        <span className="font-mono text-xs">{when(log.timestamp)}</span>
        <ChevronRight className={cn("size-4 text-muted-foreground transition-transform", open && "rotate-90")} />
      </button>
      {open && (
        <div className="max-h-[50vh] overflow-auto border-t">
          {log.lines.map((l, i) => <LogLine key={i} text={l.text} timestamp={l.timestamp} terms={terms} />)}
          {log.count > log.lines.length && <div className="px-2 py-1.5 text-xs text-muted-foreground">Only the first {log.lines.length} of {log.count} lines are shown.</div>}
        </div>
      )}
    </li>
  );
}

/** Whether a step reads this server log file: its folder's step, or the step of that one file. */
function readsFile(workload: string, s: Source): boolean {
  const step = serverStep(workload), log = serverStep(s.workload ?? "");
  return s.kind === "file" && (s.workload === workload || (!!step && !!log && step.id === log.id && step.path === s.pod));
}

/** The server log files with the searched ID, earliest first; `has` keeps only the lines a step looks for. */
function filesWithId(sources: Source[], has = ""): (Hit & { key: string })[] {
  const text = has.trim().toLowerCase();
  return sources
    .filter((s) => s.kind === "file" && s.match_count > 0)
    .map((s) => {
      const lines = s.blocks.flat().filter((l) => l.is_match && l.original.toLowerCase().includes(text));
      return {
        key: `${s.cluster}:${s.pod}`, cluster: s.cluster, name: s.pod, count: text ? lines.length : s.match_count,
        error: lines.some((l) => l.detections.some((d) => d.severity !== "low")),
        timestamp: lines[0]?.timestamp ?? null, lines: lines.slice(0, 200).map((l) => ({ timestamp: l.timestamp, text: l.display })),
      };
    })
    .filter((f) => f.count > 0)
    .sort((a, b) => (a.timestamp ?? "~").localeCompare(b.timestamp ?? "~"));
}

/** Files with the ID that no step reads, folded until they are wanted. */
function OtherFiles({ results }: { results: Results }) {
  const files = results.sources.filter((s) => s.kind === "file");
  const steps = results.project?.lines ?? [];
  const others = filesWithId(files.filter((s) => !steps.some((l) => readsFile(l.workload, s))));
  const unread = files.filter((s) => s.status === "INCOMPLETE");
  if (!files.length) return null;
  return (
    <section className="border-t pt-3" data-testid="other-files">
      {unread.length > 0 && <Notice strong>{unread.length} file(s) could not be read to the end, so the ID may be in them too: {unread.slice(0, 5).map((s) => `${s.pod} (${s.warnings.join("; ")})`).join(", ")}{unread.length > 5 && " and more"}</Notice>}
      <p className="text-xs text-muted-foreground">{files.filter((s) => s.match_count > 0).length} of {files.length} server log files searched have this ID.</p>
      {others.length > 0 && (
        <details className="group mt-2 rounded-md border">
          <summary className="flex cursor-pointer list-none items-center gap-2 px-2 py-1.5 text-sm font-medium hover:bg-muted">
            <span className="flex-1">Also in {others.length} log file{others.length === 1 ? "" : "s"} outside the steps</span>
            <ChevronRight className="size-4 text-muted-foreground transition-transform group-open:rotate-90" />
          </summary>
          <ul className="flex flex-col gap-1 border-t p-2">{others.map((o) => <LogRow key={o.key} log={o} terms={results.searched} />)}</ul>
        </details>
      )}
    </section>
  );
}

/** The one row on top: project, ID, time, search and setup. */
export function SearchBox({ projects, chosen, choose, onEdit, onNew, saved, onStepsSaved }: { projects: Project[]; chosen: string; choose: (id: string) => void; onEdit: () => void; onNew?: () => void; saved?: Results | null; onStepsSaved: () => void }) {
  const project = projects.find((p) => p.id === chosen);
  const [value, setValue] = React.useState("");
  const [hours, setHours] = React.useState(24);
  const [at, setAt] = React.useState("");
  const [pad, setPad] = React.useState(1);
  const [busy, setBusy] = React.useState(false);
  const [progress, setProgress] = React.useState<Progress | null>(null);
  const [hits, setHits] = React.useState<Hit[]>([]);
  const [error, setError] = React.useState("");
  const [results, setResults] = React.useState<Results | null>(null);
  const [open, setOpen] = React.useState<number | null>(null);
  const [options, setOptions] = React.useState(false);
  const [mode, setMode] = React.useState("exact");
  const [caseSensitive, setCaseSensitive] = React.useState(false);
  const [allFiles, setAllFiles] = React.useState(true);
  const [previous, setPrevious] = React.useState(false);
  const [tab, setTab] = React.useState<"steps" | "all" | "ai">("steps");
  React.useEffect(() => { setResults(null); setError(""); }, [chosen]);
  React.useEffect(() => { if (saved) { setResults(saved); setValue(saved.searched.join(" ")); setTab(saved.project ? "steps" : "all"); } }, [saved]);
  React.useEffect(() => { setAt(new Date().toISOString().slice(0, 16)); }, []);

  /** hours 0 means "around a time": the UTC date and time plus or minus some hours. */
  const time = React.useMemo(() => {
    if (hours) return { last_minutes: hours * 60 };
    const center = Date.parse(`${at}:00Z`);
    if (Number.isNaN(center)) return null;
    return { from: new Date(center - pad * 3600_000).toISOString(), to: new Date(center + pad * 3600_000).toISOString() };
  }, [hours, at, pad]);

  async function run(e: React.FormEvent) {
    e.preventDefault();
    if (!project || !time) return;
    setBusy(true); setError(""); setResults(null); setHits([]); setOpen(null); setTab("steps");
    try {
      setResults(await runSearch({ value: value.trim(), project_id: project.id, flow: "none", time, mode, case_sensitive: caseSensitive, include_previous: previous, all_server_files: allFiles, before: 10, after: 10 }, (p) => { setProgress(p); if (p.hits?.length) setHits((now) => [...now, ...p.hits!]); }));
    } catch (err: any) {
      setError(err.message);
    }
    setBusy(false); setProgress(null);
  }

  const lines = results?.project?.lines ?? [];
  const list = tab === "all" || (tab === "steps" && !lines.length);
  // A single step is opened at once: there is nothing to choose.
  React.useEffect(() => { const l = results?.project?.lines ?? []; setOpen(l.length === 1 && l[0].found ? 0 : null); }, [results]);
  const flow = React.useMemo(() => {
    const at = (l: { name: string }) => lines.indexOf(l as (typeof lines)[number]) + 1;
    const bad = lines.find((l) => l.error);
    const found = lines.filter((l) => l.found);
    const last = found[found.length - 1];
    if (bad) return { level: "error", status: `Error at step ${at(bad)}, ${bad.name}` };
    if (!last) return { level: "ok", status: "No step found for this ID" };
    if (last === lines[lines.length - 1] && found.length === lines.length) return { level: "ok", status: "Went through every step" };
    return { level: "ok", status: `Last reached step ${at(last)}, ${last.name}` };
  }, [lines]);
  return (
    <>
      <Card className="relative z-10 p-3">
        <form onSubmit={run} className="flex flex-wrap items-end gap-2" data-testid="search-row">
          {projects.length > 0 && (
            <Label className="w-52">Project
              <Select value={chosen} onChange={(e) => choose(e.target.value)}>
                {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </Select>
            </Label>
          )}
          {project && (
            <>
              <Label className="min-w-56 flex-1">ID or text<Input value={value} onChange={(e) => setValue(e.target.value)} placeholder="Transaction ID, request ID or any text" /></Label>
              <Label className="w-40">Time
                <Select value={hours} onChange={(e) => setHours(Number(e.target.value))}>
                  {[1, 6, 24, 72, 168].map((h) => <option key={h} value={h}>{h < 24 ? `${h} hour${h > 1 ? "s" : ""}` : `${h / 24} day${h > 24 ? "s" : ""}`} ago</option>)}
                  <option value={0}>Around a time</option>
                </Select>
              </Label>
              {!hours && (
                <>
                  <div className="flex w-52 flex-col gap-1.5 text-sm font-medium">Date and time (UTC)<DateTimePicker value={at} onChange={setAt} /></div>
                  <Label className="w-24">± hours<Input type="number" min={1} max={168} value={pad} onChange={(e) => setPad(Math.min(168, Math.max(1, Number(e.target.value))))} /></Label>
                </>
              )}
              <Button type="submit" disabled={busy || !value.trim() || !time}><Search /> {busy ? "Searching…" : "Search"}</Button>
              <Button variant="outline" onClick={onEdit}><Pencil /> {project.pods.some((p) => serverStep(p.workload)) ? "Edit pod/log" : "Edit pod order"}</Button>
              <Button variant="ghost" onClick={() => setOptions(!options)} aria-expanded={options}><SlidersHorizontal /> Options</Button>
            </>
          )}
          {onNew && <Button variant="outline" onClick={onNew}><Plus /> New project</Button>}
        </form>
        {options && project && (
          <div className="mt-3 flex flex-wrap items-end gap-4 border-t pt-3" data-testid="search-options">
            <Label className="w-48">Match
              <Select value={mode} onChange={(e) => setMode(e.target.value)}>
                <option value="exact">Whole ID</option>
                <option value="partial">Part of text</option>
                <option value="regex">Regular expression</option>
              </Select>
            </Label>
            <CheckRow label="Match upper and lower case" checked={caseSensitive} onChange={setCaseSensitive} />
            <CheckRow label="Include earlier container runs" checked={previous} onChange={setPrevious} />
            {project.pods.some((p) => serverStep(p.workload)) && <CheckRow label="Search every log file on the servers, not only the steps" checked={allFiles} onChange={setAllFiles} />}
          </div>
        )}
      </Card>
      <Notice strong>{error}</Notice>
      {!results && !busy && project && (
        <Card className="flex flex-col items-center justify-center gap-3 py-14 text-center" data-testid="trace-empty">
          <span className="flex size-14 items-center justify-center rounded-2xl bg-muted text-foreground"><Search className="size-6" /></span>
          <div className="font-medium">Trace an ID through {project.name}</div>
          <p className="max-w-md text-sm text-muted-foreground">Type a transaction, request or order ID above and press Search. You will see each of the {project.pods.length} steps in order, with its sentence and time.</p>
        </Card>
      )}
      {busy && (
        <Card className="flex flex-col gap-3 p-4" data-testid="live">
          <div className="flex items-center gap-3 py-2">
          <span className="size-5 animate-spin rounded-full border-2 border-primary border-t-transparent" />
          <span className="text-sm text-muted-foreground">{progress ? progress.total ? `Reading logs: ${progress.done} of ${progress.total}, ${progress.matches} lines found` : "Finding the logs…" : "Starting the search…"}</span>
          </div>
          {hits.length > 0 && <ul className="flex flex-col gap-1">{hits.map((h, i) => <LogRow key={i} log={h} terms={[value.trim()]} />)}</ul>}
        </Card>
      )}
      {results && (
        <Card className="flex min-h-[60vh] min-w-0 flex-col gap-3 p-4" data-testid="project-result">
          <div className="flex flex-wrap items-center gap-2 text-sm">
            {lines.length > 0 && <Badge variant={flow.level === "error" ? "danger" : "default"} className="text-sm" data-testid="project-status">{flow.status}</Badge>}
            <div className="ml-auto flex rounded-md border p-0.5 text-xs" role="tablist">
              {lines.length > 0 && <button role="tab" aria-selected={tab === "steps"} onClick={() => setTab("steps")} className={cn("cursor-pointer rounded px-2 py-1", tab === "steps" && "bg-muted font-medium")}>Steps</button>}
              <button role="tab" aria-selected={tab === "all"} onClick={() => setTab("all")} data-testid="all-lines-tab" className={cn("cursor-pointer rounded px-2 py-1", list && "bg-muted font-medium")}>Log lines</button>
              <button role="tab" aria-selected={tab === "ai"} onClick={() => setTab("ai")} data-testid="ai-tab" className={cn("flex cursor-pointer items-center gap-1 rounded px-2 py-1", tab === "ai" && "bg-muted font-medium")}><Sparkles className="size-3" /> Ask AI</button>
            </div>
          </div>
          {/* Kept while another tab is open, so the talk isn't lost. */}
          <div className={tab === "ai" ? "flex flex-1 flex-col" : "hidden"}><AskAi key={results.id} results={results} project={results.project?.id === project?.id ? project : undefined} onSaved={onStepsSaved} /></div>
          {tab === "ai" ? null : list ? <><p className="text-xs text-muted-foreground">Each pod shows 10 lines before its first line with the ID and 10 after its last one.</p><ResultsView results={results} /></> : <>
          <p className="text-sm text-muted-foreground" data-testid="trace-summary">
            <span className="font-medium text-foreground">{project?.name ?? results.searched.join(" ")}</span>
            {" · "}{lines.filter((l) => l.found).length} of {lines.length} steps reached
            {lines.some((l) => l.error) && <>{" · "}<span className="font-medium text-danger">{lines.filter((l) => l.error).length} with errors</span></>}
            {span(lines) !== "-" && <>{" · "}{span(lines)} from first to last step</>}
          </p>
          {results.warnings.map((w) => <Notice key={w}>{w}</Notice>)}
          <ol className="flex flex-col">
            {lines.map((l, i) => (
              <li key={i} className="relative pl-8" data-testid="project-line">
                {i < lines.length - 1 && <span className="absolute top-5 bottom-0 left-[0.6rem] w-px bg-border" />}
                <span className={cn("absolute top-1.5 left-0 flex size-5 items-center justify-center rounded-full border text-[10px] font-semibold", l.found ? "border-foreground bg-foreground text-background shadow-sm" : "border-dashed bg-background text-muted-foreground", l.error && "border-danger bg-danger")}>{i + 1}</span>
                <button onClick={() => setOpen(open === i ? null : i)} disabled={!l.found} aria-expanded={open === i}
                  className={cn("grid w-full grid-cols-[minmax(0,1fr)_auto] items-start gap-3 rounded-md px-2 py-1.5 text-left", l.found && "cursor-pointer hover:bg-muted")}>
                  <span className="min-w-0">
                    <span className="block text-xs text-muted-foreground">{l.name}</span>
                    <span className={cn("block text-sm [overflow-wrap:anywhere]", !l.found && "text-muted-foreground", l.error && "font-semibold")}>{l.found ? l.text : "Not reached"}</span>
                  </span>
                  <span className="flex items-center gap-2 pt-1 font-mono text-xs whitespace-nowrap">
                    {when(l.timestamp)}
                    {l.error && <Badge variant="danger">error</Badge>}
                    {l.found && serverStep(l.workload) && <span className="font-sans text-muted-foreground">{l.count} line{l.count === 1 ? "" : "s"}</span>}
                    {l.found && <ChevronRight className={cn("size-4 text-muted-foreground transition-transform", open === i && "rotate-90")} />}
                  </span>
                </button>
                {open === i && l.found && (serverStep(l.workload) ? (
                  <ul className="mx-2 mb-2 flex flex-col gap-1" data-testid="step-files">
                    {filesWithId(results.sources.filter((s) => readsFile(l.workload, s)), l.line_has).map((f) => <LogRow key={f.key} log={f} terms={results.searched} />)}
                  </ul>
                ) : (
                  <div className="mx-2 mb-2 max-h-[50vh] overflow-auto rounded-md border">
                    {l.matches.map((x, k) => <LogLine key={k} text={x.text} timestamp={x.timestamp} terms={results.searched} />)}
                  </div>
                ))}
              </li>
            ))}
          </ol>
          <OtherFiles results={results} />
          </>}
        </Card>
      )}
    </>
  );
}

/** Clusters and the user's projects, with the one picked. */
export function useProjects() {
  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [projects, setProjects] = React.useState<Project[] | null>(null);
  const [chosen, setChosen] = React.useState("");
  const [error, setError] = React.useState("");
  const load = React.useCallback(async (pick?: string) => {
    try {
      const [c, p] = await Promise.all([api<Cluster[]>("/clusters"), api<Project[]>("/projects")]);
      setClusters(c); setProjects(p);
      setChosen((now) => (pick && p.some((x) => x.id === pick) ? pick : p.some((x) => x.id === now) ? now : p[0]?.id ?? ""));
    } catch (e: any) {
      setError(e.message);
    }
  }, []);
  React.useEffect(() => { load(new URLSearchParams(window.location.search).get("project") ?? undefined); }, [load]);
  return { clusters, projects, chosen, setChosen, error, load };
}

/** The setup form in a pop-up; Escape or a click outside closes it. */
export function SetupModal({ project, clusters, onClose, onSaved, onDeleted }: { project: Project; clusters: Cluster[]; onClose: () => void; onSaved: (id: string) => void; onDeleted: () => void }) {
  React.useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto bg-black/40 p-4 md:p-10" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <Setup project={project} clusters={clusters} onClose={onClose} onSaved={onSaved} onDeleted={onDeleted} />
    </div>
  );
}

export const blankProject = (clusters: Cluster[]): Project => ({ name: "", cluster_id: clusters[0]?.id ?? "", namespace: "", pods: [] });
