"use client";
import { Pencil, Plus, Route } from "lucide-react";
import Link from "next/link";
import * as React from "react";
import { blankProject, SetupModal, useProjects } from "@/components/projects";
import { Shell } from "@/components/shell";
import { Button, Card, CardTitle, Notice, Table, Td, Th } from "@/components/ui";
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
        <Card>
          <Table>
            <thead><tr><Th>Project</Th><Th>Cluster</Th><Th>Namespace</Th><Th>Steps</Th><Th /></tr></thead>
            <tbody>
              {projects.map((p) => (
                <tr key={p.id} data-testid="project-row">
                  <Td className="font-medium">{p.name}</Td>
                  <Td>{clusterName(p.cluster_id)}</Td>
                  <Td>{p.namespace || "All namespaces"}</Td>
                  <Td>{p.pods.length}</Td>
                  <Td className="text-right whitespace-nowrap">
                    <Button variant="outline" size="sm" onClick={() => setEditing(p)}><Pencil /> Edit setup</Button>{" "}
                    <Button variant="outline" size="sm" asChild><Link href={`/trace/?project=${p.id}`}><Route /> Trace</Link></Button>
                  </Td>
                </tr>
              ))}
            </tbody>
          </Table>
        </Card>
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
