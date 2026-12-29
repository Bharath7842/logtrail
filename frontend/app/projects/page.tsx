"use client";
import { closestCenter, DndContext, KeyboardSensor, PointerSensor, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import { arrayMove, SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { ChevronRight, CopyPlus, GripVertical, Pencil, Plus, RefreshCw, Search, X } from "lucide-react";
import Link from "next/link";
import * as React from "react";
import { Shell } from "@/components/shell";
import { Badge, Button, Card, CardTitle, Input, Label, Notice, Select } from "@/components/ui";
import { api } from "@/lib/api";
import { runSearch } from "@/lib/search";
import type { Cluster, Pod, Progress, Project, ProjectPod, Results } from "@/lib/types";
import { cn } from "@/lib/utils";

const short = (workload: string) => workload.split("/").pop() || workload;
const COLUMNS = "grid-cols-[auto_1.5rem_minmax(8rem,1fr)_minmax(7rem,0.8fr)_minmax(12rem,2fr)_auto_auto]";
/** A step while it is edited; the key lets one pod have several steps. */
type Step = ProjectPod & { key: string };
let counter = 0;
const keyed = (p: ProjectPod): Step => ({ ...p, line_has: p.line_has ?? "", key: `s${++counter}` });
const clock = (t: string | null) => (t ? t.slice(11, 19) : "");

function PodRow({ pod, n, change, copy, remove }: { pod: Step; n: number; change: (p: Partial<ProjectPod>) => void; copy: () => void; remove: () => void }) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: pod.key });
  return (
    <div ref={setNodeRef} style={{ transform: CSS.Transform.toString(transform), transition }} data-testid="project-pod"
      className={cn("grid items-center gap-2 rounded-lg border bg-background p-2", COLUMNS, isDragging && "relative z-10 shadow-lg")}>
      <button {...attributes} {...listeners} aria-label={`Move ${short(pod.workload)}`} className="cursor-grab touch-none text-muted-foreground active:cursor-grabbing">
        <GripVertical className="size-4" />
      </button>
      <span className="text-sm font-semibold">{n}</span>
      <Input aria-label="Pod name" title={pod.workload} placeholder={short(pod.workload)} value={pod.name} onChange={(e) => change({ name: e.target.value })} />
      <Input aria-label="Line has" placeholder="any line" value={pod.line_has} onChange={(e) => change({ line_has: e.target.value })} />
      <Input aria-label="Script" placeholder="Request @id received" value={pod.script} onChange={(e) => change({ script: e.target.value })} />
      <Button variant="ghost" size="icon" aria-label={`Add a step for ${short(pod.workload)}`} title="Add another step for this pod" onClick={copy}><CopyPlus /></Button>
      <Button variant="ghost" size="icon" aria-label={`Remove step ${n}`} onClick={remove}><X /></Button>
    </div>
  );
}

