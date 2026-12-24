"use client";
import { Download, RefreshCw, Route, Save } from "lucide-react";
import Link from "next/link";
import * as React from "react";
import { Shell, useUser } from "@/components/shell";
import { Badge, Button, Card, CardTitle, CheckRow, Input, Label, Notice, Select, Table, Td, Th } from "@/components/ui";
import { api } from "@/lib/api";
import { runSearch } from "@/lib/search";
import type { Cluster, Flow, Line, Pod, Progress, Results, SavedFlow, Server, Trace } from "@/lib/types";
import { cn } from "@/lib/utils";

const utc = (t: string | null) => (t ? t.replace("T", " ").replace("Z", "").slice(0, 23) : "");
const clock = (t: string | null) => utc(t).slice(11);

/** Connect an AWS account without leaving the page: pick a profile and a region. */
function QuickConnect({ onDone }: { onDone: () => void }) {
  const [profiles, setProfiles] = React.useState<string[]>([]);
  const [profile, setProfile] = React.useState("");
  const [region, setRegion] = React.useState("us-east-1");
  const [busy, setBusy] = React.useState(false);
  const [message, setMessage] = React.useState("");

  React.useEffect(() => { api<string[]>("/aws/profiles").then((p) => { setProfiles(p); setProfile(p[0] ?? ""); }).catch(() => {}); }, []);

  async function connect() {
    setBusy(true); setMessage("");
    try {
      const r = await api("/cloud/connect", "POST", { name: `AWS ${profile || region}`, provider: "aws", region, fields: profile ? { profile } : {} });
      setMessage(r.warning || `${r.clusters} cluster(s) found.`);
      onDone();
    } catch (e: any) {
      setMessage(e.message);
    }
    setBusy(false);
  }

  return (
    <div className="flex flex-col gap-2 rounded-md border p-3">
      <span className="text-sm font-medium">Connect AWS</span>
      <Label>Profile
        <Select value={profile} onChange={(e) => setProfile(e.target.value)}>
          <option value="">(default credentials)</option>
          {profiles.map((p) => <option key={p}>{p}</option>)}
        </Select>
      </Label>
      <Label>Region<Input value={region} onChange={(e) => setRegion(e.target.value)} /></Label>
      <Button onClick={connect} disabled={busy}>{busy ? "Connecting…" : "Connect"}</Button>
      {message && <p className="text-xs break-all text-muted-foreground">{message}</p>}
      <p className="text-xs text-muted-foreground">Azure, GCP, Oracle or a kubeconfig: <Link className="underline" href="/connections/">Clouds</Link>.</p>
    </div>
  );
}

