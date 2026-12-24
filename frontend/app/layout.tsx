import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = { title: "logtrail", description: "Follow one ID across your logs" };

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
