"use client";
import { AlertTriangle, Check, CircleDashed, Copy, Download, OctagonX, TriangleAlert, X } from "lucide-react";
import * as React from "react";
import { sourceName, type Line, type Results, type Source, type Status } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CardTitle, CheckRow, Notice, Table, Tabs, TabsContent, TabsList, TabsTrigger, Td, Th } from "./ui";

const STATUS: Record<Status, { label: string; variant: "default" | "outline" | "muted"; icon: React.ElementType; className?: string }> = {
  ERROR: { label: "Error", variant: "default", icon: OctagonX },
  WARNING: { label: "Warning", variant: "outline", icon: TriangleAlert, className: "border-2 border-primary" },
  NO_ERROR_SEEN: { label: "No error seen", variant: "outline", icon: Check },
  NOT_SEEN: { label: "Not seen", variant: "muted", icon: CircleDashed },
  INCOMPLETE: { label: "Incomplete", variant: "muted", icon: AlertTriangle },
};

export function StatusBadge({ status }: { status: Status }) {
  const s = STATUS[status];
  return (
    <Badge variant={s.variant} className={s.className}>
      <s.icon /> {s.label}
    </Badge>
  );
}

function highlight(text: string, terms: string[]) {
  if (!terms.length) return text;
  const escaped = terms.map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  const parts = text.split(new RegExp(`(${escaped.join("|")})`, "gi"));
  return parts.map((part, i) => (i % 2 ? <mark key={i} className="rounded-sm bg-primary px-0.5 text-primary-foreground">{part}</mark> : part));
}

const time = (t: string | null) => (t ? new Date(t).toLocaleTimeString(undefined, { hour12: false }) + "." + String(new Date(t).getMilliseconds()).padStart(3, "0") : "");

function copy(lines: Line[]) {
  navigator.clipboard?.writeText(lines.map((l) => `${l.timestamp ?? ""} ${l.original}`.trim()).join("\n"));
}

