"use client";
import * as React from "react";

/** Advanced search is part of Trace now; old links (and saved results) open there. */
export default function Page() {
  React.useEffect(() => {
    const result = new URLSearchParams(window.location.search).get("result");
    window.location.replace(result ? `/trace/?result=${encodeURIComponent(result)}` : "/trace/");
  }, []);
  return <p className="p-8 text-sm text-muted-foreground">Opening Trace…</p>;
}
