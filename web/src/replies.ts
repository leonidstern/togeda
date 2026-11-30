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

export const feedbackReply = z.object({
  feedback: z.array(z.object({
    id: z.number(), at: z.number(), body: z.string(), name: z.string(), email: z.string(), project: z.nullable(z.string()),
    doneAt: z._default(z.nullable(z.number()), null),
    /** What they were doing (trace/trace.ts Bundle), read loosely: the page only shows it. */
    context: z._default(z.nullable(z.record(z.string(), z.unknown())), null),
    fingerprint: z._default(z.nullable(z.string()), null),
    /** Reports with the same fingerprint, this one included. */
    same: z._default(z.number(), 1),
    /** A voice note they recorded: its length and wave (the audio from /v1/feedback/{id}/voice). */
    voice: z._default(z.nullable(z.object({ secs: z.number(), wave: z.string() })), null),
  })),
});

export const projectInfoReply = z.object({
  id: z.string(), name: text, owner: z.string(), role, me: z.nullable(z.string()),
  people: z.array(z.object({ id: z.string(), name: text, email: text, role: z.string() })),
  invites: z.optional(z.array(z.object({ email: z.string(), role: z.string() }))),
  link: z.optional(z.object({ mode: z.enum(["off", "view", "comment", "edit"]), token: z.nullable(z.string()), code: z.optional(z.nullable(z.string())) })),
});

/** The project behind a /p/<song-name>/<code> link (GET /v1/links/<code>). */
export const linkOpenReply = z.object({ project: z.string(), name: text, mode: z.string() });

