/**
 * What this page and the services must agree on: crates/wire/src/lib.rs
 * PROTOCOL. Bump both together when an open page can no longer work with the
 * new services; older pages are then turned away and show "Reload to keep
 * working" (./update.ts). Also written into /version.json (vite.config.ts).
 */
export const PROTOCOL = 7;