function SourceDetail({ source, searched, onClose }: { source: Source; searched: string[]; onClose: () => void }) {
  const [raw, setRaw] = React.useState(false);
  const box = React.useRef<HTMLDivElement>(null);
  // Open the context at the first line that has the value.
  React.useEffect(() => {
    const el = box.current;
    const first = el?.querySelector<HTMLElement>("[data-match]");
    if (el && first) el.scrollTop += first.getBoundingClientRect().top - el.getBoundingClientRect().top - el.clientHeight / 3;
  }, [source]);
  const all = source.blocks.flat();
  const matches = all.filter((l) => l.is_match);
  const errors = all.filter((l) => l.detections.some((d) => d.severity !== "low"));
  return (
    <Card>
      <div className="mb-3 flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <CardTitle className="mb-1 flex flex-wrap items-center gap-2 break-all">{sourceName(source)} <StatusBadge status={source.status} /></CardTitle>
          <dl className="grid grid-cols-1 gap-x-6 text-xs text-muted-foreground sm:grid-cols-2">
            <div className="break-all">{source.kind === "pod" ? "Pod" : "File"}: {source.pod}</div>
            {source.kind === "pod" && <div>Namespace: {source.namespace}</div>}
            {source.kind === "pod" && <div>Container: {source.container}</div>}
            <div>Node: {source.node || "-"}</div>
            <div>{source.kind === "pod" ? "Cluster" : "Server"}: {source.cluster}</div>
            <div>Lines read: {source.lines_scanned}</div>
          </dl>
        </div>
        <CheckRow label="Show original text" checked={raw} onChange={setRaw} />
        <Button variant="outline" size="sm" onClick={() => copy(matches)} disabled={!matches.length}><Copy /> Matching lines</Button>
        <Button variant="outline" size="sm" onClick={() => copy(all)} disabled={!all.length}><Copy /> All context</Button>
        <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}><X /></Button>
      </div>
      {source.warnings.map((w) => <Notice key={w}>{w}</Notice>)}
      {source.keywords.length > 0 && (
        <div className="my-3 flex flex-wrap gap-2">
          {source.keywords.map((k) => (
            <Badge key={k.keyword} variant={k.found ? "outline" : "muted"}>{k.found ? <Check /> : <CircleDashed />} {k.keyword}: {k.found ? "found" : "not seen"}</Badge>
          ))}
        </div>
      )}
      {errors.length > 0 && (
        <div className="my-3 text-sm">
          <p className="mb-1 font-medium">Detected errors</p>
          <ul className="space-y-1">
            {errors.slice(0, 8).map((l) => (
              <li key={l.line_no} className="flex flex-wrap items-baseline gap-2">
                <Badge variant={l.is_match ? "default" : "outline"}>{l.detections[0].classification} · {l.detections[0].severity}</Badge>
                <span className="text-xs text-muted-foreground">line {l.line_no}, rule {l.detections.map((d) => d.rule).join(", ")}{l.is_match ? ", mentions your value" : ", nearby only"}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
      {!source.blocks.length && <p className="text-sm text-muted-foreground">No matching lines in this log.</p>}
      <div ref={box} className="max-h-[75vh] overflow-auto rounded-md border font-mono text-xs leading-5">
        {source.blocks.map((block, i) => (
          <React.Fragment key={i}>
            {i > 0 && <div className="border-y bg-muted px-3 text-muted-foreground">⋯</div>}
            {block.map((l) => {
              const error = l.detections.some((d) => d.severity !== "low");
              return (
                <div key={l.line_no} data-match={l.is_match || undefined} className={cn("flex gap-3 border-l-4 border-transparent px-2", l.is_match && "bg-muted", error && "border-primary font-semibold")} title={l.detections.map((d) => d.classification).join(", ")}>
                  <span className="w-10 shrink-0 text-right text-muted-foreground select-none">{l.line_no}</span>
                  <span className="w-24 shrink-0 text-muted-foreground">{time(l.timestamp)}</span>
                  <span className="whitespace-pre-wrap break-all">{highlight(raw ? l.original : l.display, raw ? l.matched : [...l.matched, ...searched])}</span>
                </div>
              );
            })}
          </React.Fragment>
        ))}
      </div>
    </Card>
  );
}

export function ResultsView({ results, onSearchFor }: { results: Results; onSearchFor?: (value: string) => void }) {
  const [open, setOpen] = React.useState<number | null>(null);
  const { summary, sources, correlation } = results;

  React.useEffect(() => {
    const first = sources.findIndex((s) => s.status === "ERROR");
    setOpen(first >= 0 ? first : sources.findIndex((s) => s.match_count > 0));
  }, [results]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="flex flex-col gap-4" data-testid="results">
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        {[["Logs searched", summary.sources], ["With your value", summary.sources_with_matches], ["With errors on it", summary.errors], ["Matching lines", summary.matches]].map(([label, n]) => (
          <Card key={label as string} className="p-4">
            <div className="text-xs text-muted-foreground">{label}</div>
            <div className="text-2xl font-semibold">{n}</div>
          </Card>
        ))}
      </div>
      {results.cancelled && <Notice strong>The search was cancelled, so these results are partial.</Notice>}
      {results.warnings.map((w) => <Notice key={w}>{w}</Notice>)}
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm text-muted-foreground">Download</span>
        {["txt", "json", "csv"].map((f) => (
          <Button key={f} variant="outline" size="sm" asChild>
            <a href={`/api/search/export/${results.id}?format=${f}`}><Download /> {f.toUpperCase()}</a>
          </Button>
        ))}
      </div>
      <Tabs defaultValue="sources">
        <TabsList>
          <TabsTrigger value="sources">By pod and file</TabsTrigger>
          <TabsTrigger value="timeline">Timeline</TabsTrigger>
        </TabsList>
        <TabsContent value="sources" className="mt-3 flex flex-col gap-4">
          <Card className="p-2">
            <Table>
              <thead>
                <tr><Th>Serial</Th><Th>Pod or file</Th><Th>Namespace</Th><Th>Container</Th><Th>Matches</Th><Th>Error lines</Th><Th>Status</Th></tr>
              </thead>
              <tbody>
                {sources.map((s, i) => (
                  <tr key={i} onClick={() => setOpen(i)} className={cn("cursor-pointer hover:bg-muted", open === i && "bg-muted")}>
                    <Td>{s.serial || "-"}</Td>
                    <Td>
                      <button className="cursor-pointer text-left font-medium break-all">{sourceName(s)}</button>
                      {s.display_name && s.kind === "pod" && <div className="text-xs break-all text-muted-foreground">{s.pod}</div>}
                    </Td>
                    <Td>{s.namespace || "-"}</Td>
                    <Td>{s.container || "-"}</Td>
                    <Td>{s.match_count}</Td>
                    <Td>{s.error_count}</Td>
                    <Td><StatusBadge status={s.status} /></Td>
                  </tr>
                ))}
              </tbody>
            </Table>
          </Card>
          {open !== null && sources[open] && <SourceDetail source={sources[open]} searched={results.searched} onClose={() => setOpen(null)} />}
        </TabsContent>
        <TabsContent value="timeline" className="mt-3">
          <Card>
            <p className="mb-3 text-xs text-muted-foreground">Ordered by log time, not by pod order. A missing event is shown as not seen. It does not prove a failure.</p>
            <ol className="flex flex-col gap-2">
              {correlation.events.map((e, i) => (
                <li key={i} className="flex flex-wrap items-baseline gap-2 border-b pb-2 text-sm">
                  <span className="w-24 shrink-0 font-mono text-xs text-muted-foreground">{time(e.timestamp) || "no time"}</span>
                  <button className="cursor-pointer font-medium underline-offset-4 hover:underline" onClick={() => setOpen(e.source)}>{e.label}</button>
                  {e.classification && <Badge variant={e.classification === "Warning" ? "outline" : "default"}>{e.classification}</Badge>}
                  <span className="w-full font-mono text-xs break-all">{e.message}</span>
                </li>
              ))}
              {!correlation.events.length && <li className="text-sm text-muted-foreground">No matching events.</li>}
            </ol>
            {correlation.not_seen.length > 0 && <p className="mt-3 text-sm"><span className="font-medium">Not seen in:</span> {correlation.not_seen.join(", ")}</p>}
          </Card>
        </TabsContent>
      </Tabs>
      {correlation.related_ids.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <span className="text-muted-foreground">Related IDs on the same lines:</span>
          {correlation.related_ids.map((r) => (
            <Button key={r.name + r.value} size="sm" variant="outline" onClick={() => onSearchFor?.(r.value)} disabled={!onSearchFor}>
              {r.name}={r.value} ({r.count})
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}
