"use client";
import { CalendarClock, ChevronLeft, ChevronRight } from "lucide-react";
import * as React from "react";
import { cn } from "@/lib/utils";
import { Button, Select } from "./ui";

const two = (n: number) => String(n).padStart(2, "0");
const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/** Picks a UTC date and time ("2026-12-29T17:36"). Nothing changes until OK is pressed. */
export function DateTimePicker({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [open, setOpen] = React.useState(false);
  const [draft, setDraft] = React.useState(value);
  /** The month on screen, as its first day. */
  const [month, setMonth] = React.useState(new Date(0));
  const box = React.useRef<HTMLDivElement>(null);
  const [day, clock = "00:00"] = draft.split("T");
  const [hour, minute] = clock.split(":");

  const show = (v: string) => {
    const d = new Date(`${v}:00Z`);
    setDraft(v);
    setMonth(new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1)));
  };
  const start = () => { show(value || new Date().toISOString().slice(0, 16)); setOpen(true); };
  const ok = () => { onChange(draft); setOpen(false); };

  React.useEffect(() => {
    if (!open) return;
    const outside = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", outside);
    document.addEventListener("keydown", esc);
    return () => { document.removeEventListener("mousedown", outside); document.removeEventListener("keydown", esc); };
  }, [open]);

  const y = month.getUTCFullYear(), m = month.getUTCMonth();
  // Weeks start on Monday.
  const blanks = (month.getUTCDay() + 6) % 7;
  const days = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
  const today = new Date().toISOString().slice(0, 10);
  const move = (by: number) => setMonth(new Date(Date.UTC(y, m + by, 1)));

  return (
    <div className="relative" ref={box}>
      <Button variant="outline" className="w-full justify-start px-3 font-normal" onClick={() => (open ? setOpen(false) : start())} aria-haspopup="dialog" aria-expanded={open} data-testid="when">
        <CalendarClock className="text-muted-foreground" /> {value.replace("T", " ")}
      </Button>
      {open && (
        <div role="dialog" aria-label="Date and time (UTC)" className="absolute top-full left-0 z-20 mt-1 w-72 rounded-xl border bg-background p-3 shadow-lg"
          onKeyDown={(e) => { if (e.key === "Enter" && (e.target as HTMLElement).tagName !== "BUTTON") { e.preventDefault(); ok(); } }}>
          <div className="mb-2 flex items-center">
            <Button variant="ghost" size="icon" aria-label="Month before" onClick={() => move(-1)}><ChevronLeft /></Button>
            <span className="flex-1 text-center text-sm font-medium">{MONTHS[m]} {y}</span>
            <Button variant="ghost" size="icon" aria-label="Next month" onClick={() => move(1)}><ChevronRight /></Button>
          </div>
          <div className="grid grid-cols-7 text-center text-xs">
            {["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map((d) => <span key={d} className="py-1 text-muted-foreground">{d}</span>)}
            {Array.from({ length: blanks }, (_, i) => <span key={`b${i}`} />)}
            {Array.from({ length: days }, (_, i) => {
              const d = `${y}-${two(m + 1)}-${two(i + 1)}`;
              return (
                <button key={d} type="button" aria-pressed={d === day} aria-label={`${i + 1} ${MONTHS[m]} ${y}`} onClick={() => setDraft(`${d}T${clock}`)}
                  className={cn("h-8 cursor-pointer rounded-md text-sm hover:bg-muted", d === today && "font-semibold underline underline-offset-4", d === day && "bg-primary text-primary-foreground hover:bg-primary")}>{i + 1}</button>
              );
            })}
          </div>
          <div className="mt-2 flex items-center gap-2 border-t pt-3 text-sm">
            <span className="flex-1 text-muted-foreground">Time (UTC)</span>
            <Select aria-label="Hour" className="w-16" value={hour} onChange={(e) => setDraft(`${day}T${e.target.value}:${minute}`)}>
              {Array.from({ length: 24 }, (_, i) => <option key={i}>{two(i)}</option>)}
            </Select>
            :
            <Select aria-label="Minute" className="w-16" value={minute} onChange={(e) => setDraft(`${day}T${hour}:${e.target.value}`)}>
              {Array.from({ length: 60 }, (_, i) => <option key={i}>{two(i)}</option>)}
            </Select>
          </div>
          <div className="mt-3 flex items-center gap-2">
            <Button variant="ghost" size="sm" onClick={() => show(new Date().toISOString().slice(0, 16))}>Now</Button>
            <Button variant="outline" size="sm" className="ml-auto" onClick={() => setOpen(false)}>Cancel</Button>
            <Button size="sm" onClick={ok}>OK</Button>
          </div>
        </div>
      )}
    </div>
  );
}
