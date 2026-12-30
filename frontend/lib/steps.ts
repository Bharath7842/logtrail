/**
 * Project steps from outside: a Claude Code skill that writes them as JSON from a code base,
 * and the import that turns that JSON into steps, matching pod names and fixing placeholders.
 */
import type { ProjectPod } from "./types";

const short = (workload: string) => workload.split("/").pop() || workload;

/** A server step's workload is "server:<server id>:<log path>". */
export function serverStep(workload: string): { id: string; path: string } | null {
  const m = /^server:([0-9a-f-]{36}):(.+)$/i.exec(workload);
  return m ? { id: m[1], path: m[2] } : null;
}

/** How a step's source is named on screen and in the skill: the pod's name, or "server: log path". */
export function stepLabel(workload: string, servers: { id: string; name: string }[] = []): string {
  const s = serverStep(workload);
  if (!s) return short(workload);
  const server = servers.find((x) => x.id === s.id);
  // Without the server's name: the folder and file pattern, like "order-service/*.log".
  return server ? `${server.name}:${s.path}` : s.path.replace(/\/+$/, "").split("/").slice(-2).join("/");
}

/** A pod's name without namespace, kind or the hash and suffix Kubernetes adds: "ns/Deployment/order-svc-7d9f8b6c5-xk2lp" is "order-svc". */
export function podKey(name: string): string {
  return short(name.trim().toLowerCase())
    .replace(/-[a-z0-9]{6,10}-[a-z0-9]{5}$/, "")
    .replace(/-[a-z0-9]{5}$/, (m) => (/\d/.test(m) ? "" : m))
    .replace(/-\d+$/, "");
}

/** The workload a name from the file means: the same workload, the same pod name, or the one pod name it contains (or that contains it).
 *  A server's log files go by their label, "server name:log path", and match only that label. */
export function matchPod(name: string, workloads: string[], labels: Record<string, string> = {}): string | null {
  const raw = name.trim();
  if (!raw) return null;
  if (workloads.includes(raw)) return raw;
  const byLabel = workloads.filter((w) => labels[w] && labels[w].toLowerCase() === raw.toLowerCase().replace(/\s*:\s*/, ":"));
  if (byLabel.length === 1) return byLabel[0];
  if (raw.includes(":") && raw.includes("/")) return null;
  workloads = workloads.filter((w) => !serverStep(w));
  const key = podKey(raw);
  const exact = workloads.filter((w) => podKey(w) === key);
  if (exact.length === 1) return exact[0];
  const loose = workloads.filter((w) => key.includes(podKey(w)) || podKey(w).includes(key));
  // Several pods fit: guessing could put a step on the wrong pod, so it is skipped and reported.
  return loose.length === 1 ? loose[0] : null;
}

const ID_WORDS = "id|search|value|txn|txn_?id|transaction_?id|request_?id|order_?id|porting_?id|correlation_?id|trace_?id";
const PLACEHOLDER = new RegExp(
  `\\{\\{\\s*(?:${ID_WORDS})\\s*\\}\\}|\\$\\{\\s*(?:${ID_WORDS})\\s*\\}|\\{\\s*(?:${ID_WORDS})\\s*\\}|<\\s*(?:${ID_WORDS})\\s*>|\\$(?:${ID_WORDS})\\b`,
  "gi",
);

/** Placeholders other tools write, like {id}, {{transactionId}}, ${ID} or <orderId>, become @id. */
export function fixScript(script: string): string {
  return script.replace(PLACEHOLDER, "@id").replace(/\s+/g, " ").trim();
}

