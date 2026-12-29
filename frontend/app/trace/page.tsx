"use client";
import * as React from "react";

/** Trace is part of Projects now; old links land there (a saved result opens in full results). */
export default function Page() {
  React.useEffect(() => {
    const result = new URLSearchParams(window.location.search).get("result");
    window.location.replace(result ? `/search/?result=${encodeURIComponent(result)}` : "/projects/");
  }, []);
  return <p className="p-8 text-sm text-muted-foreground">Opening Projects…</p>;
}
