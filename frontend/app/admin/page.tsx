"use client";
import * as React from "react";
import { Shell, useUser } from "@/components/shell";
import { Button, Card, CardTitle, CheckRow, Input, Label, Notice, Select, Table, Td, Th } from "@/components/ui";
import { api } from "@/lib/api";
import type { Cluster, Server, User } from "@/lib/types";

function Screen() {
  const me = useUser();
  const [users, setUsers] = React.useState<User[]>([]);
  const [audit, setAudit] = React.useState<any[]>([]);
  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [servers, setServers] = React.useState<Server[]>([]);
  const [role, setRole] = React.useState("viewer");
  const [allowedClusters, setAllowedClusters] = React.useState<string[]>([]);
  const [allowedServers, setAllowedServers] = React.useState<string[]>([]);
  const [error, setError] = React.useState("");

  const reload = React.useCallback(() => {
    api<User[]>("/users").then(setUsers).catch((e) => setError(e.message));
    api<any[]>("/audit").then(setAudit).catch(() => {});
  }, []);
  React.useEffect(() => { reload(); api<Cluster[]>("/clusters").then(setClusters).catch(() => {}); api<Server[]>("/servers").then(setServers).catch(() => {}); }, [reload]);

  async function add(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const d = Object.fromEntries(new FormData(form)) as Record<string, string>;
    const viewer = role === "viewer";
    const names = (d.namespaces ?? "").split(",").map((n) => n.trim()).filter(Boolean);
    setError("");
    try {
      await api("/users", "POST", {
        username: d.username, password: d.password, role,
        allowed_clusters: viewer ? allowedClusters : null,
        allowed_servers: viewer ? allowedServers : null,
        allowed_namespaces: viewer && !names.includes("*") ? names : null,
      });
      form.reset(); setAllowedClusters([]); setAllowedServers([]);
      reload();
    } catch (err: any) {
      setError(err.message);
    }
  }

  const toggle = (list: string[], v: string, on: boolean) => (on ? [...list, v] : list.filter((x) => x !== v));

  if (me.role !== "admin") return <Notice>Only an admin can see this page.</Notice>;
  return (
    <>
      <Notice strong>{error}</Notice>
      <div className="grid gap-5 xl:grid-cols-[minmax(0,24rem)_1fr]">
        <Card>
          <CardTitle>Add a user</CardTitle>
          <form onSubmit={add} className="flex flex-col gap-3">
            <Label>User name<Input name="username" required autoComplete="off" /></Label>
            <Label>Password (10 or more characters)<Input name="password" type="password" required minLength={10} autoComplete="new-password" /></Label>
            <Label>Role
              <Select value={role} onChange={(e) => setRole(e.target.value)}>
                <option value="viewer">Viewer: search only what you allow</option>
                <option value="admin">Admin: everything</option>
              </Select>
            </Label>
            {role === "viewer" && (
              <>
                <span className="text-sm font-medium">Clusters</span>
                {clusters.map((c) => <CheckRow key={c.id} label={c.cluster_name} checked={allowedClusters.includes(c.id)} onChange={(on) => setAllowedClusters(toggle(allowedClusters, c.id, on))} />)}
                <span className="text-sm font-medium">Servers</span>
                {servers.map((s) => <CheckRow key={s.id} label={s.name} checked={allowedServers.includes(s.id)} onChange={(on) => setAllowedServers(toggle(allowedServers, s.id, on))} />)}
                <Label>Namespaces (comma separated, * for all)<Input name="namespaces" placeholder="shop, payments" /></Label>
              </>
            )}
            <Button type="submit">Add user</Button>
          </form>
        </Card>
        <Card>
          <CardTitle>Users</CardTitle>
          <Table>
            <thead><tr><Th>Name</Th><Th>Role</Th><Th>Namespaces</Th><Th /></tr></thead>
            <tbody>
              {users.map((u) => (
                <tr key={u.id}>
                  <Td>{u.username}</Td><Td>{u.role}</Td>
                  <Td>{u.role === "admin" || !u.allowed_namespaces ? "All" : u.allowed_namespaces.join(", ") || "None"}</Td>
                  <Td className="text-right">{u.id !== me.id && <Button size="sm" variant="ghost" onClick={async () => { if (confirm(`Delete ${u.username}?`)) { await api(`/users/${u.id}`, "DELETE"); reload(); } }}>Delete</Button>}</Td>
                </tr>
              ))}
            </tbody>
          </Table>
        </Card>
      </div>
      <Card>
        <CardTitle>Activity</CardTitle>
        <Table>
          <thead><tr><Th>When</Th><Th>User</Th><Th>Action</Th><Th>Detail</Th></tr></thead>
          <tbody>{audit.map((a, i) => <tr key={i}><Td className="whitespace-nowrap">{new Date(a.at).toLocaleString()}</Td><Td>{a.username}</Td><Td>{a.action}</Td><Td className="text-xs break-all">{a.detail}</Td></tr>)}</tbody>
        </Table>
      </Card>
    </>
  );
}

export default function Page() {
  return <Shell title="Admin"><Screen /></Shell>;
}
