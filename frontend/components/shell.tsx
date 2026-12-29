"use client";
import { Boxes, FolderKanban, Cloud, History, KeyRound, LogOut, Replace, Route, Server, Shield } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import * as React from "react";
import { api } from "@/lib/api";
import type { User } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Logo } from "./logo";
import { Button } from "./ui";

const UserContext = React.createContext<User | null>(null);
export const useUser = () => React.useContext(UserContext)!;

const MAIN = [
  { href: "/trace/", label: "Trace", icon: Route, about: "Follow an ID through a project's pods and log files, step by step." },
  { href: "/projects/", label: "Projects", icon: FolderKanban, about: "Set up once: pods and server log files in order, and a script for each step." },
  { href: "/connections/", label: "Clusters", icon: Cloud, about: "Connect a cluster with its endpoint, CA certificate and a read-only token." },
  { href: "/servers/", label: "Servers", icon: Server, about: "Add a Linux server over SSH and the folders where its logs are." },
  { href: "/history/", label: "History", icon: History, about: "Your recent searches. Open one to see its result again." },
  { href: "/pods/", label: "Pods", icon: Boxes, about: "Every pod of a cluster, with display names and groups." },
  { href: "/rules/", label: "Rules", icon: Replace, about: "Tidy what you see and decide which lines count as errors." },
  { href: "/admin/", label: "Users", icon: Shield, admin: true, about: "Add users and see what happens on this logtrail." },
  { href: "/account/", label: "Account", icon: KeyRound, about: "Change your password." },
] as { href: string; label: string; icon: typeof Route; admin?: boolean; about: string }[];

export function Shell({ title, children, actions }: { title: string; children: React.ReactNode; actions?: React.ReactNode }) {
  const [user, setUser] = React.useState<User | null>(null);
  const path = usePathname();

  React.useEffect(() => {
    api<User>("/auth/me").then(setUser).catch(() => (window.location.href = "/login/"));
  }, []);

  const here = MAIN.find((n) => n.href === path);
  const link = (n: (typeof MAIN)[number]) => {
    const active = path === n.href;
    return (
      <Link key={n.href} href={n.href} aria-current={active ? "page" : undefined}
        className={cn("group relative flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium text-muted-foreground transition-all hover:bg-muted hover:text-foreground",
          active && "bg-primary text-primary-foreground shadow-sm hover:bg-primary hover:text-primary-foreground")}>
                <n.icon className={cn("size-4 transition-transform group-hover:scale-110", active ? "text-primary-foreground" : "text-muted-foreground group-hover:text-foreground")} /> {n.label}
      </Link>
    );
  };

  if (!user) return <div className="flex min-h-screen items-center justify-center text-sm text-muted-foreground"><span className="size-5 animate-spin rounded-full border-2 border-primary border-t-transparent" /></div>;

  return (
    <UserContext.Provider value={user}>
      <div className="flex min-h-screen flex-col md:flex-row">
        <aside className="flex shrink-0 flex-wrap items-center gap-1 border-b bg-background p-3 md:border-r md:border-b-0 md:sticky md:top-0 md:h-screen md:w-52 md:flex-col md:flex-nowrap md:items-stretch">
          <div className="mr-4 px-1 md:mb-5"><Logo /></div>
          {MAIN.filter((n) => !n.admin || user.role === "admin").map(link)}
          <div className="ml-auto flex items-center gap-2 rounded-xl md:mt-auto md:ml-0 md:border md:bg-muted/50 md:p-2" data-testid="who">
            <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-foreground text-sm font-semibold text-background uppercase">{user.username.slice(0, 1)}</span>
            <span className="hidden min-w-0 flex-1 md:block">
              <span className="block truncate text-sm font-medium text-foreground" title={user.username}>{user.username}</span>
              <span className="block text-xs text-muted-foreground">{user.role === "admin" ? "Admin" : "User"}</span>
            </span>
            <Button variant="ghost" size="icon" aria-label="Sign out" title="Sign out" className="text-muted-foreground hover:bg-background hover:text-foreground"
              onClick={() => api("/auth/logout", "POST").finally(() => (window.location.href = "/login/"))}>
              <LogOut />
            </Button>
          </div>
        </aside>
        <main className="min-w-0 flex-1 p-3 md:px-7 md:py-6">
          <div className="mb-4 flex flex-wrap items-end gap-3">
            <div className="min-w-0 flex-1">
              <h1 className="flex items-center gap-2 text-2xl font-semibold tracking-tight">
                {here && <span className="flex size-8 items-center justify-center rounded-lg bg-muted text-foreground"><here.icon className="size-4" /></span>}
                {title}
              </h1>
              {here && <p className="mt-1 text-sm text-muted-foreground">{here.about}</p>}
            </div>
            {actions}
          </div>
          <div className="flex flex-col gap-4">{children}</div>
        </main>
      </div>
    </UserContext.Provider>
  );
}
