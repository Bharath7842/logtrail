"use client";
import { Search as SearchIcon, Square } from "lucide-react";
import * as React from "react";
import { ResultsView } from "@/components/results";
import { Shell } from "@/components/shell";
import { Button, Card, CardTitle, CheckRow, Input, Label, Notice, Select, Textarea } from "@/components/ui";
import { api } from "@/lib/api";
import { runSearch } from "@/lib/search";
import type { Cluster, Pod, PodConfig, Progress, Results, Server } from "@/lib/types";

const RANGES: [string, string][] = [["15", "Last 15 minutes"], ["60", "Last 1 hour"], ["360", "Last 6 hours"], ["1440", "Last 24 hours"], ["10080", "Last 7 days"], ["all", "All available"], ["custom", "Between two times"]];
const LINES = ["0", "5", "10", "20", "30", "50"];

function LinesPicker({ label, value, onChange }: { label: string; value: number; onChange: (n: number) => void }) {
  const [custom, setCustom] = React.useState(false);
  const isCustom = custom || !LINES.includes(String(value));
  return (
    <Label>
      {label}
      <div className="flex gap-2">
        <Select value={isCustom ? "custom" : String(value)} onChange={(e) => { if (e.target.value === "custom") setCustom(true); else { setCustom(false); onChange(Number(e.target.value)); } }}>
          {LINES.map((n) => <option key={n} value={n}>{n} lines</option>)}
          <option value="custom">Custom</option>
        </Select>
        {isCustom && <Input type="number" min={0} max={500} className="w-24" value={value} onChange={(e) => onChange(Number(e.target.value))} />}
      </div>
    </Label>
  );
}

