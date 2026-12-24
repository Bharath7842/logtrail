"use client";
import { FlaskConical } from "lucide-react";
import * as React from "react";
import { ResultsView } from "@/components/results";
import { Shell, useUser } from "@/components/shell";
import { Badge, Button, Card, CardTitle, Notice } from "@/components/ui";
import { api } from "@/lib/api";
import { runSearch } from "@/lib/search";
import type { Results, Source } from "@/lib/types";

type Check = { name: string; expected: string; actual: string };

/** What the sample logs must produce for ID 898888377. */
function verify(r: Results): Check[] {
  const find = (match: (s: Source) => boolean) => r.sources.find((s) => !s.previous && match(s));
  const pod = (name: string, container?: string) => find((s) => s.kind === "pod" && s.pod.startsWith(name) && (!container || s.container === container));
  const file = (name: string) => find((s) => s.kind === "file" && s.pod.endsWith(name));
  const check = (name: string, expected: string, source?: Source): Check => ({ name, expected, actual: source?.status ?? "missing" });
  const all = JSON.stringify(r);
  return [
    check("Frontend pod saw the ID with no error", "NO_ERROR_SEEN", pod("frontend")),
    check("Backend pod has an error on the ID's line", "ERROR", pod("backend")),
    check("Payment app has a warning", "WARNING", pod("payment", "app")),
    check("Order pod did not see the ID", "NOT_SEEN", pod("order")),
    check("Server file api.log has an error", "ERROR", file("api.log")),
    check("Server file worker.log saw the ID with no error", "NO_ERROR_SEEN", file("worker.log")),
    { name: "Secrets in the logs are hidden", expected: "hidden", actual: all.includes("hunter2") || all.includes("abcdEFGH1234") ? "visible" : "hidden" },
    { name: "Timeline is in time order", expected: "ordered", actual: r.correlation.events.every((e, i, a) => !i || (a[i - 1].timestamp ?? "") <= (e.timestamp ?? "~")) ? "ordered" : "out of order" },
  ];
}

function Screen() {
  const admin = useUser().role === "admin";
  const [step, setStep] = React.useState("");
  const [error, setError] = React.useState("");
  const [checks, setChecks] = React.useState<Check[]>([]);
  const [results, setResults] = React.useState<Results | null>(null);

  async function run() {
    setError(""); setChecks([]); setResults(null);
    try {
      setStep("Loading sample pods, server files and rules…");
      const { cluster_id } = await api<{ cluster_id: string }>("/mock/load", "POST");
      const server = (await api<any[]>("/servers")).find((s) => s.name === "Mock server");
      setStep("Searching for 898888377…");
      const r = await runSearch({ value: "898888377", mode: "exact", cluster_id, servers: [{ server_id: server.id }], time: { last_minutes: 60 }, before: 30, after: 30, error_detection: true, include_previous: true }, () => {});
      setResults(r);
      setChecks(verify(r));
    } catch (e: any) {
      setError(e.message);
    }
    setStep("");
  }

  const passed = checks.filter((c) => c.actual === c.expected).length;
  return (
    <>
      <Card>
        <p className="mb-3 max-w-2xl text-sm">Runs a real search against a built-in mock cluster and mock server, then checks the answers. It needs no cloud account. The mock data stays, so you can try the other screens with it.</p>
        {admin ? <Button onClick={run} disabled={!!step} data-testid="run-mock"><FlaskConical /> Run mock test</Button> : <Notice>Only an admin can load mock data.</Notice>}
        {step && <p className="mt-3 text-sm text-muted-foreground">{step}</p>}
      </Card>
      <Notice strong>{error}</Notice>
      {checks.length > 0 && (
        <Card>
          <CardTitle data-testid="mock-summary">{passed} of {checks.length} checks passed</CardTitle>
          <ul className="space-y-2 text-sm">
            {checks.map((c) => (
              <li key={c.name} className="flex flex-wrap items-center gap-2">
                <Badge variant={c.actual === c.expected ? "outline" : "default"}>{c.actual === c.expected ? "Pass" : "Fail"}</Badge>
                {c.name}
                <span className="text-xs text-muted-foreground">expected {c.expected}, got {c.actual}</span>
              </li>
            ))}
          </ul>
        </Card>
      )}
      {results && <ResultsView results={results} />}
    </>
  );
}

export default function Page() {
  return <Shell title="Mock test"><Screen /></Shell>;
}
