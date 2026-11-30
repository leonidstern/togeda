// Error codes for togeda --json (Leo 2026-11-30, the Plan row's CLI follow-up): a failed command answers
// {ok: false, command, error, code} and exits with the code's number, so an agent branches on the code, never on
// the wording. A command throws a CliError where it knows why; anything else is read from the message.

export const ERROR_CODES = {
  usage: { exit: 2, means: "the command or its flags were wrong: read togeda help <command>" },
  not_found: { exit: 3, means: "a project, file, track, section, clip or comment it names isn't there" },
  locked: { exit: 4, means: "the run changed bars the person locked from Claude in the Plan row; nothing saved" },
  busy: { exit: 5, means: "the plug-in host, the window or another run has it; try again shortly" },
  failed: { exit: 1, means: "anything else; the error says what" },
} as const;

export type ErrorCode = keyof typeof ERROR_CODES;

export class CliError extends Error {
  constructor(readonly code: ErrorCode, message: string) { super(message); }
}

/** The code for a thrown error: its own when it is a CliError, else read from its words. */
export function errorCode(e: unknown): ErrorCode {
  if (e instanceof CliError) return e.code;
  const m = e instanceof Error ? e.message : String(e);
  if (/^usage:|^--[\w-]+:|unknown command|no command "|is <bar>=/i.test(m)) return "usage";
  if (/locked from Claude/i.test(m)) return "locked";
  if (/\b(busy|in use|is taken|try again)\b/i.test(m)) return "busy";
  if (/^no \S|not found|no such file|doesn't exist|isn't there|ENOENT/i.test(m)) return "not_found";
  return "failed";
}

/** What --json prints for a failed command. */
export function errorEnvelope(command: string | undefined, e: unknown) {
  const code = errorCode(e);
  return { ok: false as const, command, error: e instanceof Error ? e.message : String(e), code };
}

/** JSON Schema of a failed command's --json answer (togeda schema error). */
export const errorSchema = {
  $schema: "https://json-schema.org/draft/2020-12/schema",
  title: "togeda error",
  type: "object",
  required: ["ok", "error", "code"],
  properties: {
    ok: { const: false },
    command: { type: "string" },
    error: { type: "string", description: "what went wrong, for the person" },
    code: { enum: Object.keys(ERROR_CODES), description: Object.entries(ERROR_CODES).map(([k, v]) => `${k} (exit ${v.exit}): ${v.means}`).join("; ") },
  },
} as const;
