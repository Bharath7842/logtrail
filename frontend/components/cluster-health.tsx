"use client";
import * as React from "react";
import type { Cluster, ClusterHealth as Health, Level, PodCounts } from "@/lib/types";
import { cn } from "@/lib/utils";
import { HealthDialog, LEVELS, Missing, Ring, size, Tile } from "./server-health";
import { Badge, Button, Table, Tabs, TabsList, TabsTrigger, Td, Th } from "./ui";

/** Makes the read-only role, or adds what Health needs to one made by an earlier version. */
export const ROLE = `kubectl apply -f - <<'YAML'
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata:
  name: logtrail-read
rules:
  - apiGroups: [""]
    resources: ["pods", "pods/log", "namespaces", "nodes", "events"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["apps"]
    resources: ["deployments", "statefulsets", "daemonsets"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["batch"]
    resources: ["jobs", "cronjobs"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["metrics.k8s.io"]
    resources: ["pods", "nodes"]
    verbs: ["get", "list"]
YAML`;

const cores = (n: number) => (n >= 10 || Number.isInteger(n) ? n.toFixed(0) : n >= 0.1 ? n.toFixed(1) : n.toFixed(3));
const time = (at: string) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

function Section({ title, extra, children }: { title: string; extra?: React.ReactNode; children: React.ReactNode }) {
  return <section className="min-w-0"><div className="mb-2 flex min-h-9 items-center justify-between gap-2"><h3 className="text-sm font-semibold">{title}</h3>{extra}</div>{children}</section>;
}
const Quiet = ({ children }: { children: React.ReactNode }) => <p className="text-sm text-muted-foreground">{children}</p>;

function Tiles({ h }: { h: Health }) {
  // Finished pods are done, so they don't count as pods that should be running.
  const due = h.pods.total - h.pods.completed;
  const worst = (about: string): Level => h.problems.find((p) => p.about === about)?.level ?? "ok";
  const ready = h.nodes?.filter((n) => n.ready).length;
  return (
    <div className="grid grid-cols-2 rounded-xl border sm:grid-cols-4">
      <Tile label="Pods running" level={worst("pod")} detail={`${h.pods.running} of ${due}`}>{due ? <Ring percent={(h.pods.running / due) * 100} level={worst("pod")} /> : <span className="text-sm text-muted-foreground">No pods</span>}</Tile>
      <Tile label="Nodes ready" level={worst("node")} detail={h.nodes ? `of ${h.nodes.length}` : ""}>{h.nodes ? <p className="text-4xl font-semibold tracking-tight">{ready}</p> : <Missing />}</Tile>
      <Tile label={h.cpu && !h.cpu.live ? "CPU reserved" : "CPU used"} level={h.cpu?.level ?? "ok"} detail={h.cpu ? `${cores(h.cpu.amount)} of ${cores(h.cpu.total)} cores` : ""}>{h.cpu ? <Ring percent={h.cpu.percent} level={h.cpu.level} /> : <Missing />}</Tile>
      <Tile label={h.memory && !h.memory.live ? "Memory reserved" : "Memory used"} level={h.memory?.level ?? "ok"} detail={h.memory ? `${size(h.memory.amount)} of ${size(h.memory.total)}` : ""}>{h.memory ? <Ring percent={h.memory.percent} level={h.memory.level} /> : <Missing />}</Tile>
    </div>
  );
}

const STATES: [keyof PodCounts, string, string?][] = [
  ["running", "Running"], ["not_ready", "Not ready", "text-warning"], ["pending", "Pending", "text-warning"], ["failed", "Failed", "text-danger"], ["completed", "Completed"], ["stopping", "Stopping"], ["total", "Total"],
];

function Namespaces({ h }: { h: Health }) {
  const cells = (c: PodCounts) => STATES.map(([key, , ink]) => <Td key={key} className={cn("text-right tabular-nums", c[key] ? ink && `font-semibold ${ink}` : "text-muted-foreground/50")}>{c[key]}</Td>);
  return (
    <Section title="Pods by namespace">
      <Table>
        <thead><tr><Th>Namespace</Th>{STATES.map(([key, label]) => <Th key={key} className="text-right">{label}</Th>)}</tr></thead>
        <tbody>
          {h.namespaces.map((n) => <tr key={n.name} data-testid="health-namespace"><Td className="break-all">{n.name}</Td>{cells(n.pods)}</tr>)}
          {h.namespaces.length > 1 && <tr className="font-medium"><Td>All</Td>{cells(h.pods)}</tr>}
        </tbody>
      </Table>
      <p className="mt-2 text-xs text-muted-foreground">Failed also counts pods that keep crashing or can&apos;t start.</p>
    </Section>
  );
}

