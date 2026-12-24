"use client";
import { ArrowDown, ArrowUp, Download, Plus, Upload, X } from "lucide-react";
import * as React from "react";
import { Shell, useUser } from "@/components/shell";
import { Button, Card, CardTitle, CheckRow, Input, Label, Notice, Table, Td, Textarea, Th } from "@/components/ui";
import { api } from "@/lib/api";
import type { Flow, SavedFlow } from "@/lib/types";

const EMPTY: Flow = { name: "New flow", burst_seconds: 2, hops: [{ code: "1", name: "First service", service: "gateway" }], outcomes: [], rules: [] };
type Hop = Flow["hops"][number];

function Editor({ id, initial, onSaved, onClose }: { id: string | null; initial: Flow; onSaved: () => void; onClose: () => void }) {
  const [flow, setFlow] = React.useState(initial);
  const [json, setJson] = React.useState<string | null>(null);
  const [error, setError] = React.useState("");
  const hop = (i: number, patch: Partial<Hop>) => setFlow({ ...flow, hops: flow.hops.map((h, j) => (i === j ? { ...h, ...patch } : h)) });
  const move = (i: number, by: number) => {
    const hops = [...flow.hops];
    [hops[i], hops[i + by]] = [hops[i + by], hops[i]];
    setFlow({ ...flow, hops });
  };

  async function save() {
    setError("");
    try {
      const body = json === null ? flow : JSON.parse(json);
      await api(id ? `/flows/${id}` : "/flows", id ? "PUT" : "POST", body);
      onSaved();
    } catch (e: any) {
      setError(e.message);
    }
  }

  function toggleJson() {
    setError("");
    if (json === null) return setJson(JSON.stringify(flow, null, 2));
    try {
      setFlow({ ...EMPTY, ...JSON.parse(json) });
      setJson(null);
    } catch (e: any) {
      setError(e.message);
    }
  }

  return (
    <Card>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <CardTitle className="mb-0 flex-1">{id ? "Edit flow" : "New flow"}</CardTitle>
        <Button variant="outline" size="sm" onClick={toggleJson}>{json === null ? "Edit as JSON" : "Back to the table"}</Button>
        <Button size="sm" onClick={save}>Save</Button>
        <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}><X /></Button>
      </div>
      <Notice strong>{error}</Notice>
      {json !== null ? (
        <Textarea className="h-[60vh] font-mono text-xs" spellCheck={false} value={json} onChange={(e) => setJson(e.target.value)} />
      ) : (
        <div className="flex flex-col gap-4">
          <div className="grid gap-3 sm:grid-cols-2">
            <Label>Name<Input value={flow.name} onChange={(e) => setFlow({ ...flow, name: e.target.value })} /></Label>
            <Label>Description<Input value={flow.description ?? ""} onChange={(e) => setFlow({ ...flow, description: e.target.value })} /></Label>
          </div>
          <p className="text-xs text-muted-foreground">Hops run top to bottom. Pod pattern and message pattern are regular expressions; a plain word works too.</p>
          <Table>
            <thead><tr><Th>Hop</Th><Th>Name</Th><Th>Pod or file pattern</Th><Th>Message pattern</Th><Th>Optional</Th><Th /></tr></thead>
            <tbody>
              {flow.hops.map((h, i) => (
                <tr key={i}>
                  <Td><Input aria-label="Hop code" className="w-16" value={h.code} onChange={(e) => hop(i, { code: e.target.value })} /></Td>
                  <Td><Input aria-label="Hop name" className="min-w-48" value={h.name} onChange={(e) => hop(i, { name: e.target.value })} /></Td>
                  <Td><Input aria-label="Pod pattern" className="min-w-56 font-mono text-xs" value={h.service} onChange={(e) => hop(i, { service: e.target.value })} /></Td>
                  <Td><Input aria-label="Message pattern" className="min-w-48 font-mono text-xs" value={h.message ?? ""} onChange={(e) => hop(i, { message: e.target.value || undefined })} /></Td>
                  <Td><CheckRow label="" checked={!!h.optional} onChange={(v) => hop(i, { optional: v })} /></Td>
                  <Td className="whitespace-nowrap">
                    <Button variant="ghost" size="icon" aria-label="Move up" disabled={i === 0} onClick={() => move(i, -1)}><ArrowUp /></Button>
                    <Button variant="ghost" size="icon" aria-label="Move down" disabled={i === flow.hops.length - 1} onClick={() => move(i, 1)}><ArrowDown /></Button>
                    <Button variant="ghost" size="icon" aria-label="Remove hop" onClick={() => setFlow({ ...flow, hops: flow.hops.filter((_, j) => j !== i) })}><X /></Button>
                  </Td>
                </tr>
              ))}
            </tbody>
          </Table>
          <Button variant="outline" size="sm" className="self-start" onClick={() => setFlow({ ...flow, hops: [...flow.hops, { code: String(flow.hops.length + 1), name: "", service: "" }] })}><Plus /> Add hop</Button>
          <p className="text-xs text-muted-foreground">Outcome labels ({flow.outcomes.length}), status rules ({flow.rules.length}) and hops matched by time are edited under Edit as JSON.</p>
        </div>
      )}
    </Card>
  );
}

