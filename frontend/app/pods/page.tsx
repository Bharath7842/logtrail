"use client";
import { closestCenter, DndContext, KeyboardSensor, PointerSensor, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import { arrayMove, SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { GripVertical, RefreshCw, X } from "lucide-react";
import * as React from "react";
import { Shell } from "@/components/shell";
import { Badge, Button, Card, CardTitle, Input, Notice, Select, Switch, Table, Tabs, TabsContent, TabsList, TabsTrigger, Td, Th } from "@/components/ui";
import { api } from "@/lib/api";
import type { Cluster, Pod, PodConfig } from "@/lib/types";

type Row = PodConfig & { pods: Pod[]; keywordText: string };

function SortableRow({ row, serial, update, openLog }: { row: Row; serial: number; update: (patch: Partial<Row>) => void; openLog: (p: Pod, container: string) => void }) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: row.workload_reference });
  return (
    <div ref={setNodeRef} style={{ transform: CSS.Transform.toString(transform), transition }} data-testid="pod-row"
      className={`grid items-start gap-3 rounded-lg border bg-background p-3 lg:grid-cols-[auto_2.5rem_minmax(12rem,1.4fr)_1fr_1fr_1.4fr_auto] ${isDragging ? "relative z-10 shadow-lg" : ""} ${row.enabled ? "" : "opacity-60"}`}>
      <button {...attributes} {...listeners} aria-label={`Drag ${row.display_name || row.workload_reference}`} className="cursor-grab touch-none py-2 text-muted-foreground active:cursor-grabbing">
        <GripVertical className="size-4" />
      </button>
      <span className="py-2 text-sm font-semibold">{serial}</span>
      <div className="min-w-0">
        <div className="text-xs break-all text-muted-foreground">{row.workload_reference}</div>
        {row.pods.map((p) => (
          <div key={p.id} className="mt-1 flex flex-wrap items-center gap-1.5 text-sm">
            <span className="font-mono text-xs break-all">{p.name}</span>
            <Badge variant={p.status === "Running" ? "outline" : "default"}>{p.status}</Badge>
            {p.restarts > 0 && <Badge variant="muted">{p.restarts} restart{p.restarts > 1 ? "s" : ""}</Badge>}
            {p.containers.map((c) => <button key={c.name} onClick={() => openLog(p, c.name)} className="cursor-pointer text-xs underline underline-offset-4">{c.name} log</button>)}
          </div>
        ))}
        {!row.pods.length && <Badge variant="muted">no running pod</Badge>}
      </div>
      <Input aria-label="Display name" placeholder="Display name" value={row.display_name} onChange={(e) => update({ display_name: e.target.value })} />
      <Input aria-label="Group" placeholder="Group" value={row.group_name} onChange={(e) => update({ group_name: e.target.value })} />
      <Input aria-label="Search keywords" placeholder="Keywords, comma separated" value={row.keywordText} onChange={(e) => update({ keywordText: e.target.value })} />
      <Switch className="mt-2" aria-label="Enabled" checked={row.enabled} onCheckedChange={(v) => update({ enabled: v })} />
    </div>
  );
}

function LogPanel({ pod, container, onClose }: { pod: Pod; container: string; onClose: () => void }) {
  const [lines, setLines] = React.useState<string[]>([]);
  const [follow, setFollow] = React.useState(false);
  const [error, setError] = React.useState("");
  const url = `/pods/${pod.id}/logs?container=${encodeURIComponent(container)}`;

  React.useEffect(() => {
    setError("");
    if (!follow) {
      api<{ lines: string[] }>(`${url}&tail=500`).then((d) => setLines(d.lines)).catch((e) => setError(e.message));
      return;
    }
    setLines([]);
    const events = new EventSource(`/api${url}&follow=true&tail=100`);
    events.onmessage = (e) => setLines((l) => [...l.slice(-999), e.data]);
    events.onerror = () => events.close();
    return () => events.close();
  }, [url, follow]);

  return (
    <Card>
      <div className="mb-2 flex flex-wrap items-center gap-3">
        <CardTitle className="mb-0 flex-1 break-all">{pod.name} / {container}</CardTitle>
        <label className="flex items-center gap-2 text-sm"><Switch checked={follow} onCheckedChange={setFollow} /> Live</label>
        <Button variant="ghost" size="icon" aria-label="Close log" onClick={onClose}><X /></Button>
      </div>
      <Notice strong>{error}</Notice>
      <pre className="max-h-96 overflow-auto rounded-md border p-3 text-xs whitespace-pre-wrap break-all">{lines.join("\n") || "No lines."}</pre>
    </Card>
  );
}

