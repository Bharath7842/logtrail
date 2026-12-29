"use client";
import * as React from "react";

export default function Home() {
  React.useEffect(() => {
    window.location.replace("/projects/");
  }, []);
  return null;
}
