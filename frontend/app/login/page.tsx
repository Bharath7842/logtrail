"use client";
import * as React from "react";
import { Button, Card, Input, Label, Notice } from "@/components/ui";
import { api } from "@/lib/api";

export default function Login() {
  const [error, setError] = React.useState("");
  const [busy, setBusy] = React.useState(false);

  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = new FormData(e.currentTarget);
    setBusy(true);
    setError("");
    try {
      await api("/auth/login", "POST", { username: form.get("username"), password: form.get("password") });
      window.location.href = "/projects/";
    } catch (err: any) {
      setError(err.message);
      setBusy(false);
    }
  }

  return (
    <main className="flex min-h-screen items-center justify-center p-4">
      <Card className="w-full max-w-sm">
        <h1 className="text-2xl font-bold tracking-tight">logtrail</h1>
        <p className="mb-5 text-sm text-muted-foreground">Follow one ID across your logs.</p>
        <form onSubmit={submit} className="flex flex-col gap-4">
          <Label>User name<Input name="username" autoComplete="username" required /></Label>
          <Label>Password<Input name="password" type="password" autoComplete="current-password" required /></Label>
          <Notice strong>{error}</Notice>
          <Button type="submit" disabled={busy}>{busy ? "Signing in…" : "Sign in"}</Button>
        </form>
      </Card>
    </main>
  );
}