function Nodes({ nodes }: { nodes: NonNullable<Health["nodes"]> }) {
  const room = (r: { total: number; used: number | null; reserved: number | null }, say: (n: number) => string) => {
    const part = (n: number | null) => (n === null || !r.total ? "unknown" : `${Math.round((n / r.total) * 100)}%`);
    return <Td className="whitespace-nowrap tabular-nums">{r.used === null ? "Use unknown" : `${part(r.used)} used`}<div className="text-xs text-muted-foreground">{part(r.reserved)} reserved of {say(r.total)}</div></Td>;
  };
  return (
    <Section title="Nodes">
      <Table>
        <thead><tr><Th>Node</Th><Th>Status</Th><Th>CPU</Th><Th>Memory</Th><Th>Pods</Th></tr></thead>
        <tbody>
          {nodes.map((n) => (
            <tr key={n.name}>
              <Td className="break-all">{n.name}<div className="text-xs text-muted-foreground">{n.version}</div></Td>
              <Td><Badge variant={LEVELS[n.level].badge}>{n.ready ? (n.cordoned ? "Cordoned" : "Ready") : "Not ready"}</Badge></Td>
              {room(n.cpu, (c) => `${cores(c)} cores`)}{room(n.memory, size)}
              <Td className="whitespace-nowrap tabular-nums">{n.pods ?? "unknown"}{n.max_pods > 0 && <span className="text-muted-foreground"> of {n.max_pods}</span>}</Td>
            </tr>
          ))}
        </tbody>
      </Table>
    </Section>
  );
}

function Workloads({ h }: { h: Health }) {
  return (
    <Section title="Workloads without a problem">
      <ul className="text-sm">
        {h.workloads.filter((w) => w.total > 0).map((w) => <li key={w.kind} className="flex justify-between border-b py-1.5 last:border-0"><span>{w.kind}s{w.off > 0 && <span className="text-xs text-muted-foreground"> ({w.off} {w.kind === "CronJob" ? "suspended" : "scaled to 0"})</span>}</span><span className={cn("tabular-nums", w.ok < w.total && "font-semibold text-warning")}>{w.ok} of {w.total}</span></li>)}
      </ul>
      {!h.workloads.length && <Quiet>Not available.</Quiet>}
    </Section>
  );
}

