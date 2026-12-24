"use client";
import * as React from "react";
import { Shell } from "@/components/shell";
import { Button, Card, Input, Label, Notice } from "@/components/ui";
import { api } from "@/lib/api";

function Screen() {
  const [message, setMessage] = React.useState("");
  const [error, setError] = React.useState("");

  async function save(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const d = Object.fromEntries(new FormData(form));
    setMessage(""); setError("");
    try {
      await api("/auth/password", "POST", d);
      form.reset();
      setMessage("Password changed.");
    } catch (err: any) {
      setError(err.message);
    }
  }

  return (
    <Card className="max-w-sm">
      <form onSubmit={save} className="flex flex-col gap-3">
        <Label>Current password<Input name="current" type="password" autoComplete="current-password" required /></Label>
        <Label>New password (10 or more characters)<Input name="new" type="password" autoComplete="new-password" minLength={10} required /></Label>
        <Notice strong>{error}</Notice>
        <Notice>{message}</Notice>
        <Button type="submit">Change password</Button>
      </form>
    </Card>
  );
}

export default function Page() {
  return <Shell title="Account"><Screen /></Shell>;
}
