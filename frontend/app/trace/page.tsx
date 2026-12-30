"use client";
import { Plus } from "lucide-react";
import Link from "next/link";
import * as React from "react";
import { SearchBox, SetupModal, useProjects } from "@/components/projects";
import { Shell } from "@/components/shell";
import { ResultsView } from "@/components/results";
import { Button, Card, CardTitle, Notice } from "@/components/ui";
import { api } from "@/lib/api";
import type { Results } from "@/lib/types";

function Screen() {
  const { clusters, projects, chosen, setChosen, error, load } = useProjects();
  const [editing, setEditing] = React.useState(false);
  const [saved, setSaved] = React.useState<Results | null>(null);
  const [savedError, setSavedError] = React.useState("");
  React.useEffect(() => {
    const id = new URLSearchParams(window.location.search).get("result");
    if (id) api<Results>(`/search/results/${id}`).then(setSaved).catch((e) => setSavedError(e.message));
  }, []);
  const project = projects?.find((p) => p.id === chosen);
  return (
    <>
      <Notice strong>{error || savedError}</Notice>
      {projects && !projects.length && (
        <Card data-testid="no-projects">
          <CardTitle>Create a project to start tracing</CardTitle>
          <p className="mb-3 text-sm text-muted-foreground">A project names the pods or server log files a request goes through, in order, with a script for each step. Set it up once, then trace any ID here.</p>
          <Button asChild><Link href="/projects/?new=1"><Plus /> New project</Link></Button>
        </Card>
      )}
      {!!projects?.length && <SearchBox projects={projects} chosen={chosen} choose={setChosen} onEdit={() => setEditing(true)} saved={saved} onStepsSaved={() => load()} />}
      {projects && !projects.length && saved && <Card><ResultsView results={saved} /></Card>}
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
