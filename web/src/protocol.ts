/**
 * What this page and the services must agree on: services/common/src/lib.rs
 * PROTOCOL. Bump both together when an open page can no longer work with the
 * new services; older pages are then turned away and show "Reload to keep
 * working" (./update.ts). Also written into /version.json (vite.config.ts).
 */
export const PROTOCOL = 4;
