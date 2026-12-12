import type { NextConfig } from "next";

const dev = process.env.NODE_ENV !== "production";

/**
 * Content-Security-Policy. Scripts and styles need 'unsafe-inline': with Cache Components
 * the static shell is prerendered, so per-request nonces cannot reach its inline scripts.
 * Everything else is locked to this site; images also from GitHub (avatars, attachments
 * in descriptions and comments), and nobody may frame the dashboard.
 */
const csp = [
  "default-src 'self'",
  `script-src 'self' 'unsafe-inline'${dev ? " 'unsafe-eval'" : ""}`,
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data: blob: https://*.githubusercontent.com https://github.com",
  "media-src 'self' https://*.githubusercontent.com https://github.com",
  "font-src 'self'",
  "connect-src 'self'",
  "object-src 'none'",
  "base-uri 'self'",
  "form-action 'self'",
  "frame-ancestors 'none'",
  ...(dev ? [] : ["upgrade-insecure-requests"]),
].join("; ");

const securityHeaders = [
  { key: "Content-Security-Policy", value: csp },
  { key: "X-Content-Type-Options", value: "nosniff" },
  { key: "X-Frame-Options", value: "DENY" },
  { key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
  { key: "Permissions-Policy", value: "camera=(), microphone=(), geolocation=(), payment=(), usb=()" },
  { key: "Cross-Origin-Opener-Policy", value: "same-origin" },
  ...(dev ? [] : [{ key: "Strict-Transport-Security", value: "max-age=63072000; includeSubDomains" }]),
];

const nextConfig: NextConfig = {
  ...(process.env.GITBOARD_BUILD_DESKTOP === "1" && { output: "standalone" }),
  cacheComponents: true,
  partialPrefetching: true,
  poweredByHeader: false,
  async headers() {
    return [{ source: "/:path*", headers: securityHeaders }];
  },
  experimental: {
    // Behind a reverse proxy whose public host differs from the forwarded one (comma separated).
    serverActions: process.env.ALLOWED_ORIGINS
      ? { allowedOrigins: process.env.ALLOWED_ORIGINS.split(",").map((o) => o.trim()) }
      : undefined,
  },
};

export default nextConfig;
