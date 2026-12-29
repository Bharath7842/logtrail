"use client";
import * as React from "react";
import { Shell, useUser } from "@/components/shell";
import { Badge, Button, Card, Input, Label, Notice, Table, Td, Th } from "@/components/ui";
import { api } from "@/lib/api";

function Screen() {
  const admin = useUser().role === "admin";
  const [list, setList] = React.useState<any[]>([]);
  const [keep, setKeep] = React.useState(20);
  const [message, setMessage] = React.useState("");
  const [error, setError] = React.useState("");

  const load = React.useCallback(() => {
    api<any[]>("/search/history").then(setList).catch((e) => setError(e.message));
    api<{ history_keep: number }>("/settings").then((s) => setKeep(s.history_keep)).catch(() => {});
  }, []);
  React.useEffect(load, [load]);

  async function run(work: () => Promise<string>) {
    setError(""); setMessage("");
    try {
      setMessage(await work());
      load();
    } catch (e: any) {
      setError(e.message);
    }
  }

  return (
    <>
      <Notice strong>{error}</Notice>
      <Notice>{message}</Notice>
      <Card className="flex flex-wrap items-end gap-3 p-4">
        {admin ? (
          <>
            <Label>Searches to keep for each user<Input type="number" min={1} max={1000} className="w-32" value={keep} onChange={(e) => setKeep(Number(e.target.value))} /></Label>
            <Button variant="outline" onClick={() => run(async () => { await api("/settings", "PUT", { history_keep: keep }); return `Each user now keeps their latest ${keep} searches.`; })}>Save</Button>
          </>
        ) : (
          <span className="text-sm text-muted-foreground">Your latest {keep} searches are kept.</span>
        )}
        <Button variant="ghost" className="ml-auto text-danger hover:bg-danger/5 hover:text-danger" disabled={!list.length}
          onClick={() => confirm(admin ? "Delete every user's search history?" : "Delete all your search history?") && run(async () => `${(await api("/search/history", "DELETE")).deleted} search(es) deleted.`)}>
          Clear history
        </Button>
      </Card>
      <Card className="p-2">
        <Table>
          <thead><tr><Th>When</Th><Th>Searched for</Th>{admin && <Th>By</Th>}<Th>Logs with it</Th><Th>With errors</Th><Th>Matches</Th><Th /></tr></thead>
          <tbody>
            {list.map((h) => (
              <tr key={h.id}>
                <Td className="whitespace-nowrap">{new Date(h.search_timestamp).toLocaleString()}</Td>
                <Td><span className="rounded-md bg-primary/10 px-1.5 py-0.5 font-mono text-xs break-all text-primary">{h.search_value}</span></Td>
                {admin && <Td>{h.username}</Td>}
                <Td>{h.result_summary.sources_with_matches} of {h.result_summary.sources}</Td>
                <Td>{h.result_summary.errors ? <Badge variant="danger">{h.result_summary.errors}</Badge> : <Badge variant="success">0</Badge>}</Td>
                <Td>{h.result_summary.matches}</Td>
                <Td className="text-right whitespace-nowrap">
                  <Button size="sm" variant="outline" asChild><a href={`/trace/?result=${h.id}`}>Open</a></Button>{" "}
                  <Button size="sm" variant="ghost" asChild><a href={`/api/search/export/${h.id}?format=txt`}>TXT</a></Button>
                  <Button size="sm" variant="ghost" onClick={() => run(async () => { await api(`/search/history/${h.id}`, "DELETE"); return "Deleted."; })}>Delete</Button>
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
        {!list.length && <p className="p-6 text-center text-sm text-muted-foreground">No searches yet. Run one on <a className="text-primary hover:underline" href="/trace/">Trace</a>.</p>}
      </Card>
    </>
  );
}

export default function Page() {
  return <Shell title="History"><Screen /></Shell>;
}
