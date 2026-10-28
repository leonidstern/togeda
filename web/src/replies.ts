// What the api (services/api) and the relay send back, checked before the
// page uses it (Leo 2026-10-27: Zod at the browser's trust boundaries). A
// reply that doesn't match fails like a network error instead of leaving
// undefined values around the page.

import * as z from "zod/mini";

/** A display string the server may leave null. */
const text = z.pipe(z.nullable(z.string()), z.transform((v) => v ?? ""));
const role = z.enum(["owner", "editor", "commenter", "viewer"]);

/** allowed: may make projects (the waitlist, services/api/src/waitlist.rs);
    an api from before the waitlist leaves both out. */
export const meReply = z.object({
  id: z.string(), email: text, name: text,
  allowed: z._default(z.boolean(), true), admin: z._default(z.boolean(), false),
});

export const waitlistReply = z.object({
  people: z.array(z.object({
    email: z.string(), joinedAt: z.number(), source: z.string(), letInAt: z.nullable(z.number()), account: z.boolean(),
  })),
  admins: z.array(z.string()),
});

export const reviewsReply = z.object({
  reviews: z.array(z.object({
    id: z.number(), at: z.number(), stars: z.nullable(z.number()), body: z.string(), name: z.string(), email: z.string(), project: z.nullable(z.string()),
  })),
});

export const projectInfoReply = z.object({
  id: z.string(), name: text, owner: z.string(), role, me: z.nullable(z.string()),
  people: z.array(z.object({ id: z.string(), name: text, email: text, role: z.string() })),
  invites: z.optional(z.array(z.object({ email: z.string(), role: z.string() }))),
  link: z.optional(z.object({ mode: z.enum(["off", "view", "comment", "edit"]), token: z.nullable(z.string()) })),
});

export const versionsReply = z.object({
  versions: z.array(z.object({
    id: z.string(), kind: z.enum(["auto", "named", "restore"]), name: z.nullable(z.string()), note: z.nullable(z.string()),
    summary: text, at: z.number(), authors: z.array(text),
  })),
});

export const projectsReply = z.object({
  projects: z.array(z.object({
    id: z.string(), name: text, editedAt: z.number(), trashedAt: z.nullable(z.number()),
    role: z.string(), owner: text, people: z.array(text),
  })),
});

/** What I've read in the comments doc: thread id (or "*") to a time in ms. */
export const commentReadsReply = z.object({ reads: z.record(z.string(), z.number()) });

export const createdReply = z.object({ id: z.string() });
export const inviteReply = z.object({ status: z.string() });
export const appCodeReply = z.object({ code: z.string() });

export const blobCheckReply = z.object({
  files: z.record(z.string(), z.discriminatedUnion("action", [
    z.object({ action: z.literal("have") }),
    z.object({ action: z.literal("refused"), reason: z.string() }),
    z.object({
      action: z.literal("upload"), upload: z.string(), token: z.string(), size: z.number(),
      multipart: z.boolean(), partSize: z.number().check(z.positive()),
    }),
  ])),
});
export const blobStatusReply = z.object({
  blobs: z.record(z.string(), z.object({ state: z.string(), holderName: z.nullable(z.string()), error: z.nullable(z.string()) })),
});
export const blobTokensReply = z.object({ expires: z.number(), tokens: z.record(z.string(), z.string()) });

/** A BLOB frame from the relay: media-jobs finished with a hash. */
export const blobFrame = z.object({
  hash: z.string(), state: z.enum(["ready", "invalid", "failed"]), error: z.optional(z.nullable(z.string())),
});

/** Parses a reply, or throws with what didn't match. */
export function checked<S extends z.ZodMiniType>(schema: S, value: unknown, what: string): z.output<S> {
  const r = schema.safeParse(value);
  if (!r.success) { console.warn(what, z.prettifyError(r.error)); throw new Error("Togeda's server sent something unexpected. Reload the page."); }
  return r.data;
}