function Busiest({ h }: { h: Health }) {
  const [by, setBy] = React.useState<"cpu_cores" | "memory_kb">("cpu_cores");
  const rows = [...(h.busiest ?? [])].sort((a, b) => b[by] - a[by]).slice(0, 6);
  return (
    <Section title="Busiest pods" extra={h.busiest && <Tabs value={by} onValueChange={(v) => setBy(v as typeof by)}><TabsList aria-label="Sort pods by"><TabsTrigger value="cpu_cores">CPU</TabsTrigger><TabsTrigger value="memory_kb">Memory</TabsTrigger></TabsList></Tabs>}>
      {h.busiest ? (
        <table className="w-full table-fixed text-sm">
          <thead className="sr-only"><tr><th>Pod</th><th>CPU cores</th><th>Memory</th></tr></thead>
          <tbody>
            {rows.map((p) => (
              <tr key={`${p.namespace}/${p.name}`} className="border-b last:border-0">
                <td className="truncate py-1.5 pr-2" title={`${p.namespace}/${p.name}`}>{p.name}</td>
                <td className={cn("w-24 py-1.5 text-right tabular-nums", by !== "cpu_cores" && "text-muted-foreground")}>{cores(p.cpu_cores)} cores</td>
                <td className={cn("w-20 py-1.5 text-right tabular-nums", by !== "memory_kb" && "text-muted-foreground")}>{size(p.memory_kb)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : <Quiet>Not available.</Quiet>}
    </Section>
  );
}

function Restarts({ h }: { h: Health }) {
  return (
    <Section title="Restarts in the last day">
      <ul className="flex flex-col gap-2 text-sm">
        {h.restarts.map((r) => <li key={`${r.namespace}/${r.pod}`} className="[overflow-wrap:anywhere]">{r.namespace}/{r.pod}<div className="text-xs text-muted-foreground">{r.container}: {r.reason}, last at {time(r.at)}, {r.restarts} in all</div></li>)}
      </ul>
      {!h.restarts.length && <Quiet>None.</Quiet>}
    </Section>
  );
}

function Warnings({ h }: { h: Health }) {
  return (
    <Section title="Warnings in the last hour">
      <ul className="flex flex-col gap-2 text-sm">
        {h.warnings?.map((w) => <li key={`${w.about} ${w.reason}`} className="[overflow-wrap:anywhere]"><span className="font-medium">{w.reason}</span> {w.about}<div className="text-xs text-muted-foreground">{w.message} ({w.count === 1 ? "once" : `${w.count} times`}, last at {time(w.at)})</div></li>)}
      </ul>
      {!h.warnings?.length && <Quiet>{h.warnings ? "None." : "Not available."}</Quiet>}
    </Section>
  );
}

function Advice({ h }: { h: Health }) {
  const lists = [["without a memory limit", "One of them can use up a node's memory.", h.no_memory_limit], ["without a health probe", "Kubernetes can't tell when they hang.", h.no_probe]] as const;
  if (lists.every(([, , l]) => !l.length)) return null;
  return (
    <Section title="Worth improving">
      {lists.map(([what, why, list]) => list.length > 0 && (
        <details key={what} className="mb-2 text-sm">
          <summary className="cursor-pointer">{list.length} workload{list.length === 1 ? "" : "s"} {what}. <span className="text-muted-foreground">{why}</span></summary>
          <ul className="mt-1 ml-4 text-xs text-muted-foreground [overflow-wrap:anywhere]">{list.map((w) => <li key={w}>{w}</li>)}</ul>
        </details>
      ))}
    </Section>
  );
}

function NotRead({ h }: { h: Health }) {
  if (!h.not_read.length) return null;
  return (
    <div className="rounded-xl border border-dashed px-4 py-3 text-sm" data-testid="health-not-read">
      <p className="font-medium">Not checked</p>
      <ul className="mt-1 text-muted-foreground">{h.not_read.map((n) => <li key={n.what} className="[overflow-wrap:anywhere]">{n.what}: {n.why}</li>)}</ul>
      {h.not_read.some((n) => n.permission) && (
        <details className="mt-2 text-xs">
          <summary className="cursor-pointer font-medium">How to allow these</summary>
          <p className="mt-2">Run this once with kubectl, signed in to the cluster as an admin, then press Refresh. It adds read-only permissions to the role <code>logtrail-read</code>, and the token stays the same. If your account uses another role, add these rules to that one.</p>
          <pre className="mt-2 overflow-x-auto rounded bg-muted p-2 font-mono text-[11px] leading-4">{ROLE}</pre>
          <Button size="sm" variant="outline" className="mt-2" onClick={() => navigator.clipboard?.writeText(ROLE)}>Copy commands</Button>
        </details>
      )}
    </div>
  );
}

export function ClusterHealth({ cluster, onClose }: { cluster: Cluster; onClose: () => void }) {
  return (
    <HealthDialog<Health> name={cluster.cluster_name} path={`/clusters/${cluster.id}/health`} reading="Reading pods, nodes and workloads…" onClose={onClose}
      facts={(h) => [h.version && `Kubernetes ${h.version}`]}
      what="cluster" example="what should I fix first?" sent="the names of pods, nodes and workloads, and warning messages">
      {(h) => (
        <>
          {h.more_problems > 0 && <Quiet>{h.more_problems} more problems are not listed.</Quiet>}
          <Tiles h={h} />
          <NotRead h={h} />
          <Namespaces h={h} />
          {h.nodes && <Nodes nodes={h.nodes} />}
          <div className="grid gap-x-10 gap-y-6 sm:grid-cols-2"><Workloads h={h} /><Busiest h={h} /><Restarts h={h} /><Warnings h={h} /></div>
          <Advice h={h} />
        </>
      )}
    </HealthDialog>
  );
}
