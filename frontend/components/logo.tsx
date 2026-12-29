import { cn } from "@/lib/utils";

/** The logtrail mark: a path through three hops. */
export function Logo({ className, light }: { className?: string; light?: boolean }) {
  return (
    <span className={cn("flex items-center gap-2 font-bold tracking-tight", className)}>
      <span className="flex size-8 items-center justify-center rounded-xl bg-foreground shadow-md">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" className="size-5 text-background" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
          <circle cx="5" cy="6" r="2" /><circle cx="19" cy="12" r="2" /><circle cx="7" cy="19" r="2" />
          <path d="M7 6h6a4 4 0 0 1 4 4M17 14a4 4 0 0 1-4 4H9" />
        </svg>
      </span>
      <span className={cn("text-lg", light && "text-white")}>logtrail</span>
    </span>
  );
}
