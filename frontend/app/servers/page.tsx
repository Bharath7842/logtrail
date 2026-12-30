"use client";
import * as React from "react";
import { ServerHealth } from "@/components/server-health";
import { Shell, useUser } from "@/components/shell";
import { Badge, Button, Card, CardTitle, Input, Label, Notice, Select, Table, Td, Textarea, Th } from "@/components/ui";
import { api } from "@/lib/api";
import type { Server } from "@/lib/types";

type Checks = { name: string; ok: boolean; message: string }[];
type Tried = { connected: boolean; checks: Checks; files: string[] };

function CheckList({ tried }: { tried: Tried }) {
  return (
    <div className="space-y-2 text-sm" data-testid="checks">
      <ul className="space-y-2">
        {tried.checks.map((c) => (
          <li key={c.name} className="flex flex-wrap items-center gap-2"><Badge variant={c.ok ? "success" : "danger"}>{c.ok ? "OK" : "Failed"}</Badge>{c.name}<span className="break-all text-muted-foreground">{c.message}</span></li>
        ))}
      </ul>
      {tried.files.length > 0 && (
        <details className="rounded-md border p-2 text-xs">
          <summary className="cursor-pointer font-medium">Files found ({tried.files.length})</summary>
          <pre className="mt-2 max-h-40 overflow-auto font-mono text-[11px] leading-4 break-all whitespace-pre-wrap">{tried.files.join("\n")}</pre>
        </details>
      )}
    </div>
  );
}

const SETUP: Record<string, string> = {
  password: `# On the server, once: a user that can read the log folders
sudo useradd -m logtrail
sudo passwd logtrail                 # the password you enter here
sudo usermod -aG adm logtrail        # adm can read /var/log on most systems

# Password sign-in must be on in /etc/ssh/sshd_config:
#   PasswordAuthentication yes
sudo systemctl reload sshd           # or: sudo systemctl reload ssh`,
  key: `# On your computer: a key just for logtrail (add -N "" for no passphrase)
ssh-keygen -t ed25519 -f logtrail_key -C logtrail
# logtrail_key is the private key to paste here; logtrail_key.pub goes on the server.

# On the server, once: a user that can read the log folders, with that public key
sudo useradd -m logtrail
sudo usermod -aG adm logtrail        # adm can read /var/log on most systems
sudo -u logtrail mkdir -p -m 700 ~logtrail/.ssh
echo "ssh-ed25519 AAAA… logtrail" | sudo -u logtrail tee -a ~logtrail/.ssh/authorized_keys`,
};

