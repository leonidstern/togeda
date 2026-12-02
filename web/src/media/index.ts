// What the browser pages need of the project's audio: the listen view streams one mix, and a comment's voice note
// goes up and comes back. (The audio pipeline that decoded, cached and uploaded a project's files went with the web
// editor; the Togeda app does that now.)
//
//   streamUrl(hash)               an address the browser's own <audio> can stream a file from.
//   fetchBlob(hash, progress)     a verified file from the media store, its bytes checked against the hash.
//   uploadFile(blob, hash, kind)  claims, uploads and waits until media-jobs has checked a voice note.

import type * as z from "zod/mini";
import { blobCheckReply, blobStatusReply, blobTokensReply, checked } from "../replies";
import { uploadBlob } from "./upload";

export interface MediaOptions {
  /** REST api base, e.g. https://api.example (no trailing slash). */
  api: string;
  /** Media edge base (CD-83). */
  media: string;
  project: string;
  /** Auth headers for the api: Authorization or, in dev, X-Dev-User. */
  auth(): Promise<Record<string, string>>;
}

const POLL_MS = 2000;

export class MediaPipeline {
  private tokens = new Map<string, { token: string; expires: number }>();

  constructor(private opts: MediaOptions) {}

  private async api<S extends z.ZodMiniType>(path: string, body: unknown, schema?: S): Promise<z.output<S>> {
    const res = await fetch(`${this.opts.api}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json", ...(await this.opts.auth()) },
      body: JSON.stringify(body),
    });
    if (!res.ok) throw new Error(`${path}: ${res.status}`);
    return schema ? checked(schema, await res.json(), path) : undefined as z.output<S>;
  }

  /**
   * A comment's voice note: claims the bytes as that kind, uploads them and waits until media-jobs has checked them,
   * so collaborators can fetch the file as soon as the comment names it. Throws with the reason.
   */
  async uploadFile(blob: Blob, hash: string, kind: "voice", onProgress: (done: number) => void): Promise<void> {
    const check = await this.api("/v1/blobs/check", { project: this.opts.project, files: [{ hash, size: blob.size, kind }] }, blobCheckReply);
    const a = check.files[hash];
    if (!a || a.action === "refused") throw new Error(a?.reason ?? "refused");
    if (a.action === "upload") {
      await uploadBlob(this.opts.media, blob, a, onProgress);
      await this.api(`/v1/blobs/${hash}/complete`, { upload: a.upload });
      const t0 = Date.now();
      for (;;) {
        const b = (await this.api("/v1/blobs/status", { project: this.opts.project, hashes: [hash] }, blobStatusReply).catch(() => null))?.blobs[hash];
        if (b?.state === "ready") break;
        if (b?.state === "failed" || b?.state === "invalid") throw new Error(b.error ?? b.state);
        if (Date.now() - t0 > 15 * 60e3) throw new Error("the server took too long to check it");
        await new Promise((ok) => setTimeout(ok, POLL_MS));
      }
    }
    onProgress(1);
  }

  /** A verified file from the media store, with progress (0..1). Null if it can't be had (yet). */
  async fetchBlob(hash: string, onProgress: (done: number) => void, type = ""): Promise<Blob | null> {
    const res = await this.download(hash).catch(() => null);
    if (!res?.body) return null;
    const total = Number(res.headers.get("Content-Length") ?? 0);
    const parts: Uint8Array[] = [];
    let got = 0;
    const reader = res.body.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      parts.push(value);
      got += value.byteLength;
      if (total) onProgress(Math.min(1, got / total));
    }
    // What comes from the server is checked before anyone plays it (security review 2026-11-09).
    const blob = new Blob(parts as BlobPart[], { type });
    const d = new Uint8Array(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer()));
    return [...d].map((b) => b.toString(16).padStart(2, "0")).join("") === hash ? blob : null;
  }

  /** An address the browser's own <audio> can stream `hash` from (the listen view's mix); null without access. */
  async streamUrl(hash: string): Promise<string | null> {
    const token = await this.token(hash);
    return token ? `${this.opts.media}/${hash}?t=${encodeURIComponent(token)}` : null;
  }

  private async token(hash: string): Promise<string | null> {
    const t = this.tokens.get(hash);
    if (t && t.expires * 1000 > Date.now() + 60_000) return t.token;
    const r = await this.api("/v1/blobs/tokens", { project: this.opts.project, hashes: [hash] }, blobTokensReply);
    for (const [h, token] of Object.entries(r.tokens)) this.tokens.set(h, { token, expires: r.expires });
    return this.tokens.get(hash)?.token ?? null;
  }

  private async download(hash: string): Promise<Response | null> {
    const token = await this.token(hash);
    if (!token) return null;
    const res = await fetch(`${this.opts.media}/${hash}`, { headers: { "X-Media-Token": token } });
    return res.ok ? res : null;
  }
}