export const versionsReply = z.object({
  versions: z.array(z.object({
    id: z.string(), kind: z.enum(["auto", "named", "restore"]), name: z.nullable(z.string()), note: z.nullable(z.string()),
    summary: text, at: z.number(), authors: z.array(text),
    /** A mix the Togeda app made of it (B4), which the listen view plays. */
    mix: z.optional(z.boolean()),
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

/** Per file: the server has it, won't take it, or an upload session for the media edge. */
const blobAnswer = z.discriminatedUnion("action", [
  z.object({ action: z.literal("have") }),
  z.object({ action: z.literal("refused"), reason: z.string() }),
  z.object({
    action: z.literal("upload"), upload: z.string(), token: z.string(), size: z.number(),
    multipart: z.boolean(), partSize: z.number().check(z.positive()),
  }),
]);
export const blobCheckReply = z.object({ files: z.record(z.string(), blobAnswer) });
export const blobStatusReply = z.object({
  blobs: z.record(z.string(), z.object({ state: z.string(), holderName: z.nullable(z.string()), error: z.nullable(z.string()),
    /** A quick copy a Mac made, until the file itself is here (cloud upload pick 5). */
    quick: z.catch(z.optional(z.nullable(z.string().check(z.regex(/^[0-9a-f]{64}$/)))), null),
    /** Bytes of the original (Download Originals above 2 GB, cloud upload pick 9). */
    size: z.catch(z.optional(z.number()), undefined) })),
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

// ---------- Send for Review (services/api/src/reviews.rs) ----------

const when = z.nullable(z.number());
/** What the review page draws besides the mix: tempo, and the picture as the project's meta keys hold it. */
const reviewInfo = z.record(z.string(), z.unknown());

export const reviewCreatedReply = z.object({
  id: z.string(), n: z.number(), version: z.nullable(z.string()),
  reviewers: z.array(z.object({ id: z.string(), name: z.string(), token: z.string(), code: z.optional(z.string()) })),
});
/** The newest mix sent for review (GET /v1/projects/<id>/mix), for the listen view (arrange/listen.ts). */
export const newestMixReply = z.object({
  mix: z.nullable(z.object({
    // A named version's mix has no review and no v<n> (B4).
    review: z.nullable(z.string()), n: z.nullable(z.number()), label: text, version: z.nullable(z.string()), hash: z.string(), duration: z.number(),
    peaks: text, info: z.nullable(reviewInfo), cover: z.boolean(), at: z.number(), by: text,
  })),
});
export const reviewersAddedReply = z.object({ reviewers: z.array(z.object({ id: z.string(), name: z.string(), token: z.string(), code: z.optional(z.string()) })) });

/** A voice note on a review comment: the blob's hash, seconds, media type and wave digits (arrange/voice.ts). */
const reviewVoice = z.optional(z.nullable(z.object({ h: z.string(), s: z.number(), t: z.string(), w: z.string() })));
/** A reviewer's pin on the picture (picture pins rec 4): one the page can't read is dropped, not the comment. */
const reviewUnit = z.number().check(z.gte(0), z.lte(1));
const reviewSpot = z.catch(z.optional(z.nullable(z.object({ k: z.literal("spot"), x: reviewUnit, y: reviewUnit, w: reviewUnit, h: reviewUnit }))), null);
/** A reviewer's voice note: the answer to POST /v1/review/<token>/voice, and its check's state. */
export const reviewVoiceReply = blobAnswer;
export const reviewVoiceState = z.object({ state: z.string(), error: z.nullable(z.string()) });

/** The team's list: every review with its people (and their links) and comments. */
export const reviewsReply = z.object({
  reviews: z.array(z.object({
    id: z.string(), n: z.number(), label: text, version: z.nullable(z.string()), mix: z.string(), picture: z.nullable(z.string()),
    info: z.nullable(reviewInfo), start: z.number(), duration: z.number(), times: z.string(), expires: z.number(), at: z.number(), by: text,
    cover: z.optional(z.boolean()),
    reviewers: z.array(z.object({
      // Link and email: for editors only (they send reviews).
      id: z.string(), name: z.string(), email: z.optional(text), off: z.boolean(), opens: z.number(),
      lastOpen: when, token: z.optional(z.string()), code: z.optional(z.string()),
      // A row made for someone an album was sent to: the album's name (its link is the album's).
      album: z.optional(text),
    })),
    comments: z.array(z.object({
      id: z.string(), parent: z.nullable(z.string()), reviewer: z.nullable(z.string()), author: z.nullable(z.string()),
      at: z.nullable(z.number()), until: z.nullable(z.number()), body: z.string(), internal: z.boolean(), voice: reviewVoice, spot: reviewSpot,
      done: z.boolean(), doneBy: z.nullable(z.string()), created: z.number(),
    })),
  })),
});

/** A reviewer's page (GET /v1/review/<token>); an ended link answers only `expired` and who sent it. */
export const reviewViewReply = z.union([
  z.object({ expired: z.literal(true), by: z.nullable(z.string()) }),
  z.object({
    id: z.string(), n: z.number(), label: text, project: text, by: text, mix: z.string(), picture: z.nullable(z.string()),
    info: z.nullable(reviewInfo), start: z.number(), duration: z.number(), times: z.string(), peaks: text, expires: z.number(),
    cover: z.optional(z.boolean()),
    me: z.object({ id: z.string(), name: z.string() }),
    people: z.array(z.object({ id: z.string(), name: z.string() })),
    comments: z.array(z.object({
      id: z.string(), parent: z.nullable(z.string()), reviewer: z.nullable(z.string()), name: text, team: z.boolean(),
      at: z.nullable(z.number()), until: z.nullable(z.number()), body: z.string(), done: z.boolean(), voice: reviewVoice, spot: reviewSpot,
      created: z.number(),
    })),
    newer: z.nullable(z.object({ n: z.number(), label: text, token: z.string(), coded: z.optional(z.boolean()) })),
    media: z.object({ expires: z.number(), mix: z.string(), picture: z.optional(z.string()), voices: z.optional(z.record(z.string(), z.string())) }),
  }),
]);

// ---------- Albums (services/api/src/albums.rs) ----------

export const albumsReply = z.object({
  albums: z.array(z.object({ id: z.string(), name: text, songs: z.array(z.object({ id: z.string(), name: text })) })),
});
export const albumCreatedReply = z.object({ id: z.string() });
const albumSong = z.object({ name: text, n: z.number(), label: text, duration: z.number(), gap: z.number() });
const albumComment = z.object({
  id: z.string(), parent: z.nullable(z.string()), name: text, team: z.boolean(), body: z.string(), done: z.boolean(), created: z.number(),
});
/** What the owner sent: each album review with its songs, reviewers' links and album comments. */
export const albumReviewsReply = z.object({
  reviews: z.array(z.object({
    id: z.string(), n: z.number(), name: text, cover: z.boolean(), expires: z.number(), at: z.number(),
    songs: z.array(z.extend(albumSong, { review: z.string(), project: z.string() })),
    reviewers: z.array(z.object({ id: z.string(), name: z.string(), email: z.nullable(z.string()), off: z.boolean(), opens: z.number(), lastOpen: when, code: z.string() })),
    comments: z.array(z.extend(albumComment, { reviewer: z.nullable(z.string()) })),
  })),
});
export const albumSentReply = z.object({ id: z.string(), n: z.number(), reviewers: z.array(z.object({ id: z.string(), name: z.string(), code: z.string() })) });
/** An album reviewer's page (GET /v1/album/<code>): each song with its own link for them. */
export const albumViewReply = z.union([
  z.object({ expired: z.literal(true), by: z.nullable(z.string()) }),
  z.object({
    id: z.string(), n: z.number(), name: text, cover: z.boolean(), by: text, expires: z.number(),
    me: z.object({ id: z.string(), name: z.string() }),
    songs: z.array(z.extend(albumSong, { token: z.nullable(z.string()) })),
    comments: z.array(albumComment),
  }),
]);
