"use client";
import { ChevronRight, Pencil, Plus, Route } from "lucide-react";
import Link from "next/link";
import * as React from "react";
import { blankProject, SetupModal, useProjects } from "@/components/projects";
import { Shell } from "@/components/shell";
import { Badge, Button, Card, CardTitle, Notice } from "@/components/ui";
import type { Project } from "@/lib/types";

function Screen() {
  const { clusters, projects, error, load } = useProjects();
  const [editing, setEditing] = React.useState<Project | null>(null);
  React.useEffect(() => {
    if (new URLSearchParams(window.location.search).get("new") && projects !== null) {
      setEditing(blankProject(clusters));
      window.history.replaceState(null, "", "/projects/");
    }
  }, [projects, clusters]);
  const clusterName = (id: string) => clusters.find((c) => c.id === id)?.cluster_name ?? "-";

  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={() => setEditing(blankProject(clusters))}><Plus /> New project</Button>
      </div>
      <Notice strong>{error}</Notice>
      {projects && !projects.length && (
        <Card>
          <CardTitle>Start here</CardTitle>
          <ol className="list-decimal space-y-1 pl-5 text-sm">
            <li>Add your cluster on the <Link className="underline" href="/connections/">Clusters</Link> page (endpoint, CA certificate and token).</li>
            <li>Press <b>New project</b>, pick the cluster and namespace, and press <b>Get pods</b>.</li>
            <li>Keep the pods you need, put them in order and write a script for each step.</li>
            <li>Save, then trace any ID on the <b>Trace</b> page.</li>
          </ol>
        </Card>
      )}
      {!!projects?.length && (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
          {projects.map((p) => (
            <Card key={p.id} data-testid="project-row" className="group flex flex-col gap-3 transition-all hover:-translate-y-0.5 hover:border-primary/30 hover:shadow-lg hover:shadow-primary/10">
              <div className="flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-indigo-500 to-fuchsia-500 text-base font-semibold text-white uppercase shadow-md shadow-primary/30">{p.name.slice(0, 1)}</span>
                <div className="min-w-0 flex-1">
                  <div className="truncate font-semibold" title={p.name}>{p.name}</div>
                  <div className="truncate text-xs text-muted-foreground">{clusterName(p.cluster_id)} · {p.namespace || "All namespaces"}</div>
                </div>
                <Badge variant="default">{p.pods.length} steps</Badge>
              </div>
              <div className="flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
                {p.pods.slice(0, 5).map((s, i) => (
                  <React.Fragment key={i}>
                    {i > 0 && <ChevronRight className="size-3" />}
                    <span className="rounded-full border bg-muted/60 px-2 py-0.5">{s.name || s.workload.split("/").pop()}</span>
                  </React.Fragment>
                ))}
                {p.pods.length > 5 && <span>+{p.pods.length - 5} more</span>}
              </div>
              <div className="mt-auto flex gap-2 pt-1">
                <Button size="sm" asChild className="flex-1"><Link href={`/trace/?project=${p.id}`}><Route /> Trace</Link></Button>
                <Button size="sm" variant="outline" onClick={() => setEditing(p)}><Pencil /> Edit setup</Button>
              </div>
            </Card>
          ))}
          <button onClick={() => setEditing(blankProject(clusters))}
            className="flex min-h-40 cursor-pointer flex-col items-center justify-center gap-2 rounded-2xl border-2 border-dashed text-sm font-medium text-muted-foreground transition-colors hover:border-primary/50 hover:bg-primary/5 hover:text-primary">
            <Plus className="size-5" /> New project
          </button>
        </div>
      )}
      {editing && (
        <SetupModal project={editing} clusters={clusters} onClose={() => setEditing(null)}
          onSaved={(id) => { setEditing(null); load(id); }}
          onDeleted={() => { setEditing(null); load(); }} />
      )}
    </>
  );
}

export default function Page() {
  return <Shell title="Projects"><Screen /></Shell>;
}
