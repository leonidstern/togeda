// A project's page, with preview tags for chat apps (../../cards.ts).
import { projectLink, type Env } from "../../cards";

export const onRequestGet = (ctx: { request: Request; env: Env }) => projectLink(ctx);
