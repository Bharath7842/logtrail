"use client";
import { Plus } from "lucide-react";
import Link from "next/link";
import * as React from "react";
import { SearchBox, SetupModal, useProjects } from "@/components/projects";
import { Shell } from "@/components/shell";
import { Button, Card, CardTitle, Notice } from "@/components/ui";

function Screen() {
  const { clusters, projects, chosen, setChosen, error, load } = useProjects();
  const [editing, setEditing] = React.useState(false);
  const project = projects?.find((p) => p.id === chosen);
  return (
    <>
      <Notice strong>{error}</Notice>
      {projects && !projects.length && (
        <Card data-testid="no-projects">
          <CardTitle>Create a project to start tracing</CardTitle>
          <p className="mb-3 text-sm text-muted-foreground">A project names the cluster, the namespace, the pods in order and a script for each step. Set it up once, then trace any ID here.</p>
          <Button asChild><Link href="/projects/?new=1"><Plus /> New project</Link></Button>
        </Card>
      )}
      {!!projects?.length && <SearchBox projects={projects} chosen={chosen} choose={setChosen} onEdit={() => setEditing(true)} />}
      {editing && project && (
        <SetupModal project={project} clusters={clusters} onClose={() => setEditing(false)}
          onSaved={(id) => { setEditing(false); load(id); }}
          onDeleted={() => { setEditing(false); load(); }} />
      )}
    </>
  );
}

export default function Page() {
  return <Shell title="Trace"><Screen /></Shell>;
}