function PodsScreen() {
  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [clusterId, setClusterId] = React.useState("");
  const [rows, setRows] = React.useState<Row[]>([]);
  const [dirty, setDirty] = React.useState(false);
  const [message, setMessage] = React.useState("");
  const [error, setError] = React.useState("");
  const [checks, setChecks] = React.useState<{ name: string; ok: boolean; message: string }[]>([]);
  const [nodes, setNodes] = React.useState<any[]>([]);
  const [nodePools, setPools] = React.useState<any[]>([]);
  const [log, setLog] = React.useState<{ pod: Pod; container: string } | null>(null);
  const dirtyRef = React.useRef(false);
  dirtyRef.current = dirty;
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 4 } }), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }));

  React.useEffect(() => {
    api<Cluster[]>("/clusters").then((c) => { setClusters(c); setClusterId(c[0]?.id || ""); }).catch((e) => setError(e.message));
  }, []);

  const load = React.useCallback(async () => {
    if (!clusterId) return;
    try {
      const data = await api<{ pods: Pod[]; configurations: PodConfig[] }>(`/cluster/pods?cluster_id=${clusterId}`);
      setRows((current) => {
        // Keep unsaved edits while pods change underneath.
        const saved: PodConfig[] = dirtyRef.current ? current : data.configurations;
        const workloads = [...new Set([...saved.map((c) => c.workload_reference), ...data.pods.map((p) => p.workload)])];
        return workloads.map((w) => {
          const c = saved.find((x) => x.workload_reference === w) as Row | undefined;
          return {
            cluster_id: clusterId, workload_reference: w, display_name: c?.display_name ?? "", group_name: c?.group_name ?? "", enabled: c?.enabled ?? true,
            serial_number: c?.serial_number ?? 0, sort_order: c?.sort_order ?? 1e6, search_configuration: c?.search_configuration ?? { keywords: [] },
            keywordText: c?.keywordText ?? c?.search_configuration?.keywords.join(", ") ?? "", pods: data.pods.filter((p) => p.workload === w),
          };
        }).sort((a, b) => a.group_name.localeCompare(b.group_name) || a.sort_order - b.sort_order || a.workload_reference.localeCompare(b.workload_reference));
      });
      setError("");
    } catch (e: any) {
      setError(e.message);
    }
  }, [clusterId]);

  React.useEffect(() => {
    setRows([]); setDirty(false); dirtyRef.current = false; setChecks([]); setNodes([]); setPools([]); setLog(null);
    if (!clusterId) return;
    load();
    api<any[]>(`/cluster/nodes?cluster_id=${clusterId}`).then(setNodes).catch(() => {});
    api<any[]>(`/cluster/node-pools?cluster_id=${clusterId}`).then(setPools).catch(() => {});
    // Refresh when pods are created, deleted or restarted.
    let timer: ReturnType<typeof setTimeout>;
    const events = new EventSource(`/api/cluster/watch?cluster_id=${clusterId}`);
    events.onmessage = () => { clearTimeout(timer); timer = setTimeout(load, 1500); };
    return () => { clearTimeout(timer); events.close(); };
  }, [clusterId, load]);

  const edit = (next: Row[]) => { setRows(next); setDirty(true); setMessage(""); };

  function dragEnd({ active, over }: DragEndEvent) {
    if (!over || active.id === over.id) return;
    const from = rows.findIndex((r) => r.workload_reference === active.id);
    const to = rows.findIndex((r) => r.workload_reference === over.id);
    // Dropping onto a row in another group moves the pod into that group.
    const moved = rows.map((r, i) => (i === from ? { ...r, group_name: rows[to].group_name } : r));
    edit(arrayMove(moved, from, to));
  }

  async function save() {
    const list = rows.map(({ pods, keywordText, ...c }, i) => ({ ...c, serial_number: i + 1, sort_order: i, search_configuration: { keywords: keywordText.split(",").map((k) => k.trim()).filter(Boolean) } }));
    try {
      await api("/pods/arrangement", "PUT", list);
      setDirty(false);
      setMessage("Arrangement saved.");
    } catch (e: any) {
      setError(e.message);
    }
  }

  const restore = () => { setDirty(false); dirtyRef.current = false; setRows([]); load(); };

  async function test() {
    setChecks([]);
    setMessage("Testing…");
    try {
      const r = await api<{ connected: boolean; checks: typeof checks }>("/cluster/test-connection", "POST", { cluster_id: clusterId });
      setChecks(r.checks);
      setMessage(r.connected ? "Connected: every check passed." : "Not connected. See the failed checks below.");
    } catch (e: any) {
      setMessage("");
      setError(e.message);
    }
  }

  let group: string | null = null;
  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <Select className="w-auto min-w-56" value={clusterId} onChange={(e) => setClusterId(e.target.value)} aria-label="Cluster">
          {!clusters.length && <option value="">No clusters yet</option>}
          {clusters.map((c) => <option key={c.id} value={c.id}>{c.provider.toUpperCase()} · {c.cluster_name}</option>)}
        </Select>
        <Button variant="outline" onClick={test} disabled={!clusterId}>Test connection</Button>
        <Button variant="outline" onClick={load} disabled={!clusterId}><RefreshCw /> Refresh</Button>
      </div>
      <Notice strong>{error}</Notice>
      <Notice>{message}</Notice>
      {checks.length > 0 && (
        <Card>
          <ul className="space-y-2 text-sm" data-testid="checks">
            {checks.map((c) => (
              <li key={c.name} className="flex flex-wrap items-center gap-2">
                <Badge variant={c.ok ? "outline" : "default"}>{c.ok ? "OK" : "Failed"}</Badge>
                <span className="font-medium">{c.name}</span>
                <span className="break-all text-muted-foreground">{c.message}</span>
              </li>
            ))}
          </ul>
        </Card>
      )}
      <Tabs defaultValue="pods">
        <TabsList>
          <TabsTrigger value="pods">Pods</TabsTrigger>
          <TabsTrigger value="infra">Nodes and pools</TabsTrigger>
        </TabsList>
        <TabsContent value="pods" className="mt-3 flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <Button onClick={save} disabled={!dirty}>Save arrangement</Button>
            <Button variant="outline" onClick={restore} disabled={!dirty}>Restore saved</Button>
            <span className="text-xs text-muted-foreground">Drag to reorder. Real pod names are never changed.</span>
          </div>
          <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={dragEnd}>
            <SortableContext items={rows.map((r) => r.workload_reference)} strategy={verticalListSortingStrategy}>
              <div className="flex flex-col gap-2">
                {rows.map((r, i) => {
                  const header = r.group_name !== group && r.group_name ? r.group_name : null;
                  group = r.group_name;
                  return (
                    <React.Fragment key={r.workload_reference}>
                      {header && <div className="mt-2 text-sm font-semibold">{header}</div>}
                      <SortableRow row={r} serial={i + 1} openLog={(pod, container) => setLog({ pod, container })}
                        update={(patch) => edit(rows.map((x) => (x.workload_reference === r.workload_reference ? { ...x, ...patch } : x)))} />
                    </React.Fragment>
                  );
                })}
              </div>
            </SortableContext>
          </DndContext>
          {log && <LogPanel pod={log.pod} container={log.container} onClose={() => setLog(null)} />}
        </TabsContent>
        <TabsContent value="infra" className="mt-3 grid gap-4 xl:grid-cols-2">
          <Card>
            <CardTitle>Node pools</CardTitle>
            <Table>
              <thead><tr><Th>Name</Th><Th>Nodes</Th><Th>Machine</Th><Th>Version</Th><Th>Status</Th></tr></thead>
              <tbody>{nodePools.map((p) => <tr key={p.name}><Td>{p.name}</Td><Td>{p.nodes ?? "-"}</Td><Td>{p.machine}</Td><Td>{p.version}</Td><Td>{p.status}</Td></tr>)}</tbody>
            </Table>
            {!nodePools.length && <p className="mt-2 text-sm text-muted-foreground">No cloud node pool data for this connection.</p>}
          </Card>
          <Card>
            <CardTitle>Worker nodes</CardTitle>
            <Table>
              <thead><tr><Th>Node</Th><Th>Pool</Th><Th>Version</Th><Th>Ready</Th></tr></thead>
              <tbody>{nodes.map((n) => <tr key={n.name}><Td>{n.name}</Td><Td>{n.pool || "-"}</Td><Td>{n.version}</Td><Td>{n.ready ? "Yes" : "No"}</Td></tr>)}</tbody>
            </Table>
          </Card>
        </TabsContent>
      </Tabs>
    </>
  );
}

export default function Page() {
  return <Shell title="Pods"><PodsScreen /></Shell>;
}
