import { PHASE_DEVELOPMENT_SERVER } from "next/constants.js";

/** Built as static files that the Rust backend serves. In development, /api goes to the backend. */
export default function config(phase) {
  if (phase === PHASE_DEVELOPMENT_SERVER) {
    return {
      trailingSlash: true,
      skipTrailingSlashRedirect: true,
      async rewrites() {
        return [{ source: "/api/:path*", destination: "http://127.0.0.1:8080/api/:path*" }];
      },
    };
  }
  return { output: "export", trailingSlash: true };
}