/** "any line", "*" and the like mean every line with the ID, which is an empty "Line has". */
export function fixLineHas(text: string): string {
  const t = text.replace(/\s+/g, " ").trim().replace(/^["'`](.*)["'`]$/, "$1").trim();
  return /^(any( line)?|all( lines)?|\*|-|none|n\/a)$/i.test(t) ? "" : t;
}

const pick = (o: Record<string, unknown>, keys: string[]) => {
  for (const k of keys) {
    const hit = Object.keys(o).find((x) => x.toLowerCase().replace(/[\s_-]/g, "") === k);
    if (hit && o[hit] != null && String(o[hit]).trim()) return String(o[hit]);
  }
  return "";
};

/** What happened to one step of the file, for the preview. */
export type Row = { pod: string; matched: string | null; line_has: string; script: string; status: "ok" | "tidied" | "skipped" | "duplicate"; notes: string[] };
export type Imported = { steps: ProjectPod[]; skipped: string[]; fixed: number; rows: Row[] };

/** Turns the JSON (an object with "steps", or a bare list) into steps for the pods that exist. */
export function importSteps(input: unknown, workloads: string[], labels: Record<string, string> = {}): Imported {
  const name = (w: string) => labels[w] ?? short(w);
  const list = Array.isArray(input) ? input : input && typeof input === "object" ? (input as Record<string, unknown>).steps : null;
  if (!Array.isArray(list)) throw new Error('The file has no list of steps. Expected {"steps": [...]}.');
  const rows = list
    .map((item, i) => ({ item: item as Record<string, unknown>, i }))
    .filter(({ item }) => item && typeof item === "object");
  // A step number in the file decides the order; otherwise the file's order stands.
  const order = (o: Record<string, unknown>) => Number(pick(o, ["order", "step", "#", "index", "position"]));
  if (rows.every(({ item }) => Number.isFinite(order(item)))) rows.sort((a, b) => order(a.item) - order(b.item) || a.i - b.i);

  const steps: ProjectPod[] = [];
  const rows_: Row[] = [];
  const skipped: string[] = [];
  const seen = new Set<string>();
  let fixed = 0;
  for (const { item } of rows) {
    const pod = pick(item, ["pod", "workload", "service", "deployment", "app", "podname"]);
    const workload = matchPod(pod, workloads, labels);
    if (!workload) {
      skipped.push(pod || "(no pod name)");
      rows_.push({ pod, matched: null, line_has: pick(item, ["linehas", "line", "contains", "match", "keyword", "pattern", "event"]), script: pick(item, ["script", "sentence", "message", "text", "description"]), status: "skipped",
        notes: [pod ? (pod.includes(":") && pod.includes("/") ? "no such server log path" : workloads.some((w) => !serverStep(w) && (podKey(w).includes(podKey(pod)) || podKey(pod).includes(podKey(w)))) ? "fits more than one pod" : "no such pod in this cluster") : "no pod name"] });
      continue;
    }
    const rawScript = pick(item, ["script", "sentence", "message", "text", "description"]);
    const rawLine = pick(item, ["linehas", "line", "contains", "match", "keyword", "pattern", "event"]);
    const script = fixScript(rawScript);
    const line_has = fixLineHas(rawLine);
    const notes: string[] = [];
    if (name(workload).toLowerCase() !== pod.trim().toLowerCase() && workload !== pod.trim()) notes.push(`pod matched to ${name(workload)}`);
    if (script !== rawScript.trim()) notes.push("placeholder changed to @id");
    if (line_has !== rawLine.trim()) notes.push(line_has ? "Line has tidied" : "any line");
    if (!script) notes.push(`no script: shows "Reached" and the step`);
    else if (!/@(id|search)\b/i.test(script)) notes.push("script has no @id");
    const tidied = notes.some((n) => !n.startsWith("no script") && !n.startsWith("script has"));
    if (tidied) fixed++;
    const key = `${workload}\u0000${line_has.toLowerCase()}\u0000${script}`;
    if (seen.has(key)) {
      rows_.push({ pod, matched: name(workload), line_has, script, status: "duplicate", notes: ["same as an earlier step"] });
      continue;
    }
    seen.add(key);
    rows_.push({ pod, matched: name(workload), line_has, script, status: tidied ? "tidied" : "ok", notes });
    steps.push({ workload, name: pick(item, ["name", "label", "title", "step_name", "stepname"]).trim(), line_has, script });
  }
  return { steps: steps.slice(0, 100), skipped, fixed, rows: rows_ };
}

/** The skill (or prompt) for Claude Code: what logtrail needs and how to find it in the code. */
export function skillMarkdown(project: string, namespace: string, workloads: string[], current: ProjectPod[] = [], labels: Record<string, string> = {}): string {
  const ordered = current.length > 0;
  const name = (w: string) => labels[w] ?? short(w);
  const pods = workloads
    .map((w, i) => {
      const about = serverStep(w) ? " (log files on a Linux server; the service is named by the folder or file)" : w !== short(w) ? ` (${w})` : "";
      return `${ordered ? `${i + 1}.` : "-"} \`${name(w)}\`${about}`;
    })
    .join("\n") || "- (press Get pods and log files in logtrail first, then download again)";
  const set = current.filter((p) => p.line_has || p.script);
  const known = set.length
    ? `\n\n## Steps already set in logtrail\n\nKeep these if the code agrees, correct them if it doesn't, and add the steps that are missing:\n\n${set.map((p) => `- \`${name(p.workload)}\`: line has \`${p.line_has || "(any line)"}\`, script "${p.script}"`).join("\n")}`
    : "";
  const order = ordered
    ? "These are the only pods to use, listed in the order a request goes through them. Keep that order. A pod can have another step later on, when the request comes back to it.\n\n"
    : "";
  const title = project.trim() || "my project";
  return `---
name: logtrail-steps
description: Finds the log line that marks each step of a request in this code base and writes logtrail-steps.json, which logtrail's project setup imports with "Import JSON". Use it when asked for logtrail steps or a logtrail project file.
---

# logtrail steps for "${title}"

logtrail follows one ID (a transaction, request or order ID) through the pods below${namespace ? ` in namespace \`${namespace}\`` : ""}, and shows one row per step. Each step needs:

- **pod**: one name from the list below, written exactly as it is there.
- **line_has**: a short, fixed piece of text that is in the log line of that step and in no other line of that pod, for example an event name like \`ORDER_CREATED\` or fixed words like \`payment captured\`. logtrail matches it without caring about upper or lower case. Never use a variable, a timestamp, a log level such as \`INFO\` on its own, or the ID itself.
- **script**: one plain sentence a person reads when the step is found. Write \`@id\` where the searched ID goes, like \`Order @id created\`.
- **name** (optional): a short label for the step, like \`Payment\`.

## Pods

${order}${pods}${known}

## What to do

1. For each pod, find its code: a folder, module, service or chart named like the pod. If you can't find a pod's code, leave it out and name it in your summary.
2. In that code, find the log statements that write the business ID (fields or variables such as transactionId, requestId, orderId or correlationId, including values put in a logging context or MDC).
3. Keep the statements that mark a real step of the request: received, validated, sent on, answered, completed, rejected or failed. One pod can have several steps. Leave out debug and heartbeat lines.
4. Put every step in the order a request moves through the system${ordered ? ", following the pod order above" : ", across all pods"}.
5. Take **line_has** from the fixed text in the log call itself. Check that the same text is written each time that step happens, and that other log lines of that pod don't contain it.
6. Write the steps to \`logtrail-steps.json\` in the folder you were started in, with exactly this shape and nothing else in the file:

\`\`\`json
{
  "version": 1,
  "project": "${title.replace(/"/g, '\\"')}",
  "steps": [
    { "pod": "${workloads[0] ? name(workloads[0]).replace(/"/g, '\\"') : "api-gateway"}", "line_has": "REQUEST_RECEIVED", "script": "Request @id received", "name": "Received" }
  ]
}
\`\`\`

7. Print a short summary: how many steps, the pods with no step, and any step you weren't sure about.

## Rules

- Don't change any code or configuration; only read it and write \`logtrail-steps.json\`.
- Don't put passwords, keys, customer data or real IDs from logs into the file.

## How to use this file

Save it as \`.claude/skills/logtrail-steps/SKILL.md\` in the repository with your services' code and ask Claude Code to "use the logtrail-steps skill", or paste it as a prompt. Then, in logtrail, open the project's setup and press **Import JSON**.
`;
}
