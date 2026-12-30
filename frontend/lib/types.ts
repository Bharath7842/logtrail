export type User = { id: string; username: string; role: string; allowed_clusters: string[] | null; allowed_namespaces: string[] | null; allowed_servers: string[] | null };
export type Cluster = { id: string; cluster_name: string; connection_status: string; provider: string; connection: string };
export type Container = { name: string; image: string; restarts: number; state: string };
export type Pod = { id: string; name: string; namespace: string; node: string; status: string; workload: string; containers: Container[]; restarts: number; labels: Record<string, string> };
export type PodConfig = { cluster_id: string; workload_reference: string; display_name: string; serial_number: number; sort_order: number; group_name: string; enabled: boolean; search_configuration: { keywords: string[] } };
export type Server = { id: string; name: string; kind: string; host: string; port: number; username: string; key_path: string; has_key: boolean; auth?: string; log_paths: string[]; utc_offset: string };

export type Level = "ok" | "warning" | "critical";
/** One reading of a server. null means it could not be read. */
export type Health = {
  checked_at: string; os: string | null; uptime_seconds: number | null; cores: number | null; cpu_percent: number | null;
  memory: { total_kb: number; used_kb: number; percent: number; swap_total_kb: number; swap_used_kb: number } | null;
  load: [number, number, number] | null;
  disks: { mount: string; total_kb: number; used_kb: number; percent: number; level: Level }[];
  processes: { pid: number; name: string; cpu_percent: number; memory_kb: number }[];
  all_processes: boolean; failed_services: string[] | null; level: Level;
  problems: { level: Level; about: "cpu" | "memory" | "load" | "service" | "disk"; text: string }[];
};

export type Detection = { classification: string; severity: string; rule: string };
export type Line = { line_no: number; timestamp: string | null; original: string; display: string; is_match: boolean; matched: string[]; detections: Detection[] };
export type Status = "ERROR" | "WARNING" | "NO_ERROR_SEEN" | "NOT_SEEN" | "INCOMPLETE";
export type Source = {
  kind: string; cluster: string; namespace: string; pod: string; display_name: string; container: string; node: string; serial: number; previous: boolean; workload?: string;
  status: Status; match_count: number; error_count: number; lines_scanned: number; blocks: Line[][]; keywords: { keyword: string; found: boolean }[]; warnings: string[];
};
export type Results = {
  id: string; searched: string[]; started: string; finished: string; cancelled: boolean; cluster: string;
  summary: { sources: number; sources_with_matches: number; errors: number; warnings: number; incomplete: number; matches: number };
  sources: Source[];
  correlation: {
    events: { timestamp: string | null; source: number; label: string; container: string; message: string; classification: string | null }[];
    not_seen: string[];
    related_ids: { name: string; value: string; count: number }[];
  };
  warnings: string[];
  trace?: Trace;
  project?: { id: string; name: string; lines: ProjectLine[] };
};
export type ProjectPod = { workload: string; name: string; script: string; line_has: string };
export type Project = { id?: string; name: string; cluster_id: string; namespace?: string; pods: ProjectPod[] };
export type ProjectLine = { name: string; workload: string; line_has: string; matches: { timestamp: string | null; text: string }[]; found: boolean; error: boolean; text: string; timestamp: string | null; count: number; source: number | null };
export type TraceRow = { timestamp: string | null; code: string; hop: string; service: string; outcome: string; error: boolean; source: number; line_no: number };
export type Trace = { flow: string; status: string; level: string; notes: { level: string; text: string }[]; rows: TraceRow[]; missing: string[] };
export type Flow = {
  name: string; description?: string; applies_when?: string; burst_seconds: number;
  hops: { code: string; name: string; service: string; message?: string; exclude?: string; optional?: boolean; priority?: boolean; skipped_if?: string[]; near?: { find: string; within_seconds: number; anchors: string[] } }[];
  outcomes: { pattern: string; label: string }[];
  rules: unknown[];
};
export type SavedFlow = { id: string; flow: Flow };
export type Progress = { done: number; total: number; current: string; matches: number; finished: boolean; error: string | null; hits?: Hit[] };
/** A log with a match, sent once while the search is still running. */
export type Hit = { cluster: string; name: string; count: number; error: boolean; timestamp: string | null; lines: { timestamp: string | null; text: string }[] };

export function sourceName(s: Source) {
  return `${s.display_name || s.pod}${s.previous ? " (previous run)" : ""}`;
}