function SearchScreen() {
  const [value, setValue] = React.useState("");
  const [mode, setMode] = React.useState("exact");
  const [caseSensitive, setCaseSensitive] = React.useState(false);
  const [range, setRange] = React.useState("60");
  const [from, setFrom] = React.useState("");
  const [to, setTo] = React.useState("");
  const [before, setBefore] = React.useState(30);
  const [after, setAfter] = React.useState(30);
  const [errors, setErrors] = React.useState(true);
  const [previous, setPrevious] = React.useState(false);

  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [servers, setServers] = React.useState<Server[]>([]);
  const [clusterId, setClusterId] = React.useState("");
  const [namespaces, setNamespaces] = React.useState<string[]>([]);
  const [allNamespaces, setAllNamespaces] = React.useState<string[]>([]);
  const [pods, setPods] = React.useState<Pod[]>([]);
  const [configs, setConfigs] = React.useState<PodConfig[]>([]);
  const [picked, setPicked] = React.useState<string[] | null>(null);
  const [pickedServers, setPickedServers] = React.useState<string[]>([]);
  const [profiles, setProfiles] = React.useState<{ id: string; name: string; config: any }[]>([]);
  const [profileName, setProfileName] = React.useState("");

  const [busy, setBusy] = React.useState(false);
  const [jobId, setJobId] = React.useState("");
  const [progress, setProgress] = React.useState<Progress | null>(null);
  const [error, setError] = React.useState("");
  const [results, setResults] = React.useState<Results | null>(null);

  React.useEffect(() => {
    api<Cluster[]>("/clusters").then((c) => { setClusters(c); setClusterId((v) => v || c[0]?.id || ""); }).catch((e) => setError(e.message));
    api<Server[]>("/servers").then(setServers).catch(() => {});
    api("/search/profiles").then(setProfiles).catch(() => {});
    const saved = new URLSearchParams(window.location.search).get("result");
    if (saved) api<Results>(`/search/results/${saved}`).then(setResults).catch((e) => setError(e.message));
  }, []);

  React.useEffect(() => {
    setPods([]);
    setConfigs([]);
    setAllNamespaces([]);
    if (!clusterId) return;
    api<string[]>(`/cluster/namespaces?cluster_id=${clusterId}`).then(setAllNamespaces).catch(() => {});
    api<{ pods: Pod[]; configurations: PodConfig[] }>(`/cluster/pods?cluster_id=${clusterId}`)
      .then((d) => { setPods(d.pods); setConfigs(d.configurations); })
      .catch((e) => setError(`Could not list pods: ${e.message}`));
  }, [clusterId]);

  const workloads = React.useMemo(() => {
    const map = new Map<string, { workload: string; label: string; pods: string[]; order: number; enabled: boolean }>();
    for (const p of pods) {
      if (namespaces.length && !namespaces.includes(p.namespace)) continue;
      const c = configs.find((x) => x.workload_reference === p.workload);
      const entry = map.get(p.workload) ?? { workload: p.workload, label: c?.display_name || p.workload.split("/").pop()!, pods: [], order: c?.serial_number || 1e9, enabled: c?.enabled ?? true };
      entry.pods.push(p.name);
      map.set(p.workload, entry);
    }
    return [...map.values()].sort((a, b) => a.order - b.order || a.label.localeCompare(b.label));
  }, [pods, configs, namespaces]);

  // null means "every enabled workload", including ones that appear later.
  const selected = picked ?? workloads.filter((w) => w.enabled).map((w) => w.workload);

  const useCluster = clusterId && (picked === null || selected.some((s) => workloads.some((w) => w.workload === s)));

  function request(searchValue = value) {
    const time = range === "all" ? {} : range === "custom" ? { from: from ? new Date(from).toISOString() : null, to: to ? new Date(to).toISOString() : null } : { last_minutes: Number(range) };
    return {
      value: searchValue, mode, case_sensitive: caseSensitive,
      cluster_id: useCluster ? clusterId : null,
      workloads: picked ?? [], namespaces,
      servers: pickedServers.map((server_id) => ({ server_id })),
      time, before, after, error_detection: errors, include_previous: previous,
    };
  }

  async function search(searchValue = value) {
    setError("");
    setResults(null);
    setProgress(null);
    setBusy(true);
    try {
      setResults(await runSearch(request(searchValue), setProgress, setJobId));
    } catch (e: any) {
      setError(e.message);
    } finally {
      setBusy(false);
      setJobId("");
    }
  }

  function loadProfile(id: string) {
    const c = profiles.find((p) => p.id === id)?.config;
    if (!c) return;
    setMode(c.mode); setCaseSensitive(c.caseSensitive); setRange(c.range); setBefore(c.before); setAfter(c.after); setErrors(c.errors); setPrevious(c.previous);
    setClusterId(c.clusterId); setNamespaces(c.namespaces); setPicked(c.picked); setPickedServers(c.pickedServers);
  }

  async function saveProfile() {
    if (!profileName.trim()) return;
    const config = { mode, caseSensitive, range, before, after, errors, previous, clusterId, namespaces, picked, pickedServers };
    await api("/search/profiles", "POST", { name: profileName, config });
    setProfiles(await api("/search/profiles"));
    setProfileName("");
  }

  const toggle = (list: string[], v: string, on: boolean) => (on ? [...list, v] : list.filter((x) => x !== v));
  const nothing = !useCluster && !pickedServers.length;

  return (
    <>
      <form onSubmit={(e) => { e.preventDefault(); search(); }} className="grid gap-5 xl:grid-cols-2">
        <Card className="flex flex-col gap-4">
          <CardTitle className="mb-0">What to find</CardTitle>
          <Label>
            Transaction ID, request ID or any text
            <Textarea name="value" data-testid="search-value" placeholder={"898888377\n(one value per line)"} value={value} onChange={(e) => setValue(e.target.value)} required />
          </Label>
          <div className="grid gap-3 sm:grid-cols-2">
            <Label>Match
              <Select value={mode} onChange={(e) => setMode(e.target.value)}>
                <option value="exact">Whole ID</option>
                <option value="partial">Part of text</option>
                <option value="regex">Regular expression</option>
              </Select>
            </Label>
            <Label>Time range
              <Select value={range} onChange={(e) => setRange(e.target.value)}>
                {RANGES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
              </Select>
            </Label>
            {range === "custom" && (
              <>
                <Label>From<Input type="datetime-local" value={from} onChange={(e) => setFrom(e.target.value)} /></Label>
                <Label>To<Input type="datetime-local" value={to} onChange={(e) => setTo(e.target.value)} /></Label>
              </>
            )}
            <LinesPicker label="Lines before" value={before} onChange={setBefore} />
            <LinesPicker label="Lines after" value={after} onChange={setAfter} />
          </div>
          <div className="flex flex-wrap gap-x-5 gap-y-2">
            <CheckRow label="Detect errors" checked={errors} onChange={setErrors} />
            <CheckRow label="Match upper and lower case" checked={caseSensitive} onChange={setCaseSensitive} />
            <CheckRow label="Include previous container runs" checked={previous} onChange={setPrevious} />
          </div>
          <div className="mt-auto flex flex-wrap items-center gap-2 border-t pt-3">
            <Select className="w-44" value="" onChange={(e) => loadProfile(e.target.value)} aria-label="Load a saved search setup">
              <option value="">Saved setups…</option>
              {profiles.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
            </Select>
            <Input className="w-40" placeholder="Name this setup" value={profileName} onChange={(e) => setProfileName(e.target.value)} />
            <Button variant="outline" onClick={saveProfile}>Save</Button>
          </div>
        </Card>

        <Card className="flex flex-col gap-4">
          <CardTitle className="mb-0">Where to look</CardTitle>
          <Label>Cluster
            <Select value={clusterId} onChange={(e) => { setClusterId(e.target.value); setPicked(null); setNamespaces([]); }}>
              <option value="">No cluster (servers only)</option>
              {clusters.map((c) => <option key={c.id} value={c.id}>{c.provider.toUpperCase()} · {c.cluster_name} ({c.connection_status})</option>)}
            </Select>
          </Label>
          {clusterId && (
            <>
              <div className="flex flex-col gap-2">
                <span className="text-sm font-medium">Namespaces {namespaces.length === 0 && <span className="font-normal text-muted-foreground">(all you can access)</span>}</span>
                <div className="flex flex-wrap gap-x-4 gap-y-2">
                  {allNamespaces.map((n) => <CheckRow key={n} label={n} checked={namespaces.includes(n)} onChange={(on) => { setNamespaces(toggle(namespaces, n, on)); setPicked(null); }} />)}
                </div>
              </div>
              <div className="flex flex-col gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium">Pods ({selected.length} of {workloads.length})</span>
                  <Button size="sm" variant="ghost" onClick={() => setPicked(null)}>All enabled</Button>
                  <Button size="sm" variant="ghost" onClick={() => setPicked([])}>None</Button>
                </div>
                <div className="flex max-h-56 flex-col gap-2 overflow-auto rounded-md border p-3">
                  {workloads.map((w) => (
                    <CheckRow key={w.workload} checked={selected.includes(w.workload)} onChange={(on) => setPicked(toggle(selected, w.workload, on))}
                      label={<><span className="font-medium">{w.label}</span> <span className="text-xs text-muted-foreground">{w.pods.join(", ")}</span></>} />
                  ))}
                  {!workloads.length && <span className="text-sm text-muted-foreground">No pods listed yet.</span>}
                </div>
              </div>
            </>
          )}
          {servers.length > 0 && (
            <div className="flex flex-col gap-2">
              <span className="text-sm font-medium">Server log files</span>
              {servers.map((s) => (
                <CheckRow key={s.id} checked={pickedServers.includes(s.id)} onChange={(on) => setPickedServers(toggle(pickedServers, s.id, on))}
                  label={<><span className="font-medium">{s.name}</span> <span className="text-xs text-muted-foreground">{s.log_paths.join(", ")}</span></>} />
              ))}
            </div>
          )}
          <div className="mt-auto flex gap-2">
            <Button type="submit" className="flex-1" disabled={busy || nothing || !value.trim()} data-testid="search-button"><SearchIcon /> Search all selected</Button>
            {busy && <Button variant="outline" onClick={() => jobId && api(`/search/${jobId}/cancel`, "POST")}><Square /> Cancel</Button>}
          </div>
          {!clusters.length && !servers.length && <Notice>Nothing to search yet. Add a cloud or a server, or open Mock test to try it with sample data.</Notice>}
        </Card>
      </form>

      <Notice strong>{error}</Notice>
      {busy && (
        <Card>
          <div className="mb-2 flex justify-between gap-3 text-sm">
            <span className="min-w-0 truncate">{progress?.current || "Starting"}</span>
            <span className="shrink-0 text-muted-foreground">{progress?.done ?? 0} of {progress?.total || "?"} · {progress?.matches ?? 0} matches</span>
          </div>
          <div className="h-2 overflow-hidden rounded-full bg-muted">
            <div className="h-full bg-primary transition-all" style={{ width: `${progress?.total ? (100 * progress.done) / progress.total : 5}%` }} />
          </div>
        </Card>
      )}
      {results && <ResultsView results={results} onSearchFor={(v) => { setValue(v); search(v); }} />}
    </>
  );
}

export default function Page() {
  return <Shell title="Search"><SearchScreen /></Shell>;
}
