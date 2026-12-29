"use client";
/* shadcn/ui components (MIT), trimmed to what the app uses. */
import * as CheckboxPrimitive from "@radix-ui/react-checkbox";
import { Slot } from "@radix-ui/react-slot";
import * as SwitchPrimitive from "@radix-ui/react-switch";
import * as TabsPrimitive from "@radix-ui/react-tabs";
import { cva, type VariantProps } from "class-variance-authority";
import { Check } from "lucide-react";
import * as React from "react";
import { cn } from "@/lib/utils";

const buttonVariants = cva(
  "inline-flex shrink-0 items-center justify-center gap-2 whitespace-nowrap rounded-lg text-sm font-medium transition-all duration-150 outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:opacity-50 cursor-pointer [&_svg]:size-4",
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground shadow-sm shadow-primary/30 hover:bg-primary/90 hover:shadow-md hover:shadow-primary/30 active:scale-[0.98]",
        outline: "border bg-background shadow-xs hover:border-primary/40 hover:bg-primary/5 hover:text-primary active:scale-[0.98]",
        ghost: "hover:bg-primary/5 hover:text-primary",
        link: "text-primary underline-offset-4 hover:underline",
      },
      size: { default: "h-9 px-4", sm: "h-8 px-3", icon: "size-8" },
    },
    defaultVariants: { variant: "default", size: "default" },
  },
);

export function Button({ className, variant, size, asChild, ...props }: React.ComponentProps<"button"> & VariantProps<typeof buttonVariants> & { asChild?: boolean }) {
  const Comp = asChild ? Slot : "button";
  return <Comp type={asChild ? undefined : "button"} className={cn(buttonVariants({ variant, size }), className)} {...props} />;
}

const field = "w-full min-w-0 rounded-lg border bg-background px-3 text-sm shadow-xs outline-none transition-colors hover:border-primary/40 focus-visible:border-primary focus-visible:ring-3 focus-visible:ring-ring/20 placeholder:text-muted-foreground disabled:opacity-50";

export function Input({ className, ...props }: React.ComponentProps<"input">) {
  return <input className={cn(field, "h-9", className)} {...props} />;
}
export function Textarea({ className, ...props }: React.ComponentProps<"textarea">) {
  return <textarea className={cn(field, "min-h-20 py-2", className)} {...props} />;
}
export function Select({ className, ...props }: React.ComponentProps<"select">) {
  return <select className={cn(field, "h-9 px-2", className)} {...props} />;
}
export function Label({ className, children, ...props }: React.ComponentProps<"label">) {
  return (
    <label className={cn("flex flex-col gap-1.5 text-sm font-medium", className)} {...props}>
      {children}
    </label>
  );
}

export function Card({ className, ...props }: React.ComponentProps<"div">) {
  return <div className={cn("animate-rise rounded-2xl border border-border/70 bg-background p-5 shadow-[0_1px_2px_rgba(16,16,40,0.04),0_8px_24px_-12px_rgba(16,16,40,0.08)]", className)} {...props} />;
}
export function CardTitle({ className, ...props }: React.ComponentProps<"h2">) {
  return <h2 className={cn("mb-3 text-base font-semibold tracking-tight", className)} {...props} />;
}

export type BadgeVariant = "default" | "outline" | "muted" | "danger" | "warning" | "success";
export function Badge({ className, variant = "outline", ...props }: React.ComponentProps<"span"> & { variant?: BadgeVariant }) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 whitespace-nowrap rounded-full border px-2 py-0.5 text-xs font-medium [&_svg]:size-3",
        variant === "default" && "border-primary/20 bg-primary/10 text-primary",
        variant === "muted" && "border-dashed text-muted-foreground",
        variant === "danger" && "border-danger/25 bg-danger/10 text-danger",
        variant === "warning" && "border-warning/25 bg-warning/10 text-warning",
        variant === "success" && "border-success/25 bg-success/10 text-success",
        className,
      )}
      {...props}
    />
  );
}

export function Checkbox({ className, ...props }: React.ComponentProps<typeof CheckboxPrimitive.Root>) {
  return (
    <CheckboxPrimitive.Root className={cn("flex size-4 shrink-0 items-center justify-center rounded border border-muted-foreground/50 data-[state=checked]:border-primary data-[state=checked]:bg-primary data-[state=checked]:text-primary-foreground", className)} {...props}>
      <CheckboxPrimitive.Indicator>
        <Check className="size-3" />
      </CheckboxPrimitive.Indicator>
    </CheckboxPrimitive.Root>
  );
}
export function CheckRow({ label, checked, onChange }: { label: React.ReactNode; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="flex cursor-pointer items-center gap-2 text-sm">
      <Checkbox checked={checked} onCheckedChange={(v) => onChange(v === true)} />
      <span className="min-w-0 break-all">{label}</span>
    </label>
  );
}

export function Switch({ className, ...props }: React.ComponentProps<typeof SwitchPrimitive.Root>) {
  return (
    <SwitchPrimitive.Root className={cn("inline-flex h-5 w-9 shrink-0 items-center rounded-full bg-border data-[state=checked]:bg-primary", className)} {...props}>
      <SwitchPrimitive.Thumb className="block size-4 translate-x-0.5 rounded-full bg-background shadow transition-transform data-[state=checked]:translate-x-4" />
    </SwitchPrimitive.Root>
  );
}

export const Tabs = TabsPrimitive.Root;
export function TabsList({ className, ...props }: React.ComponentProps<typeof TabsPrimitive.List>) {
  return <TabsPrimitive.List className={cn("inline-flex flex-wrap gap-1 rounded-lg bg-muted p-1", className)} {...props} />;
}
export function TabsTrigger({ className, ...props }: React.ComponentProps<typeof TabsPrimitive.Trigger>) {
  return <TabsPrimitive.Trigger className={cn("cursor-pointer rounded-md px-3 py-1 text-sm font-medium text-muted-foreground transition-colors hover:text-foreground data-[state=active]:bg-background data-[state=active]:text-primary data-[state=active]:shadow-xs", className)} {...props} />;
}
export const TabsContent = TabsPrimitive.Content;

export function Table({ children, className }: { children: React.ReactNode; className?: string }) {
  return (
    <div className="w-full overflow-x-auto">
      <table className={cn("w-full text-sm [&_tbody_tr]:transition-colors [&_tbody_tr:hover]:bg-primary/[0.03]", className)}>{children}</table>
    </div>
  );
}
export function Th({ className, ...props }: React.ComponentProps<"th">) {
  return <th className={cn("h-9 border-b bg-muted/50 px-2 text-left align-middle text-[11px] font-semibold tracking-wide text-muted-foreground uppercase first:rounded-l-lg last:rounded-r-lg", className)} {...props} />;
}
export function Td({ className, ...props }: React.ComponentProps<"td">) {
  return <td className={cn("border-b px-2 py-2 align-middle", className)} {...props} />;
}

export function Notice({ children, strong }: { children: React.ReactNode; strong?: boolean }) {
  if (!children) return null;
  return <div role={strong ? "alert" : "status"} className={cn("animate-rise rounded-lg border bg-background px-3 py-2 text-sm", strong && "border-danger/30 bg-danger/5 font-medium text-danger")}>{children}</div>;
}
