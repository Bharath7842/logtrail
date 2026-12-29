"use client";
import { Boxes, FolderKanban, ChevronDown, Cloud, FlaskConical, History, KeyRound, LogOut, Replace, Route, Search, Server, Shield, Workflow } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import * as React from "react";
import { api } from "@/lib/api";
import type { User } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Button } from "./ui";

const UserContext = React.createContext<User | null>(null);
export const useUser = () => React.useContext(UserContext)!;

const MAIN = [
  { href: "/projects/", label: "Projects", icon: FolderKanban },
  { href: "/trace/", label: "Trace", icon: Route },
  { href: "/flows/", label: "Flows", icon: Workflow },
  { href: "/connections/", label: "Clusters", icon: Cloud },
  { href: "/servers/", label: "Servers", icon: Server },
  { href: "/history/", label: "History", icon: History },
];
const MORE = [
  { href: "/search/", label: "Advanced search", icon: Search },
  { href: "/pods/", label: "Pods", icon: Boxes },
  { href: "/rules/", label: "Rules", icon: Replace },
  { href: "/mock-test/", label: "Mock test", icon: FlaskConical },
  { href: "/admin/", label: "Users", icon: Shield, admin: true },
  { href: "/account/", label: "Account", icon: KeyRound },
];

export function Shell({ title, children }: { title: string; children: React.ReactNode }) {
  const [user, setUser] = React.useState<User | null>(null);
  const path = usePathname();

  React.useEffect(() => {
    api<User>("/auth/me").then(setUser).catch(() => (window.location.href = "/login/"));
  }, []);

  const [more, setMore] = React.useState<boolean | null>(null);
  const showMore = more ?? MORE.some((n) => n.href === path);
  const link = (n: (typeof MAIN)[number]) => (
    <Link key={n.href} href={n.href} className={cn("flex items-center gap-2 rounded-md px-3 py-2 text-sm font-medium hover:bg-muted", path === n.href && "bg-primary text-primary-foreground hover:bg-primary")}>
      <n.icon className="size-4" /> {n.label}
    </Link>
  );

  if (!user) return <div className="p-8 text-sm text-muted-foreground">Loading…</div>;

  return (
    <UserContext.Provider value={user}>
      <div className="flex min-h-screen flex-col md:flex-row">
        <aside className="flex shrink-0 flex-wrap items-center gap-1 border-b p-3 md:sticky md:top-0 md:h-screen md:w-52 md:flex-col md:flex-nowrap md:items-stretch md:border-r md:border-b-0">
          <div className="mr-4 px-2 text-lg font-bold tracking-tight md:mb-4">logtrail</div>
          {MAIN.map(link)}
          <button onClick={() => setMore(!showMore)} aria-expanded={showMore} className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-sm font-medium text-muted-foreground hover:bg-muted">
            <ChevronDown className={cn("size-4 transition-transform", !showMore && "-rotate-90")} /> More
          </button>
          {showMore && MORE.filter((n) => !n.admin || user.role === "admin").map(link)}
          <div className="ml-auto flex items-center gap-2 md:mt-auto md:ml-0">
            <span className="truncate px-2 text-xs text-muted-foreground">{user.username} · {user.role === "admin" ? "admin" : "user"}</span>
            <Button variant="ghost" size="icon" aria-label="Sign out" onClick={() => api("/auth/logout", "POST").finally(() => (window.location.href = "/login/"))}>
              <LogOut />
            </Button>
          </div>
        </aside>
        <main className="min-w-0 flex-1 p-4 md:p-8">
          <h1 className="mb-5 text-2xl font-semibold tracking-tight">{title}</h1>
          <div className="flex flex-col gap-5">{children}</div>
        </main>
      </div>
    </UserContext.Provider>
  );
}