function Screen() {
  const admin = useUser().role === "admin";
  const [flows, setFlows] = React.useState<SavedFlow[]>([]);
  const [editing, setEditing] = React.useState<{ id: string | null; flow: Flow; key: number } | null>(null);
  const [message, setMessage] = React.useState("");
  const [error, setError] = React.useState("");
  const reload = React.useCallback(() => { api<SavedFlow[]>("/flows").then(setFlows).catch((e) => setError(e.message)); }, []);
  React.useEffect(reload, [reload]);

  async function importFiles(files: FileList | null) {
    setError(""); setMessage("");
    const done: string[] = [];
    for (const file of Array.from(files ?? [])) {
      try {
        const flow = JSON.parse(await file.text()) as Flow;
        const existing = flows.find((f) => f.flow.name === flow.name);
        await api(existing ? `/flows/${existing.id}` : "/flows", existing ? "PUT" : "POST", flow);
        done.push(flow.name);
      } catch (e: any) {
        setError(`${file.name}: ${e.message}`);
      }
    }
    if (done.length) setMessage(`Imported ${done.join(", ")}.`);
    reload();
  }

  function download(flow: Flow) {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([JSON.stringify(flow, null, 2)], { type: "application/json" }));
    a.download = `${flow.name.replace(/[^A-Za-z0-9]+/g, "-").toLowerCase()}.json`;
    a.click();
    URL.revokeObjectURL(a.href);
  }

  return (
    <>
      <Notice strong>{error}</Notice>
      <Notice>{message}</Notice>
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => setEditing({ id: null, flow: EMPTY, key: Date.now() })}><Plus /> New flow</Button>
        <Button variant="outline" asChild>
          <label><Upload /> Import JSON<input type="file" accept=".json,application/json" multiple className="sr-only" data-testid="import" onChange={(e) => { importFiles(e.target.files); e.target.value = ""; }} /></label>
        </Button>
      </div>
      <Card className="p-2">
        <Table>
          <thead><tr><Th>Flow</Th><Th>Hops</Th><Th>About</Th><Th /></tr></thead>
          <tbody>
            {flows.map(({ id, flow }) => (
              <tr key={id}>
                <Td className="font-medium">{flow.name}</Td>
                <Td>{flow.hops.length}</Td>
                <Td className="text-xs text-muted-foreground">{flow.description}</Td>
                <Td className="whitespace-nowrap">
                  <div className="flex justify-end">
                  <Button size="sm" variant="ghost" onClick={() => setEditing({ id, flow, key: Date.now() })}>Edit</Button>
                  <Button size="sm" variant="ghost" onClick={() => download(flow)}><Download /> Export</Button>
                  {admin && <Button size="sm" variant="ghost" onClick={async () => { if (confirm(`Delete ${flow.name}?`)) { await api(`/flows/${id}`, "DELETE"); reload(); } }}>Delete</Button>}
                  </div>
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
        {!flows.length && <p className="p-3 text-sm text-muted-foreground">No flows yet. Trace an ID and press Save as flow, or import a JSON file.</p>}
      </Card>
      {editing && <Editor key={editing.key} id={editing.id} initial={editing.flow} onClose={() => setEditing(null)} onSaved={() => { setEditing(null); setMessage("Flow saved."); reload(); }} />}
    </>
  );
}

export default function Page() {
  return <Shell title="Flows"><Screen /></Shell>;
}
