"use client";
import * as React from "react";
import { Shell } from "@/components/shell";
import { Badge, Button, Card, CardTitle, Input, Label, Notice, Select, Table, Td, Textarea, Th } from "@/components/ui";
import { api } from "@/lib/api";
import type { Cluster } from "@/lib/types";

type Field = { key: string; label: string; secret?: boolean; area?: boolean; placeholder?: string; when?: string[] };

const PROVIDERS: Record<string, { name: string; region?: string; method?: [string, string][]; fields: Field[]; note: string }> = {
  aws: {
    name: "AWS (EKS)", region: "Region, such as ap-south-1", note: "Leave the keys empty to use the machine's own role or profile.",
    fields: [
      { key: "profile", label: "Profile (optional)" }, { key: "role_arn", label: "Role to assume (optional)" }, { key: "external_id", label: "External ID (optional)" },
      { key: "access_key_id", label: "Access key ID (optional)", secret: true }, { key: "secret_access_key", label: "Secret access key", secret: true }, { key: "session_token", label: "Session token", secret: true },
    ],
  },
  oci: {
    name: "Oracle Cloud (OKE)", region: "Region, such as ap-mumbai-1", method: [["api_key", "API signing key"], ["config_file", "OCI config file on the server"]],
    note: "The key must not have a passphrase.",
    fields: [
      { key: "compartment_ocid", label: "Compartment OCID" },
      { key: "tenancy_ocid", label: "Tenancy OCID", when: ["api_key"] }, { key: "user_ocid", label: "User OCID", when: ["api_key"] },
      { key: "fingerprint", label: "Key fingerprint", when: ["api_key"] }, { key: "private_key", label: "Private key (PEM)", secret: true, area: true, when: ["api_key"] },
      { key: "config_path", label: "Config path (default ~/.oci/config)", when: ["config_file"] }, { key: "profile", label: "Profile (default DEFAULT)", when: ["config_file"] },
    ],
  },
  azure: {
    name: "Azure (AKS)", method: [["client_secret", "App registration secret"], ["managed_identity", "Managed identity"], ["workload_identity", "Workload identity"]],
    note: "The identity needs the AKS Cluster User role and read access to pod logs.",
    fields: [
      { key: "subscription_id", label: "Subscription ID" }, { key: "resource_group", label: "Resource group (optional)" },
      { key: "tenant_id", label: "Tenant ID", when: ["client_secret", "workload_identity"] }, { key: "client_id", label: "Client ID" },
      { key: "client_secret", label: "Client secret", secret: true, when: ["client_secret"] },
    ],
  },
  gcp: {
    name: "Google Cloud (GKE)", region: "Region or zone (optional)", method: [["service_account", "Service account key"], ["metadata", "Workload identity"], ["adc", "gcloud default login on the server"]],
    note: "The account needs Kubernetes Engine Viewer and permission to read pod logs.",
    fields: [{ key: "project_id", label: "Project ID" }, { key: "service_account_json", label: "Service account JSON", secret: true, area: true, when: ["service_account"] }],
  },
  kubeconfig: {
    name: "Kubeconfig (Docker Desktop, any cluster)", note: "For Docker Desktop, paste the output of: kubectl config view --raw --minify --context docker-desktop",
    fields: [
      { key: "kubeconfig", label: "Kubeconfig content", secret: true, area: true },
      { key: "path", label: "Or a file path on the server" }, { key: "context", label: "Only this context (optional)" },
    ],
  },
};

