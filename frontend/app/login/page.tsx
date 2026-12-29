"use client";
import { ArrowRight, ListOrdered, MessageSquareText, Siren } from "lucide-react";
import * as React from "react";
import { Logo } from "@/components/logo";
import { TraceArt } from "@/components/trace-art";
import { Button, Input, Label, Notice } from "@/components/ui";
import { api } from "@/lib/api";

const POINTS = [
  { icon: ListOrdered, text: "Every step in your order, pod by pod" },
  { icon: MessageSquareText, text: "A plain sentence for each step" },
  { icon: Siren, text: "See where it stopped or failed" },
];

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
      window.location.href = "/trace/";
    } catch (err: any) {
      setError(err.message);
      setBusy(false);
    }
  }

  return (
    <main className="grid min-h-screen bg-background lg:grid-cols-[minmax(0,5fr)_minmax(0,6fr)]">
      <section className="flex flex-col justify-between p-6 sm:p-10">
        <Logo />
        <div className="mx-auto w-full max-w-sm animate-rise py-10">
          <h1 className="text-3xl font-semibold tracking-tight">Welcome back</h1>
          <p className="mt-2 mb-8 text-sm text-muted-foreground">Sign in to trace an ID across your pods.</p>
          <form onSubmit={submit} className="flex flex-col gap-4">
            <Label>User name<Input name="username" autoComplete="username" required className="h-11" autoFocus /></Label>
            <Label>Password<Input name="password" type="password" autoComplete="current-password" required className="h-11" /></Label>
            <Notice strong>{error}</Notice>
            <Button type="submit" disabled={busy} className="group h-11 bg-gradient-to-r from-indigo-600 to-violet-600">
              {busy ? "Signing in…" : <>Sign in <ArrowRight className="transition-transform group-hover:translate-x-1" /></>}
            </Button>
          </form>
        </div>
        <p className="text-xs text-muted-foreground">Read-only access to your clusters. Nothing in your pods is changed.</p>
      </section>
      <section className="relative hidden overflow-hidden bg-slate-950 lg:flex lg:flex-col lg:items-center lg:justify-center lg:p-10">
        <div className="pointer-events-none absolute -top-32 -right-24 size-[28rem] rounded-full bg-indigo-600/30 blur-3xl" />
        <div className="pointer-events-none absolute -bottom-40 -left-24 size-[26rem] rounded-full bg-fuchsia-600/20 blur-3xl" />
        <div className="pointer-events-none absolute inset-0 bg-[linear-gradient(rgba(255,255,255,0.04)_1px,transparent_1px),linear-gradient(90deg,rgba(255,255,255,0.04)_1px,transparent_1px)] bg-[size:32px_32px]" />
        <div className="relative w-full max-w-lg">
          <h2 className="text-3xl font-semibold tracking-tight text-white">Follow one ID through <span className="bg-gradient-to-r from-indigo-300 to-fuchsia-300 bg-clip-text text-transparent">every pod</span>.</h2>
          <p className="mt-2 text-sm text-slate-400">logtrail reads the logs of each pod and shows how a request moved, hop by hop.</p>
          <div className="my-6"><TraceArt /></div>
          <ul className="grid gap-2 sm:grid-cols-3">
            {POINTS.map((p) => (
              <li key={p.text} className="flex items-start gap-2 rounded-xl border border-white/10 bg-white/5 p-3 text-xs text-slate-300 backdrop-blur transition-colors hover:border-indigo-400/40 hover:bg-white/10">
                <p.icon className="size-4 shrink-0 text-indigo-300" /> {p.text}
              </li>
            ))}
          </ul>
        </div>
      </section>
    </main>
  );
}
