"use client";
import { AlertTriangle, Check, ChevronRight, CircleDashed, Copy, Download, OctagonX, TriangleAlert, X } from "lucide-react";
import * as React from "react";
import { sourceName, type Line, type Results, type Source, type Status } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Badge, type BadgeVariant, Button, Card, CardTitle, CheckRow, Notice, Table, Tabs, TabsContent, TabsList, TabsTrigger, Td, Th } from "./ui";

const STATUS: Record<Status, { label: string; variant: BadgeVariant; icon: React.ElementType; className?: string }> = {
  ERROR: { label: "Error", variant: "danger", icon: OctagonX },
  WARNING: { label: "Warning", variant: "warning", icon: TriangleAlert },
  NO_ERROR_SEEN: { label: "No error seen", variant: "success", icon: Check },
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
  return parts.map((part, i) => (i % 2 ? <mark key={i} className="rounded-sm bg-amber-200 px-0.5 text-foreground">{part}</mark> : part));
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/** "29 Dec 17:36:02" in UTC, the zone of every time on this page. */
export function when(t: string | null): string {
  const d = t ? new Date(t) : null;
  return d && !Number.isNaN(d.getTime()) ? `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} ${d.toISOString().slice(11, 19)}` : "";
}
const time = (t: string | null) => (t ? new Date(t).toISOString().slice(11, 23) : "");

const LEVEL: Record<string, BadgeVariant> = { ERROR: "danger", FATAL: "danger", WARN: "warning", WARNING: "warning" };

/** One log line: its level, the searched text marked, and a long line (like XML) folded to three rows. */
export function LogLine({ text, terms, timestamp }: { text: string; terms: string[]; timestamp?: string | null }) {
  const [full, setFull] = React.useState(false);
  const level = /\b(ERROR|FATAL|WARN(?:ING)?|INFO|DEBUG|TRACE)\b/.exec(text.slice(0, 80))?.[1];
  const long = text.length > 320;
  return (
    <div className="grid grid-cols-[7.5rem_3.75rem_minmax(0,1fr)] items-start gap-2 border-b px-2 py-1.5 text-xs last:border-b-0">
      <span className="font-mono whitespace-nowrap text-muted-foreground">{when(timestamp ?? null) || "no time"}</span>
      <span>{level && <Badge variant={LEVEL[level] ?? "muted"} className="text-[10px]">{level}</Badge>}</span>
      <div className="min-w-0">
        <div className={cn("font-mono leading-5 [overflow-wrap:anywhere] whitespace-pre-wrap", long && !full && "line-clamp-3")}>{highlight(text, terms)}</div>
        {long && <button type="button" className="cursor-pointer text-muted-foreground underline-offset-4 hover:underline" onClick={() => setFull(!full)}>{full ? "Show less" : "Show all"}</button>}
      </div>
    </div>
  );
}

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
                <Badge variant={l.is_match ? "danger" : "warning"}>{l.detections[0].classification} · {l.detections[0].severity}</Badge>
                <span className="text-xs text-muted-foreground">line {l.line_no}, rule {l.detections.map((d) => d.rule).join(", ")}{l.is_match ? ", mentions your value" : ", nearby only"}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
      {!source.blocks.length && <p className="text-sm text-muted-foreground">No matching lines in this log.</p>}
      <div ref={box} className="max-h-[55vh] overflow-auto rounded-md border font-mono text-xs leading-5">
        {source.blocks.map((block, i) => (
          <React.Fragment key={i}>
            {i > 0 && <div className="border-y bg-muted px-3 text-muted-foreground">⋯</div>}
            {block.map((l) => {
              const error = l.detections.some((d) => d.severity !== "low");
              return (
                <div key={l.line_no} data-match={l.is_match || undefined} className={cn("flex gap-3 border-l-4 border-transparent px-2", l.is_match && "bg-muted", error && "border-danger bg-danger/5 font-semibold")} title={l.detections.map((d) => d.classification).join(", ")}>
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
  const { sources, correlation } = results;
  // A server can have hundreds of files; the ones without the value are only counted.
  const hidden = (s: Source) => s.kind === "file" && s.status === "NOT_SEEN";
  const quiet = sources.filter(hidden).length;
  const groups = React.useMemo(() => {
    const out: (typeof correlation.events)[] = [];
    for (const e of correlation.events) {
      const last = out[out.length - 1];
      if (last && last[0].source === e.source) last.push(e);
      else out.push([e]);
    }
    return out;
  }, [correlation]);

  React.useEffect(() => {
    // With one log to show there is nothing to choose; otherwise a click opens it under its row.
    const found = sources.flatMap((s, i) => (s.match_count > 0 ? [i] : []));
    setOpen(found.length === 1 ? found[0] : null);
  }, [results]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="flex flex-col gap-4" data-testid="results">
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
                {sources.map((s, i) => hidden(s) ? null : (
                  <React.Fragment key={i}>
                  <tr onClick={() => setOpen(open === i ? null : i)} className={cn("cursor-pointer hover:bg-muted", open === i && "bg-muted")}>
                    <Td>{s.serial || "-"}</Td>
                    <Td>
                      <button aria-expanded={open === i} className="flex cursor-pointer items-center gap-1 text-left font-medium break-all"><ChevronRight className={cn("size-4 shrink-0 text-muted-foreground transition-transform", open === i && "rotate-90")} />{sourceName(s)}</button>
                      {s.display_name && s.kind === "pod" && <div className="text-xs break-all text-muted-foreground">{s.pod}</div>}
                    </Td>
                    <Td>{s.namespace || "-"}</Td>
                    <Td>{s.container || "-"}</Td>
                    <Td>{s.match_count}</Td>
                    <Td>{s.error_count}</Td>
                    <Td><StatusBadge status={s.status} /></Td>
                  </tr>
                  {open === i && <tr data-testid="source-detail"><Td colSpan={7} className="p-2"><SourceDetail source={s} searched={results.searched} onClose={() => setOpen(null)} /></Td></tr>}
                  </React.Fragment>
                ))}
              </tbody>
            </Table>
            {quiet > 0 && <p className="p-2 text-xs text-muted-foreground">{quiet} more server log file(s) were searched and don't have it.</p>}
          </Card>
        </TabsContent>
        <TabsContent value="timeline" className="mt-3">
          <Card>
            <p className="mb-3 text-xs text-muted-foreground">Every line with the ID, by log time (UTC). Lines from the same log are kept together.</p>
            <div className="flex flex-col gap-3">
              {groups.map((g, i) => (
                <section key={i} className="overflow-hidden rounded-md border" data-testid="timeline-group">
                  <div className="flex flex-wrap items-center gap-2 border-b bg-muted px-2 py-1.5 text-sm">
                    <span className="min-w-0 flex-1 font-medium break-all">{g[0].label}</span>
                    {[...new Set(g.map((e) => e.classification).filter(Boolean))].map((c) => <Badge key={c} variant={c === "Warning" ? "warning" : "danger"}>{c}</Badge>)}
                    <span className="text-xs text-muted-foreground">{g.length} line{g.length === 1 ? "" : "s"}</span>
                  </div>
                  {g.map((e, k) => <LogLine key={k} text={e.message} terms={results.searched} timestamp={e.timestamp} />)}
                </section>
              ))}
              {!correlation.events.length && <p className="text-sm text-muted-foreground">No matching events.</p>}
            </div>
            {correlation.not_seen.length > 0 && <p className="mt-3 text-sm"><span className="font-medium">Not seen in (this does not prove a failure):</span> {correlation.not_seen.slice(0, 20).join(", ")}{correlation.not_seen.length > 20 && ` and ${correlation.not_seen.length - 20} more`}</p>}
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
