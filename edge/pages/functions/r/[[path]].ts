// A reviewer's page, with preview tags for chat apps (../../cards.ts).
import { reviewLink, type Env } from "../../cards";

export const onRequestGet = (ctx: { request: Request; env: Env }) => reviewLink(ctx);