/** A flow made from what was just seen, so the next trace can report what is missing. */
function flowFrom(trace: Trace, name: string): Flow {
  const names: string[] = [];
  for (const r of trace.rows) if (!names.includes(r.hop)) names.push(r.hop);
  return {
    name, description: "Saved from a trace", burst_seconds: 2, outcomes: [], rules: [],
    hops: names.map((n, i) => ({ code: String(i + 1), name: n, service: n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") })),
  };
}

function TraceView({ results, onFlowSaved }: { results: Results; onFlowSaved: () => void }) {
  const trace = results.trace!;
  const [open, setOpen] = React.useState<number | null>(null);
  const [name, setName] = React.useState("");
  const [message, setMessage] = React.useState("");
  const raw = React.useMemo(
    () => results.sources.flatMap((s) => s.blocks.flat().filter((l) => l.is_match).map((l) => ({ pod: s.pod, line: l }))).sort((a, b) => (a.line.timestamp ?? "~").localeCompare(b.line.timestamp ?? "~")),
    [results],
  );

  React.useEffect(() => { setOpen(null); setMessage(""); }, [results]);

  /** Lines within two seconds of the row, from the same log. */
  function around(i: number): Line[] {
    const row = trace.rows[i];
    const lines = results.sources[row.source]?.blocks.flat() ?? [];
    if (!row.timestamp) return lines.filter((l) => Math.abs(l.line_no - row.line_no) <= 5);
    const at = Date.parse(row.timestamp);
    return lines.filter((l) => l.timestamp && Math.abs(Date.parse(l.timestamp) - at) <= 2000);
  }

  function download() {
    const cell = (v: string) => `"${(/^[=+\-@]/.test(v) ? "'" : "") + v.replace(/"/g, '""')}"`;
    const csv = [["timestamp_utc", "hop", "name", "pod", "outcome"], ...trace.rows.map((r) => [utc(r.timestamp), r.code, r.hop, r.service, r.outcome])].map((r) => r.map(cell).join(",")).join("\r\n");
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([csv], { type: "text/csv" }));
    a.download = `trace-${results.searched[0]}.csv`;
    a.click();
    URL.revokeObjectURL(a.href);
  }

  async function saveFlow() {
    try {
      await api("/flows", "POST", flowFrom(trace, name.trim()));
      setMessage(`Saved. The next trace can use "${name.trim()}" and will show which hops are missing.`);
      setName("");
      onFlowSaved();
    } catch (e: any) {
      setMessage(e.message);
    }
  }

  return (
    <Card data-testid="trace">
      <CardTitle className="break-all">Trace: {results.searched.join(", ")}</CardTitle>
      <div className="mb-3 flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium">Status</span>
        <Badge variant={trace.level === "error" ? "default" : "outline"} className="text-sm" data-testid="trace-status">{trace.status}</Badge>
        <span className="text-muted-foreground">{trace.flow ? `Flow: ${trace.flow}` : "No flow: services in time order"}</span>
      </div>
      <div className="mb-3 flex flex-col gap-2">
        {trace.notes.map((n) => <Notice key={n.text} strong={n.level === "error"}>{n.text}</Notice>)}
        {results.warnings.map((w) => <Notice key={w}>{w}</Notice>)}
        {results.sources.some((s) => s.status === "INCOMPLETE" || s.warnings.length > 0) && <Notice>Some logs were not read in full. <Link className="underline" href={`/search/?result=${results.id}`}>See which</Link>.</Notice>}
      </div>
      {trace.rows.length === 0 ? (
        <Notice strong>No log lines found. Widen the time window and check the cluster, namespace and pods. Pod logs only go back as far as the running containers.</Notice>
      ) : (
        <>
          <Table>
            <thead><tr><Th>Time (UTC)</Th><Th>Hop</Th><Th>Pod or file</Th><Th>Outcome</Th></tr></thead>
            <tbody>
              {trace.rows.map((r, i) => (
                <React.Fragment key={i}>
                  <tr onClick={() => setOpen(open === i ? null : i)} data-testid="trace-row" className={cn("cursor-pointer align-top hover:bg-muted", r.error && "font-semibold")}>
                    <Td className={cn("border-l-4 border-l-transparent font-mono text-xs whitespace-nowrap", r.error && "border-l-primary")}>{utc(r.timestamp) || "no time"}</Td>
                    <Td><button className="cursor-pointer text-left">{r.code && <span className="mr-1 font-mono text-xs text-muted-foreground">{r.code}</span>}{r.hop}</button></Td>
                    <Td className="font-mono text-xs break-all" title={r.service}>{r.service.startsWith("/") ? r.service.split("/").pop() : r.service}</Td>
                    <Td className="min-w-64 break-words">{r.outcome}</Td>
                  </tr>
                  {open === i && (
                    <tr>
                      <Td colSpan={4} className="bg-muted">
                        <div className="max-h-72 overflow-auto font-mono text-xs leading-5 whitespace-pre-wrap break-all">
                          {around(i).map((l) => <div key={l.line_no} className={cn(l.is_match && "font-bold")}>{clock(l.timestamp)} {l.display}</div>)}
                          {!around(i).length && "No other lines were kept around this one."}
                        </div>
                      </Td>
                    </tr>
                  )}
                </React.Fragment>
              ))}
            </tbody>
          </Table>
          <p className="mt-2 text-xs text-muted-foreground">Click a row to see the lines within 2 seconds of it.</p>
        </>
      )}
      {trace.missing.length > 0 && <p className="mt-3 text-sm" data-testid="missing"><span className="font-medium">No lines for hops:</span> {trace.missing.join(", ")}. The request may not have reached them, or the window is too narrow.</p>}
      <div className="mt-4 flex flex-wrap items-center gap-2">
        <Button variant="outline" size="sm" onClick={download} disabled={!trace.rows.length}><Download /> CSV</Button>
        <Button variant="outline" size="sm" asChild><Link href={`/search/?result=${results.id}`}>Full results</Link></Button>
        {!trace.flow && trace.rows.length > 0 && (
          <>
            <Input className="ml-auto h-8 w-52" placeholder="Name this path as a flow" value={name} onChange={(e) => setName(e.target.value)} />
            <Button size="sm" onClick={saveFlow} disabled={!name.trim()}><Save /> Save as flow</Button>
          </>
        )}
      </div>
      {message && <p className="mt-2 text-sm">{message}</p>}
      {raw.length > 0 && (
        <details className="mt-4 rounded-md border p-3">
          <summary className="cursor-pointer text-sm font-medium">Raw logs ({raw.length} lines)</summary>
          <div className="mt-2 max-h-96 overflow-auto font-mono text-xs leading-5 whitespace-pre-wrap break-all">
            {raw.map(({ pod, line }, i) => <div key={i}>{clock(line.timestamp)} [{pod}] {line.original}</div>)}
          </div>
        </details>
      )}
    </Card>
  );
}

function Screen() {
  const admin = useUser().role === "admin";
  const [source, setSource] = React.useState("pods");
  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [clusterId, setClusterId] = React.useState("");
  const [namespace, setNamespace] = React.useState("");
  const [namespaces, setNamespaces] = React.useState<string[]>([]);
  const [pods, setPods] = React.useState<Pod[]>([]);
  const [skipped, setSkipped] = React.useState<string[]>([]);
  const [filter, setFilter] = React.useState("");
  const [servers, setServers] = React.useState<Server[]>([]);
  const [pickedServers, setPickedServers] = React.useState<string[]>([]);
  const [flows, setFlows] = React.useState<SavedFlow[]>([]);
  const [flow, setFlow] = React.useState("auto");
  const [txn, setTxn] = React.useState("");
  const [mode, setMode] = React.useState<"since" | "around">("since");
  const [hours, setHours] = React.useState(24);
  const [date, setDate] = React.useState("");
  const [at, setAt] = React.useState("");
  const [pad, setPad] = React.useState(6);
  const [busy, setBusy] = React.useState(false);
  const [progress, setProgress] = React.useState<Progress | null>(null);
  const [error, setError] = React.useState("");
  const [results, setResults] = React.useState<Results | null>(null);

  const loadClusters = React.useCallback(async () => {
    const list = await api<Cluster[]>("/clusters");
    setClusters(list);
    setClusterId((v) => (list.some((c) => c.id === v) ? v : list[0]?.id || ""));
  }, []);
  const loadFlows = React.useCallback(() => { api<SavedFlow[]>("/flows").then(setFlows).catch(() => {}); }, []);
  const loadServers = React.useCallback(() => { api<Server[]>("/servers").then(setServers).catch(() => {}); }, []);

  React.useEffect(() => {
    loadClusters().catch((e) => setError(e.message));
    loadFlows();
    loadServers();
    const now = new Date().toISOString();
    setDate(now.slice(0, 10));
    setAt(now.slice(11, 16));
    const saved = new URLSearchParams(window.location.search).get("result");
    if (saved) api<Results>(`/search/results/${saved}`).then((r) => { setResults(r); setTxn(r.searched.join(" ")); }).catch((e) => setError(e.message));
  }, [loadClusters, loadFlows, loadServers]);

  const loadPods = React.useCallback(async (id: string) => {
    setPods([]); setNamespaces([]);
    if (!id) return;
    try {
      const [ns, data] = await Promise.all([api<string[]>(`/cluster/namespaces?cluster_id=${id}`), api<{ pods: Pod[] }>(`/cluster/pods?cluster_id=${id}`)]);
      setNamespaces(ns);
      setPods(data.pods);
    } catch (e: any) {
      setError(`Could not read the pods: ${e.message}. Your cloud sign-in may have expired.`);
    }
  }, []);
  React.useEffect(() => { setSkipped([]); setNamespace(""); loadPods(clusterId); }, [clusterId, loadPods]);

  const inNamespace = pods.filter((p) => !namespace || p.namespace === namespace);
  const chosen = inNamespace.filter((p) => !skipped.includes(p.workload));
  const window_ = React.useMemo(() => {
    if (mode === "since") return { last_minutes: hours * 60 };
    const center = Date.parse(`${date}T${at || "00:00"}:00Z`);
    if (Number.isNaN(center)) return null;
    return { from: new Date(center - pad * 3600_000).toISOString(), to: new Date(center + pad * 3600_000).toISOString() };
  }, [mode, hours, date, at, pad]);

  const ready = !!txn.trim() && !!window_ && (source === "pods" ? !!clusterId && chosen.length > 0 : pickedServers.length > 0);

  async function run(request: unknown) {
    setBusy(true); setError(""); setResults(null); setProgress(null);
    try {
      setResults(await runSearch(request, setProgress));
    } catch (e: any) {
      setError(e.message);
    }
    setBusy(false);
  }

  const request = (over: Record<string, unknown>) => ({ mode: "exact", before: 30, after: 30, error_detection: true, flow, ...over });

  function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!ready) return;
    const value = txn.trim();
    run(request(source === "pods"
      ? { value, time: window_, cluster_id: clusterId, namespaces: namespace ? [namespace] : [], workloads: skipped.length ? [...new Set(chosen.map((p) => p.workload))] : [] }
      : { value, time: window_, servers: pickedServers.map((server_id) => ({ server_id })) }));
  }

  async function sample() {
    setError("");
    try {
      const { cluster_id } = await api<{ cluster_id: string }>("/mock/load", "POST");
      await loadClusters();
      loadFlows(); loadServers();
      const list = await api<Server[]>("/servers");
      const mock = list.find((s) => s.name === "Mock server");
      setClusterId(cluster_id); setSource("pods"); setTxn("898888377"); setMode("since"); setHours(1); setFlow("auto");
      await run(request({ value: "898888377", flow: "auto", time: { last_minutes: 60 }, cluster_id, servers: mock ? [{ server_id: mock.id }] : [] }));
    } catch (e: any) {
      setError(e.message);
    }
  }

  const toggle = (list: string[], v: string, on: boolean) => (on ? [...list, v] : list.filter((x) => x !== v));

  return (
    <form onSubmit={submit} className="grid items-start gap-5 lg:grid-cols-[19rem_minmax(0,1fr)]">
      <Card className="flex flex-col gap-4">
        <Label>Log source
          <Select value={source} onChange={(e) => setSource(e.target.value)}>
            <option value="pods">Kubernetes pods</option>
            <option value="servers">Server log files</option>
          </Select>
        </Label>
        {source === "pods" ? (
          <>
            {clusters.length > 0 && (
              <>
                <Label>Cluster
                  <Select value={clusterId} onChange={(e) => setClusterId(e.target.value)}>
                    {clusters.map((c) => <option key={c.id} value={c.id}>{c.provider.toUpperCase()} · {c.cluster_name}</option>)}
                  </Select>
                </Label>
                <Label>Namespace
                  <Select value={namespace} onChange={(e) => setNamespace(e.target.value)}>
                    <option value="">All namespaces</option>
                    {namespaces.map((n) => <option key={n}>{n}</option>)}
                  </Select>
                </Label>
                <details className="rounded-md border p-3">
                  <summary className="cursor-pointer text-sm font-medium">Pods: {chosen.length} of {inNamespace.length}</summary>
                  <div className="mt-2 flex gap-2">
                    <Input className="h-8" placeholder="Filter" value={filter} onChange={(e) => setFilter(e.target.value)} />
                    <Button size="sm" variant="ghost" onClick={() => setSkipped([])}>All</Button>
                    <Button size="sm" variant="ghost" onClick={() => setSkipped(inNamespace.map((p) => p.workload))}>None</Button>
                  </div>
                  <div className="mt-2 flex max-h-56 flex-col gap-2 overflow-auto">
                    {inNamespace.filter((p) => p.name.includes(filter)).map((p) => (
                      <CheckRow key={p.id} label={p.name} checked={!skipped.includes(p.workload)} onChange={(on) => setSkipped(toggle(skipped, p.workload, !on))} />
                    ))}
                  </div>
                </details>
                <Button variant="outline" size="sm" onClick={() => loadPods(clusterId)}><RefreshCw /> Refresh pods</Button>
              </>
            )}
            {admin && clusters.every((c) => c.provider === "mock") && <QuickConnect onDone={() => loadClusters()} />}
            {!admin && !clusters.length && <Notice>Ask your admin for access to a cluster.</Notice>}
          </>
        ) : (
          <div className="flex flex-col gap-2">
            {servers.map((s) => <CheckRow key={s.id} label={s.name} checked={pickedServers.includes(s.id)} onChange={(on) => setPickedServers(toggle(pickedServers, s.id, on))} />)}
            <p className="text-xs text-muted-foreground">Add a server and its log paths under <Link className="underline" href="/servers/">Servers</Link>.</p>
          </div>
        )}
        <Label>Flow
          <Select value={flow} onChange={(e) => setFlow(e.target.value)}>
            <option value="auto">Pick the best saved flow</option>
            <option value="none">No flow</option>
            {flows.map((f) => <option key={f.id} value={f.id}>{f.flow.name}</option>)}
          </Select>
        </Label>
        <p className="text-xs text-muted-foreground">A flow names the hops your requests go through. <Link className="underline" href="/flows/">Edit flows</Link></p>
      </Card>

      <div className="flex min-w-0 flex-col gap-4">
        <Card className="flex flex-col gap-4">
          <div className="grid gap-4 xl:grid-cols-[2fr_3fr]">
            <Label>Transaction ID<Input data-testid="txn" placeholder="Transaction, request or order ID" value={txn} onChange={(e) => setTxn(e.target.value)} /></Label>
            <fieldset className="flex flex-col gap-1.5 text-sm">
              <legend className="mb-1.5 font-medium">Time range</legend>
              <div className="flex gap-4">
                <label className="flex items-center gap-1.5"><input type="radio" className="accent-black" checked={mode === "since"} onChange={() => setMode("since")} /> Since</label>
                <label className="flex items-center gap-1.5"><input type="radio" className="accent-black" checked={mode === "around"} onChange={() => setMode("around")} /> Around a time</label>
              </div>
            </fieldset>
          </div>
          {mode === "since" ? (
            <Label className="max-w-48">Since
              <Select value={hours} onChange={(e) => setHours(Number(e.target.value))}>
                {[1, 6, 24, 72, 168].map((h) => <option key={h} value={h}>{h} hour{h > 1 ? "s" : ""} ago</option>)}
              </Select>
            </Label>
          ) : (
            <div className="grid gap-3 sm:grid-cols-3">
              <Label>Date (UTC)<Input type="date" value={date} onChange={(e) => setDate(e.target.value)} /></Label>
              <Label>Time (UTC)<Input type="time" value={at} onChange={(e) => setAt(e.target.value)} /></Label>
              <Label>Plus or minus hours<Input type="number" min={1} max={168} value={pad} onChange={(e) => setPad(Math.min(168, Math.max(1, Number(e.target.value))))} /></Label>
            </div>
          )}
          <div className="flex flex-wrap items-center gap-3">
            <Button type="submit" disabled={busy || !ready} data-testid="trace-button"><Route /> Trace</Button>
            {admin && !results && <Button variant="link" onClick={sample} disabled={busy} data-testid="sample">Try it with sample data</Button>}
            {busy && <span className="text-sm text-muted-foreground">{progress?.current || "Starting"} {progress?.total ? `(${progress.done} of ${progress.total})` : ""}</span>}
          </div>
        </Card>
        <Notice strong>{error}</Notice>
        {results?.trace && <TraceView results={results} onFlowSaved={loadFlows} />}
      </div>
    </form>
  );
}

export default function Page() {
  return <Shell title="Transaction trace"><Screen /></Shell>;
}