function Screen() {
  const [provider, setProvider] = React.useState("aws");
  const [method, setMethod] = React.useState("");
  const [connections, setConnections] = React.useState<any[]>([]);
  const [clusters, setClusters] = React.useState<Cluster[]>([]);
  const [message, setMessage] = React.useState("");
  const [error, setError] = React.useState("");
  const [busy, setBusy] = React.useState("");
  const [checks, setChecks] = React.useState<{ id: string; list: any[] } | null>(null);
  const p = PROVIDERS[provider];
  const chosen = method || p.method?.[0][0];

  const reload = React.useCallback(() => {
    api<any[]>("/cloud/connections").then(setConnections).catch((e) => setError(e.message));
    api<Cluster[]>("/clusters").then(setClusters).catch(() => {});
  }, []);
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
    const data = Object.fromEntries(new FormData(form)) as Record<string, string>;
    const { name, region = "", ...fields } = data;
    if (p.method) fields.method = chosen!;
    act("connect", async () => {
      const r = await api("/cloud/connect", "POST", { name, provider, region, fields });
      form.reset();
      return r.warning || `Signed in (${r.identity}). ${r.clusters} cluster(s) found. Test each one below.`;
    });
  }

  return (
    <>
      <Notice strong>{error}</Notice>
      <Notice>{message}</Notice>
      <div className="grid gap-5 xl:grid-cols-[minmax(0,26rem)_1fr]">
        <Card>
          <CardTitle>Add a cloud</CardTitle>
          <form onSubmit={connect} className="flex flex-col gap-3" key={provider}>
            <Label>Provider
              <Select value={provider} onChange={(e) => { setProvider(e.target.value); setMethod(""); }}>
                {Object.entries(PROVIDERS).map(([k, v]) => <option key={k} value={k}>{v.name}</option>)}
              </Select>
            </Label>
            <Label>Name<Input name="name" required placeholder="Production" /></Label>
            {p.region && <Label>{p.region}<Input name="region" required={provider === "aws" || provider === "oci"} /></Label>}
            {p.method && (
              <Label>Sign-in method
                <Select value={chosen} onChange={(e) => setMethod(e.target.value)}>
                  {p.method.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
                </Select>
              </Label>
            )}
            {p.fields.filter((f) => !f.when || f.when.includes(chosen!)).map((f) => (
              <Label key={f.key}>{f.label}
                {f.area ? <Textarea name={f.key} className="font-mono text-xs" spellCheck={false} /> : <Input name={f.key} type={f.secret ? "password" : "text"} autoComplete="off" />}
              </Label>
            ))}
            <p className="text-xs text-muted-foreground">{p.note} Secrets are stored encrypted.</p>
            <Button type="submit" disabled={busy === "connect"}>{busy === "connect" ? "Signing in…" : "Connect"}</Button>
          </form>
        </Card>
        <div className="flex min-w-0 flex-col gap-5">
          <Card>
            <CardTitle>Connections</CardTitle>
            <Table>
              <thead><tr><Th>Name</Th><Th>Provider</Th><Th>Account</Th><Th /></tr></thead>
              <tbody>
                {connections.map((c) => (
                  <tr key={c.id}>
                    <Td>{c.name}</Td><Td>{c.provider.toUpperCase()}</Td><Td className="max-w-64 text-xs break-all">{c.account_identifier}</Td>
                    <Td className="text-right whitespace-nowrap">
                      <Button size="sm" variant="ghost" onClick={() => act(c.id, async () => `${(await api(`/cloud/connections/${c.id}/discover`, "POST")).clusters} cluster(s) found.`)}>Find clusters</Button>
                      <Button size="sm" variant="ghost" onClick={() => confirm(`Delete ${c.name} and its saved pod settings?`) && act(c.id, async () => { await api(`/cloud/connections/${c.id}`, "DELETE"); return "Deleted."; })}>Delete</Button>
                    </Td>
                  </tr>
                ))}
              </tbody>
            </Table>
            {!connections.length && <p className="mt-2 text-sm text-muted-foreground">No cloud connected yet.</p>}
          </Card>
          <Card>
            <CardTitle>Clusters</CardTitle>
            <Table>
              <thead><tr><Th>Cluster</Th><Th>Cloud</Th><Th>Status</Th><Th /></tr></thead>
              <tbody>
                {clusters.map((c) => (
                  <tr key={c.id}>
                    <Td>{c.cluster_name}</Td><Td>{c.connection}</Td>
                    <Td><Badge variant={c.connection_status === "connected" ? "default" : c.connection_status === "failed" ? "outline" : "muted"}>{c.connection_status === "discovered" ? "not tested" : c.connection_status}</Badge></Td>
                    <Td className="text-right">
                      <Button size="sm" variant="outline" disabled={busy === c.id} onClick={() => act(c.id, async () => {
                        const r = await api("/cluster/test-connection", "POST", { cluster_id: c.id });
                        setChecks({ id: c.cluster_name, list: r.checks });
                        return r.connected ? `${c.cluster_name} is connected.` : `${c.cluster_name} is not connected. See the checks below.`;
                      })}>Test connection</Button>
                    </Td>
                  </tr>
                ))}
              </tbody>
            </Table>
            {checks && (
              <ul className="mt-3 space-y-2 border-t pt-3 text-sm">
                <li className="font-medium">Checks for {checks.id}</li>
                {checks.list.map((c) => (
                  <li key={c.name} className="flex flex-wrap items-center gap-2"><Badge variant={c.ok ? "outline" : "default"}>{c.ok ? "OK" : "Failed"}</Badge>{c.name}<span className="break-all text-muted-foreground">{c.message}</span></li>
                ))}
              </ul>
            )}
          </Card>
        </div>
      </div>
    </>
  );
}

export default function Page() {
  return <Shell title="Clouds"><Screen /></Shell>;
}
