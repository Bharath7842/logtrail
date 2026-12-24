"use client";
import * as React from "react";
import { Shell, useUser } from "@/components/shell";
import { Button, Card, CardTitle, Input, Label, Notice, Select, Textarea } from "@/components/ui";
import { api } from "@/lib/api";
import type { Server } from "@/lib/types";

function Screen() {
  const admin = useUser().role === "admin";
  const [servers, setServers] = React.useState<Server[]>([]);
  const [kind, setKind] = React.useState("ssh");
  const [tests, setTests] = React.useState<Record<string, string>>({});
  const [error, setError] = React.useState("");
  const reload = React.useCallback(() => { api<Server[]>("/servers").then(setServers).catch((e) => setError(e.message)); }, []);
  React.useEffect(reload, [reload]);

  async function add(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const d = Object.fromEntries(new FormData(form)) as Record<string, string>;
    setError("");
    try {
      await api("/servers", "POST", { ...d, kind, port: d.port ? Number(d.port) : null, log_paths: d.log_paths.split("\n") });
      form.reset();
      reload();
    } catch (err: any) {
      setError(err.message);
    }
  }

  async function test(id: string) {
    setTests((t) => ({ ...t, [id]: "Connecting…" }));
    try {
      const r = await api<{ files: string[]; warnings: string[] }>(`/servers/${id}/test`, "POST");
      setTests((t) => ({ ...t, [id]: [`${r.files.length} file(s) found`, ...r.files, ...r.warnings].join("\n") }));
    } catch (e: any) {
      setTests((t) => ({ ...t, [id]: e.message }));
    }
  }

  return (
    <>
      <Notice strong>{error}</Notice>
      <div className={admin ? "grid gap-5 xl:grid-cols-[minmax(0,26rem)_1fr]" : ""}>
        {admin && (
          <Card>
            <CardTitle>Add a server</CardTitle>
            <form onSubmit={add} className="flex flex-col gap-3">
              <Label>Name<Input name="name" required placeholder="Billing server" /></Label>
              <Label>How to read it
                <Select value={kind} onChange={(e) => setKind(e.target.value)}>
                  <option value="ssh">Over SSH (any Linux or Unix server)</option>
                  <option value="local">Files on the machine running logtrail</option>
                </Select>
              </Label>
              {kind === "ssh" && (
                <>
                  <div className="grid grid-cols-[1fr_6rem] gap-2">
                    <Label>Host<Input name="host" required placeholder="10.0.0.12" /></Label>
                    <Label>Port<Input name="port" type="number" defaultValue={22} /></Label>
                  </div>
                  <Label>User name<Input name="username" required autoComplete="off" /></Label>
                  <Label>Private key (no passphrase)<Textarea name="private_key" className="font-mono text-xs" spellCheck={false} placeholder="-----BEGIN OPENSSH PRIVATE KEY-----" /></Label>
                  <Label>Or a key file path where logtrail runs<Input name="key_path" placeholder="/keys/id_ed25519" /></Label>
                </>
              )}
              <Label>Log paths, one per line<Textarea name="log_paths" required placeholder={"/var/log/app/*.log\n/opt/service/logs"} /></Label>
              <Label>Time zone of times with no zone<Input name="utc_offset" defaultValue="+05:30" /></Label>
              <p className="text-xs text-muted-foreground">Folders are read three levels deep. .gz files are unpacked. A read-only account is enough.</p>
              <Button type="submit">Add server</Button>
            </form>
          </Card>
        )}
        <div className="flex min-w-0 flex-col gap-4">
          {servers.map((s) => (
            <Card key={s.id}>
              <div className="flex flex-wrap items-center gap-2">
                <div className="min-w-0 flex-1">
                  <CardTitle className="mb-0">{s.name}</CardTitle>
                  <p className="text-xs break-all text-muted-foreground">{s.kind === "ssh" ? `${s.username}@${s.host}:${s.port}` : "this machine"} · {s.log_paths.join(", ")} · UTC{s.utc_offset}</p>
                </div>
                <Button variant="outline" size="sm" onClick={() => test(s.id)}>Test and list files</Button>
                {admin && <Button variant="ghost" size="sm" onClick={async () => { if (confirm(`Delete ${s.name}?`)) { await api(`/servers/${s.id}`, "DELETE"); reload(); } }}>Delete</Button>}
              </div>
              {tests[s.id] && <pre className="mt-3 max-h-48 overflow-auto rounded-md border p-3 text-xs whitespace-pre-wrap break-all">{tests[s.id]}</pre>}
            </Card>
          ))}
          {!servers.length && <Notice>No servers yet.</Notice>}
        </div>
      </div>
    </>
  );
}

export default function Page() {
  return <Shell title="Servers"><Screen /></Shell>;
}