function Setup({ project, clusters, onSaved, onDeleted, onClose }: { project: Project; clusters: Cluster[]; onSaved: (id: string) => void; onDeleted: () => void; onClose: () => void }) {
  const [draft, setDraft] = React.useState<Omit<Project, "pods"> & { pods: Step[] }>({ ...project, pods: project.pods.map(keyed) });
  const [message, setMessage] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [namespaces, setNamespaces] = React.useState<string[]>([]);
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 4 } }), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }));
  React.useEffect(() => { setDraft({ ...project, pods: project.pods.map(keyed) }); setMessage(""); }, [project]);

  const setPods = (pods: Step[]) => setDraft((d) => ({ ...d, pods }));

  React.useEffect(() => {
    setNamespaces([]);
    if (!draft.cluster_id) return;
    api<string[]>(`/cluster/namespaces?cluster_id=${draft.cluster_id}`).then(setNamespaces).catch(() => {});
  }, [draft.cluster_id]);

  /** Adds every pod of the cluster that is not in the list yet, at the end. */
  async function getPods() {
    if (!draft.cluster_id) return;
    setBusy(true); setMessage("");
    try {
      const data = await api<{ pods: Pod[] }>(`/cluster/pods?cluster_id=${draft.cluster_id}`);
      const have = new Set(draft.pods.map((p) => p.workload));
      const inside = data.pods.filter((p) => !draft.namespace || p.namespace === draft.namespace);
      const added = [...new Set(inside.map((p) => p.workload))].filter((w) => !have.has(w)).sort();
      setPods([...draft.pods, ...added.map((workload) => keyed({ workload, name: "", script: "", line_has: "" }))]);
      setMessage(added.length ? `${added.length} pod(s) added. Remove the ones you don't need.` : "No new pods.");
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
    <Card className="w-full max-w-5xl" role="dialog" aria-modal="true" aria-label="Project setup">
      <div className="mb-3 flex items-center">
        <CardTitle className="mb-0 flex-1">{project.id ? `Setup: ${project.name}` : "New project"}</CardTitle>
        <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}><X /></Button>
      </div>
      {!clusters.length && <Notice strong>Add a cluster first, on the <Link className="underline" href="/connections/">Clusters</Link> page.</Notice>}
      <div className="text-sm font-semibold">1. Cluster and namespace</div>
      <div className="mt-2 flex flex-wrap items-end gap-2">
        <Label>Project name<Input value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} placeholder="My project" /></Label>
        <Label>Cluster
          <Select value={draft.cluster_id} onChange={(e) => setDraft({ ...draft, cluster_id: e.target.value, namespace: "", pods: [] })}>
            {!clusters.length && <option value="">No clusters yet</option>}
            {clusters.map((c) => <option key={c.id} value={c.id}>{c.cluster_name}</option>)}
          </Select>
        </Label>
        <Label>Namespace
          <Select value={draft.namespace ?? ""} onChange={(e) => setDraft({ ...draft, namespace: e.target.value, pods: [] })}>
            <option value="">All namespaces</option>
            {namespaces.map((n) => <option key={n} value={n}>{n}</option>)}
          </Select>
        </Label>
        <Button variant="outline" onClick={getPods} disabled={!draft.cluster_id || busy}><RefreshCw /> {busy ? "Getting pods…" : "Get pods"}</Button>
      </div>
      <div className="mt-5 text-sm font-semibold">2. Pods and steps</div>
      <p className="mt-1 text-xs text-muted-foreground">
        Remove the pods you don't need and drag the rest into order. <b>Line has</b> picks the log line for a step (like <b>received</b>); leave it empty for any line with the ID.
        The script is the sentence shown when the step is found; <b>@id</b> (or <b>@search</b>) becomes what you searched. The copy button gives a pod another step.
      </p>
      <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={dragEnd}>
        <SortableContext items={draft.pods.map((p) => p.key)} strategy={verticalListSortingStrategy}>
          {draft.pods.length > 0 && (
            <div className={cn("mt-3 grid gap-2 px-2 text-xs font-medium text-muted-foreground", COLUMNS)}>
              <span className="w-4" /><span>#</span><span>Pod</span><span>Line has</span><span>Script</span><span className="w-9" /><span className="w-9" />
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
      {!draft.pods.length && <p className="mt-3 text-sm text-muted-foreground">Press Get pods to list the pods of the cluster.</p>}
      <div className="mt-4 flex flex-wrap items-center gap-2">
        <Button onClick={save} disabled={!draft.name.trim() || !draft.pods.length}>Save project</Button>
        <Button variant="outline" onClick={onClose}>Cancel</Button>
        {project.id && <Button variant="ghost" onClick={remove}>Delete</Button>}
        {message && <span className="text-sm">{message}</span>}
      </div>
    </Card>
  );
}

