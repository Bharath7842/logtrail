"use client";
import * as React from "react";
import { Shell } from "@/components/shell";
import { Button, Card, Notice, Table, Td, Th } from "@/components/ui";
import { api } from "@/lib/api";

function Screen() {
  const [list, setList] = React.useState<any[]>([]);
  const [error, setError] = React.useState("");
  React.useEffect(() => { api<any[]>("/search/history").then(setList).catch((e) => setError(e.message)); }, []);
  return (
    <>
      <Notice strong>{error}</Notice>
      <Card className="p-2">
        <Table>
          <thead><tr><Th>When</Th><Th>Searched for</Th><Th>By</Th><Th>Logs with it</Th><Th>With errors</Th><Th>Matches</Th><Th /></tr></thead>
          <tbody>
            {list.map((h) => (
              <tr key={h.id}>
                <Td className="whitespace-nowrap">{new Date(h.search_timestamp).toLocaleString()}</Td>
                <Td className="font-mono text-xs break-all">{h.search_value}</Td>
                <Td>{h.username}</Td>
                <Td>{h.result_summary.sources_with_matches} of {h.result_summary.sources}</Td>
                <Td>{h.result_summary.errors}</Td>
                <Td>{h.result_summary.matches}</Td>
                <Td className="text-right whitespace-nowrap">
                  <Button size="sm" variant="outline" asChild><a href={`/search/?result=${h.id}`}>Open</a></Button>{" "}
                  <Button size="sm" variant="ghost" asChild><a href={`/api/search/export/${h.id}?format=txt`}>TXT</a></Button>
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
        {!list.length && <p className="p-3 text-sm text-muted-foreground">No searches yet.</p>}
      </Card>
    </>
  );
}

export default function Page() {
  return <Shell title="History"><Screen /></Shell>;
}
