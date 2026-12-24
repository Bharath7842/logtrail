"use client";
import * as React from "react";
import { Shell, useUser } from "@/components/shell";
import { Badge, Button, Card, CardTitle, CheckRow, Input, Select, Switch, Table, Td, Th, Notice } from "@/components/ui";
import { api } from "@/lib/api";
import type { Cluster } from "@/lib/types";

type Rule = { id?: string; cluster_id: string | null; search_text: string; replacement_text: string; matching_mode: string; case_sensitive: boolean; enabled: boolean };
const EMPTY: Rule = { cluster_id: null, search_text: "", replacement_text: "", matching_mode: "literal", case_sensitive: false, enabled: true };

function Screen() {
  const admin = useUser().role === "admin";
  const [rules, setRules] = React.useState<Rule[]>([]);
  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [draft, setDraft] = React.useState<Rule>(EMPTY);
  const [detection, setDetection] = React.useState<{ builtin: any[]; custom: any[] }>({ builtin: [], custom: [] });
  const [error, setError] = React.useState("");

  const reload = React.useCallback(() => {
    api<Rule[]>("/search/rules").then(setRules).catch((e) => setError(e.message));
    api("/detection/rules").then(setDetection).catch(() => {});
  }, []);
  React.useEffect(() => { reload(); api<Cluster[]>("/clusters").then(setClusters).catch(() => {}); }, [reload]);

  async function run(work: () => Promise<unknown>) {
    setError("");
    try {
      await work();
      reload();
      return true;
    } catch (e: any) {
      setError(e.message);
      return false;
    }
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    if (await run(() => (draft.id ? api(`/search/rules/${draft.id}`, "PUT", draft) : api("/search/rules", "POST", draft)))) setDraft(EMPTY);
  }

  async function addDetection(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    if (await run(() => api("/detection/rules", "POST", Object.fromEntries(new FormData(form))))) form.reset();
  }

  return (
    <>
      <Notice strong>{error}</Notice>
      <Card>
        <CardTitle>Search and replace</CardTitle>
        <p className="mb-3 text-xs text-muted-foreground">Changes only what you see. The original log text is never altered.</p>
        <form onSubmit={save} className="mb-4 flex flex-wrap items-center gap-2">
          <Input className="w-48" required placeholder="Search text" value={draft.search_text} onChange={(e) => setDraft({ ...draft, search_text: e.target.value })} />
          <Input className="w-56" placeholder="Show as" value={draft.replacement_text} onChange={(e) => setDraft({ ...draft, replacement_text: e.target.value })} />
          <Select className="w-32" value={draft.matching_mode} onChange={(e) => setDraft({ ...draft, matching_mode: e.target.value })}>
            <option value="literal">Text</option>
            <option value="regex">Regex</option>
          </Select>
          <Select className="w-48" value={draft.cluster_id ?? ""} onChange={(e) => setDraft({ ...draft, cluster_id: e.target.value || null })}>
            <option value="">All clusters and servers</option>
            {clusters.map((c) => <option key={c.id} value={c.id}>{c.cluster_name}</option>)}
          </Select>
          <CheckRow label="Match case" checked={draft.case_sensitive} onChange={(v) => setDraft({ ...draft, case_sensitive: v })} />
          <Button type="submit">{draft.id ? "Save rule" : "Add rule"}</Button>
          {draft.id && <Button variant="ghost" onClick={() => setDraft(EMPTY)}>Cancel</Button>}
        </form>
        <Table>
          <thead><tr><Th>Search text</Th><Th>Show as</Th><Th>Type</Th><Th>Applies to</Th><Th>On</Th><Th /></tr></thead>
          <tbody>
            {rules.map((r) => (
              <tr key={r.id}>
                <Td className="font-mono text-xs">{r.search_text}</Td>
                <Td>{r.replacement_text}</Td>
                <Td>{r.matching_mode === "regex" ? "Regex" : "Text"}{r.case_sensitive ? ", match case" : ""}</Td>
                <Td>{clusters.find((c) => c.id === r.cluster_id)?.cluster_name ?? "All"}</Td>
                <Td><Switch aria-label="Enabled" checked={r.enabled} onCheckedChange={(v) => run(() => api(`/search/rules/${r.id}`, "PUT", { ...r, enabled: v }))} /></Td>
                <Td className="text-right whitespace-nowrap">
                  <Button size="sm" variant="ghost" onClick={() => setDraft(r)}>Edit</Button>
                  <Button size="sm" variant="ghost" onClick={() => run(() => api(`/search/rules/${r.id}`, "DELETE"))}>Delete</Button>
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
      </Card>
      <Card>
        <CardTitle>Error detection</CardTitle>
        {admin && (
          <form onSubmit={addDetection} className="mb-4 flex flex-wrap items-center gap-2">
            <Input name="name" className="w-40" required placeholder="Rule name" />
            <Input name="pattern" className="w-64 font-mono" required placeholder="Regex, e.g. payment declined" />
            <Input name="classification" className="w-44" required placeholder="Classification" />
            <Select name="severity" className="w-32" defaultValue="high">
              {["critical", "high", "medium", "low"].map((s) => <option key={s}>{s}</option>)}
            </Select>
            <Button type="submit">Add rule</Button>
          </form>
        )}
        <Table>
          <thead><tr><Th>Rule</Th><Th>Classification</Th><Th>Severity</Th><Th /></tr></thead>
          <tbody>
            {[...detection.custom, ...detection.builtin].map((r, i) => (
              <tr key={r.id ?? i}>
                <Td>{r.name} {!r.id && <Badge variant="muted">built in</Badge>}</Td>
                <Td>{r.classification}</Td>
                <Td>{r.severity}</Td>
                <Td className="text-right">{r.id && admin && <Button size="sm" variant="ghost" onClick={() => run(() => api(`/detection/rules/${r.id}`, "DELETE"))}>Delete</Button>}</Td>
              </tr>
            ))}
          </tbody>
        </Table>
      </Card>
    </>
  );
}

export default function Page() {
  return <Shell title="Rules"><Screen /></Shell>;
}