function Screen() {
  const user = useUser();
  const admin = user.role === "admin";
  const [servers, setServers] = React.useState<(Server & { mine?: boolean })[]>([]);
  const [editing, setEditing] = React.useState<Server | null>(null);
  const [kind, setKind] = React.useState("ssh");
  const [auth, setAuth] = React.useState("password");
  const [tried, setTried] = React.useState<Tried | null>(null);
  const [tests, setTests] = React.useState<{ name: string; tried: Tried } | null>(null);
  const [health, setHealth] = React.useState<Server | null>(null);
  const closeHealth = React.useCallback(() => setHealth(null), []);
  const [busy, setBusy] = React.useState("");
  const [message, setMessage] = React.useState("");
  const [error, setError] = React.useState("");
  const reload = React.useCallback(() => { api<Server[]>("/servers").then(setServers).catch((e) => setError(e.message)); }, []);
  React.useEffect(reload, [reload]);

  async function act(label: string, work: () => Promise<string>) {
    setBusy(label); setError(""); setMessage("");
    try {
      setMessage(await work());
      reload();
    } catch (e: any) {
      setError(e.message);
    } finally {
      setBusy("");
    }
  }

  function connect(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const d = Object.fromEntries(new FormData(form)) as Record<string, string>;
    const body = { ...d, kind, auth, port: d.port ? Number(d.port) : 22, log_paths: (d.log_paths || "").split("\n") };
    setTried(null);
    // Checked first; saved only when every check passes.
    act("connect", async () => {
      if (editing) {
        const t = await api<Tried & { projects: string[] }>(`/servers/${editing.id}`, "PUT", body);
        setTried(t);
        if (!t.connected) return "Not saved. Fix the failed check below and press Save changes again.";
        edit(null);
        return `Saved "${d.name}".` + (t.projects.length ? ` These projects use a log folder you removed or renamed; open them and pick the folder again: ${t.projects.join(", ")}.` : "");
      }
      const t = await api<Tried>("/servers/try", "POST", body);
      setTried(t);
      if (!t.connected) return "Not saved. Fix the failed check below and press Connect again.";
      await api("/servers", "POST", body);
      form.reset();
      return `Connected and saved as "${d.name}". You can now add its log files to a project.`;
    });
  }

  function edit(s: Server | null) {
    setEditing(s);
    setKind(s?.kind ?? "ssh");
    setAuth(s?.auth || "password");
    setTried(null); setTests(null); setError(""); setMessage("");
    if (s) window.scrollTo({ top: 0, behavior: "smooth" });
  }

  // The saved password or key can stay while the way to sign in is the same.
  const keepSecret = !!editing && auth === (editing.auth || "password");

  return (
    <>
      <Notice strong>{error}</Notice>
      <Notice>{message}</Notice>
      <div className="grid gap-5 xl:grid-cols-[minmax(0,26rem)_1fr]">
        <Card>
          <CardTitle>{editing ? `Edit ${editing.name}` : "Add a server"}</CardTitle>
          <form onSubmit={connect} className="flex flex-col gap-3" key={editing?.id ?? kind}>
            <p className="text-sm">Any Linux server you can reach with SSH. logtrail searches the log files on the server and brings back only the lines with the ID.</p>
            {admin && !editing && (
              <Label>Where the logs are
                <Select value={kind} onChange={(e) => { setKind(e.target.value); setTried(null); }}>
                  <option value="ssh">On a Linux server, over SSH</option>
                  <option value="local">On the machine running logtrail</option>
                </Select>
              </Label>
            )}
            <Label>Name<Input name="name" required defaultValue={editing?.name} placeholder="Orders VM" /></Label>
            {kind === "ssh" && (
              <>
                <div className="grid grid-cols-[1fr_6rem] gap-2">
                  <Label>Host<Input name="host" required defaultValue={editing?.host} placeholder="10.0.0.12" /></Label>
                  <Label>Port<Input name="port" type="number" defaultValue={editing?.port ?? 22} /></Label>
                </div>
                <Label>User<Input name="username" required defaultValue={editing?.username} autoComplete="off" placeholder="logtrail" /></Label>
                <Label>Sign in with
                  <Select value={auth} onChange={(e) => { setAuth(e.target.value); setTried(null); }} data-testid="auth">
                    <option value="password">Password</option>
                    <option value="key">SSH key</option>
                  </Select>
                </Label>
                {auth === "password" ? (
                  <Label>Password
                    <Input name="password" type="password" required={!keepSecret} placeholder={keepSecret ? "Leave empty to keep the saved one" : ""} autoComplete="new-password" />
                    <span className="text-xs font-normal text-muted-foreground">Stored encrypted. Only logtrail uses it, to sign in to this server.</span>
                  </Label>
                ) : (
                  <>
                    <Label>Private key
                      <Textarea name="private_key" required={!keepSecret} className="font-mono text-xs" spellCheck={false} placeholder={keepSecret ? "Leave empty to keep the saved key" : "-----BEGIN OPENSSH PRIVATE KEY-----"} />
                      <span className="text-xs font-normal text-muted-foreground">The private key file (not the .pub one). Stored encrypted.</span>
                    </Label>
                    <Label>Passphrase (if the key has one)
                      <Input name="passphrase" type="password" autoComplete="new-password" />
                    </Label>
                  </>
                )}
              </>
            )}
            <Label>Log folders, one per line
              <Textarea name="log_paths" required defaultValue={editing?.log_paths.join("\n")} className="font-mono text-xs" spellCheck={false} placeholder={"/var/log/order-service/*.log\n/opt/payment/logs"} />
              <span className="text-xs font-normal text-muted-foreground">A folder reads only its files ending in .log, not app.log.1, .swp or .bkp. For other files add a pattern, like /var/log/app/*.gz.</span>
            </Label>
            <Label>Time zone of the log times<Input name="utc_offset" defaultValue={editing?.utc_offset ?? "+05:30"} placeholder="+05:30" />
              <span className="text-xs font-normal text-muted-foreground">Used for log times written without a zone.</span>
            </Label>
            {kind === "ssh" && (
              <details className="rounded-md border p-2 text-xs">
                <summary className="cursor-pointer font-medium">{auth === "key" ? "How to set up a user and key" : "How to set up a user"}</summary>
                <p className="mt-2">logtrail only reads: it lists files and runs grep in these folders, and Health reads CPU, memory, disk and process numbers when you press it. The server&apos;s host key is remembered on the first connect, and a changed key is refused.</p>
                <pre className="mt-2 overflow-x-auto rounded bg-muted p-2 font-mono text-[11px] leading-4">{SETUP[auth]}</pre>
                <Button type="button" size="sm" variant="outline" className="mt-2" onClick={() => navigator.clipboard?.writeText(SETUP[auth])}>Copy commands</Button>
              </details>
            )}
            {editing && kind === "ssh" && <p className="text-xs text-muted-foreground">If you change the host, port or user, enter the password or key again.</p>}
            <Button type="submit" disabled={busy === "connect"}>{busy === "connect" ? "Checking…" : editing ? "Save changes" : "Connect"}</Button>
            {editing && <Button type="button" variant="outline" disabled={busy === "connect"} onClick={() => edit(null)}>Cancel</Button>}
            {tried && <CheckList tried={tried} />}
          </form>
        </Card>
        <Card className="min-w-0">
          <CardTitle>Servers</CardTitle>
          <Table>
            <thead><tr><Th>Name</Th><Th>Address</Th><Th>Log folders</Th><Th /></tr></thead>
            <tbody>
              {servers.map((s) => (
                <tr key={s.id}>
                  <Td>{s.name}</Td>
                  <Td className="text-xs break-all">{s.kind === "ssh" ? `${s.username}@${s.host}:${s.port}` : "this machine"}{s.kind === "ssh" && <div className="text-muted-foreground">{s.auth === "password" ? "password" : "SSH key"}</div>}</Td>
                  <Td className="max-w-72 font-mono text-xs break-all whitespace-pre-line">{s.log_paths.join("\n")}</Td>
                  <Td className="text-right whitespace-nowrap">
                    <Button size="sm" variant="outline" className="mr-1" onClick={() => setHealth(s)}>Health</Button>
                    <Button size="sm" variant="outline" disabled={busy === s.id} onClick={() => act(s.id, async () => {
                      const t = await api<Tried>(`/servers/${s.id}/test`, "POST");
                      setTests({ name: s.name, tried: t });
                      return t.connected ? `${s.name} is connected.` : `${s.name} is not connected. See the checks below.`;
                    })}>{busy === s.id ? "Checking…" : "Test"}</Button>
                    {(admin || s.mine) && <Button size="sm" variant="ghost" disabled={busy === "connect"} onClick={() => edit(s)}>Edit</Button>}
                    {(admin || s.mine) && <Button size="sm" variant="ghost" onClick={() => confirm(`Delete ${s.name}? Projects that use its log files stop finding them.`) && act("delete", async () => { await api(`/servers/${s.id}`, "DELETE"); if (editing?.id === s.id) edit(null); return "Deleted."; })}>Delete</Button>}
                  </Td>
                </tr>
              ))}
            </tbody>
          </Table>
          {!servers.length && <p className="mt-2 text-sm text-muted-foreground">No server added yet.</p>}
          {tests && (
            <div className="mt-3 border-t pt-3">
              <p className="mb-2 text-sm font-medium">Checks for {tests.name}</p>
              <CheckList tried={tests.tried} />
            </div>
          )}
        </Card>
      </div>
      {health && <ServerHealth server={health} onClose={closeHealth} />}
    </>
  );
}

export default function Page() {
  return <Shell title="Servers"><Screen /></Shell>;
}
