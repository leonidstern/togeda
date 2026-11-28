// A small XML reader for project.xml and .aupreset files: elements and
// attributes only (text, comments, processing instructions, CDATA and the
// DOCTYPE are skipped). Pure TypeScript, so the DAWproject reader runs in the
// browser and in Node tests alike.

export type El = { name: string; attrs: Record<string, string>; children: El[]; text: string };

const TAG = /<([^\s/>]+)/y;
const ATTR = /([^\s=/>]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/y;
const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };

function unescape(s: string): string {
  if (!s.includes("&")) return s;
  return s.replace(/&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);/g, (m, e: string) => {
    if (e[0] === "#") {
      const n = e[1] === "x" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
      return Number.isFinite(n) && n >= 0 && n <= 0x10ffff ? String.fromCodePoint(n) : m;
    }
    return ENTITIES[e] ?? m;
  });
}

/** Parses a document; returns its root element or throws on malformed input. */
export function parseXml(src: string): El {
  const root: El = { name: "#document", attrs: {}, children: [], text: "" };
  const stack: El[] = [root];
  let i = 0;
  const n = src.length;
  const fail = (what: string): never => { throw new Error(`XML: ${what} at offset ${i}`); };
  while (i < n) {
    const lt = src.indexOf("<", i);
    if (lt < 0) break;
    if (lt > i) stack[stack.length - 1].text += unescape(src.slice(i, lt));
    i = lt;
    if (src.startsWith("<!--", i)) {
      const end = src.indexOf("-->", i + 4);
      i = end < 0 ? fail("open comment") : end + 3;
    } else if (src.startsWith("<![CDATA[", i)) {
      const end = src.indexOf("]]>", i + 9);
      if (end < 0) fail("open CDATA");
      stack[stack.length - 1].text += src.slice(i + 9, end);
      i = end + 3;
    } else if (src.startsWith("<?", i)) {
      const end = src.indexOf("?>", i + 2);
      i = end < 0 ? fail("open processing instruction") : end + 2;
    } else if (src.startsWith("<!", i)) {
      // DOCTYPE, possibly with an internal subset in brackets.
      let depth = 0, j = i + 2;
      for (; j < n; j++) {
        const c = src[j];
        if (c === "[") depth++;
        else if (c === "]") depth--;
        else if (c === ">" && depth <= 0) break;
      }
      i = j + 1;
    } else if (src[i + 1] === "/") {
      const end = src.indexOf(">", i);
      if (end < 0) fail("open end tag");
      const name = src.slice(i + 2, end).trim();
      const top = stack.pop();
      if (!top || top.name !== name || stack.length === 0) fail(`unexpected </${name}>`);
      i = end + 1;
    } else {
      TAG.lastIndex = i;
      const m = TAG.exec(src);
      if (!m) fail("bad tag");
      const el: El = { name: m![1], attrs: {}, children: [], text: "" };
      i += m![0].length;
      for (;;) {
        while (i < n && (src[i] === " " || src[i] === "\n" || src[i] === "\t" || src[i] === "\r")) i++;
        if (src[i] === "/" && src[i + 1] === ">") { i += 2; stack[stack.length - 1].children.push(el); break; }
        if (src[i] === ">") { i++; stack[stack.length - 1].children.push(el); stack.push(el); break; }
        ATTR.lastIndex = i;
        const a = ATTR.exec(src);
        if (!a) fail(`bad attribute in <${el.name}>`);
        el.attrs[a![1]] = unescape(a![2] ?? a![3] ?? "");
        i += a![0].length;
      }
    }
  }
  if (stack.length !== 1) fail(`unclosed <${stack[stack.length - 1].name}>`);
  const top = root.children[0];
  if (!top) fail("no root element");
  return top;
}

/** Direct children named `name`. */
export const kids = (el: El, name: string): El[] => el.children.filter((c) => c.name === name);
/** The first direct child named `name`. */
export const kid = (el: El, name: string): El | undefined => el.children.find((c) => c.name === name);

/** An XML Schema boolean: true or 1, false or 0; undefined for anything else (or an absent attribute). */
export function xsBool(v: string | undefined): boolean | undefined {
  const t = v?.trim();
  return t === "true" || t === "1" ? true : t === "false" || t === "0" ? false : undefined;
}
