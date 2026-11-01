// Api paths as the feedback trace keeps them (traced.ts, account.ts): only
// the api's own words, so no id, hash, email, link code or review token
// leaves the browser in a report.

/** The api's own words in paths; any other part (ids, hashes, emails, link codes, review tokens) becomes ":id". */
const ROUTE = new Set(("v1 apps code blobs adopt check status tokens complete feedback done library me plugins presets states projects waitlist "
  + "let-in remove links card comment-reads fx-states invites link reset members restore-lock review-comments reviewers reviews comments "
  + "snapshot versions review likes voice").split(" "));

/** An api path as a template: nothing but the api's own words, the query left out. */
export function pathTemplate(path: string): string {
  return path.split("?")[0].split("/").map((p) => (p === "" || ROUTE.has(p) ? p : ":id")).join("/");
}