function SearchBox({ project }: { project: Project }) {
  const [value, setValue] = React.useState("");
  const [hours, setHours] = React.useState(24);
  const [busy, setBusy] = React.useState(false);
  const [progress, setProgress] = React.useState<Progress | null>(null);
  const [error, setError] = React.useState("");
  const [results, setResults] = React.useState<Results | null>(null);
  const [open, setOpen] = React.useState<number | null>(null);
  React.useEffect(() => { setResults(null); setError(""); }, [project.id]);

  async function run(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true); setError(""); setResults(null); setOpen(null);
    try {
      setResults(await runSearch({ value, project_id: project.id, flow: "none", time: { last_minutes: hours * 60 } }, setProgress));
    } catch (err: any) {
      setError(err.message);
    }
    setBusy(false); setProgress(null);
  }

  const lines = results?.project?.lines ?? [];
  return (
    <Card>
      <form onSubmit={run} className="flex flex-wrap items-end gap-2">
        <Label className="min-w-64 flex-1">ID or text<Input value={value} onChange={(e) => setValue(e.target.value)} placeholder="Transaction ID, request ID or any text" /></Label>
        <Label>Since
          <Select value={hours} onChange={(e) => setHours(Number(e.target.value))}>
            {[1, 6, 24, 72, 168].map((h) => <option key={h} value={h}>{h < 24 ? `${h} hour${h > 1 ? "s" : ""}` : `${h / 24} day${h > 24 ? "s" : ""}`} ago</option>)}
          </Select>
        </Label>
        <Button type="submit" disabled={busy || !value.trim()}><Search /> {busy ? "Searching…" : "Search"}</Button>
      </form>
      {progress && <p className="mt-2 text-sm text-muted-foreground">{progress.done} of {progress.total} logs read, {progress.matches} lines found</p>}
      <Notice strong>{error}</Notice>
      {results && (
        <div className="mt-4 flex flex-col gap-1" data-testid="project-result">
          {results.warnings.map((w) => <Notice key={w}>{w}</Notice>)}
          {lines.map((l, i) => (
            <div key={i} className="rounded-md border">
              <button onClick={() => setOpen(open === i ? null : i)} disabled={!l.found} aria-expanded={open === i} data-testid="project-line"
                className={cn("grid w-full grid-cols-[1rem_2rem_minmax(8rem,12rem)_1fr_auto] items-center gap-2 p-2 text-left text-sm", l.found && "cursor-pointer hover:bg-muted", !l.found && "text-muted-foreground")}>
                <ChevronRight className={cn("size-4 text-muted-foreground transition-transform", open === i && "rotate-90", !l.found && "invisible")} />
                <span className="font-semibold">{i + 1}</span>
                <span className="truncate font-medium">{l.name}</span>
                <span className={cn("break-words", l.error && "font-semibold")}>{l.found ? l.text : "not found"}</span>
                <span className="flex items-center gap-2 font-mono text-xs">
                  {clock(l.timestamp)}
                  {l.error && <Badge>error</Badge>}
                  {l.count > 1 && <Badge variant="muted">{l.count} lines</Badge>}
                </span>
              </button>
              {open === i && l.found && (
                <div className="max-h-72 overflow-auto border-t bg-muted p-2 font-mono text-xs leading-5 whitespace-pre-wrap break-all">
                  {l.matches.map((x, k) => <div key={k}>{clock(x.timestamp)} {x.text}</div>)}
                </div>
              )}
            </div>
          ))}
        </div>
      )}
    </Card>
  );
}

function Screen() {
  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [projects, setProjects] = React.useState<Project[] | null>(null);
  const [chosen, setChosen] = React.useState<string>("");
  const [editing, setEditing] = React.useState<"edit" | "new" | null>(null);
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
  React.useEffect(() => { load(); }, [load]);

  React.useEffect(() => {
    if (!editing) return;
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setEditing(null);
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [editing]);

  const fresh = React.useMemo<Project>(() => ({ name: "", cluster_id: clusters[0]?.id ?? "", namespace: "", pods: [] }), [clusters]);
  const project = projects?.find((p) => p.id === chosen);

  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        {!!projects?.length && (
          <Select className="w-auto min-w-56" value={chosen} onChange={(e) => setChosen(e.target.value)} aria-label="Project">
            {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </Select>
        )}
        {project && <Button variant="outline" onClick={() => setEditing("edit")}><Pencil /> Edit setup</Button>}
        <Button variant="outline" onClick={() => setEditing("new")}><Plus /> New project</Button>
      </div>
      <Notice strong>{error}</Notice>
      {projects && !projects.length && (
        <Card>
          <CardTitle>Start here</CardTitle>
          <ol className="list-decimal space-y-1 pl-5 text-sm">
            <li>Add your cluster on the <Link className="underline" href="/connections/">Clusters</Link> page (endpoint, CA certificate and token).</li>
            <li>Press <b>New project</b>, pick the cluster and namespace, and press <b>Get pods</b>.</li>
            <li>Keep the pods you need, put them in order and write a script for each step.</li>
            <li>Save, then search for any ID.</li>
          </ol>
        </Card>
      )}
      {project && <SearchBox project={project} />}
      {editing && (
        <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto bg-black/40 p-4 md:p-10" onMouseDown={(e) => e.target === e.currentTarget && setEditing(null)}>
          <Setup project={editing === "edit" && project ? project : fresh} clusters={clusters}
            onClose={() => setEditing(null)}
            onSaved={(id) => { setEditing(null); load(id); }}
            onDeleted={() => { setEditing(null); load(); }} />
        </div>
      )}
    </>
  );
}

export default function Page() {
  return <Shell title="Projects"><Screen /></Shell>;
}
