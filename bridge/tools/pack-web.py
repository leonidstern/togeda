#!/usr/bin/env python3
# Packs Togeda's web build (web/dist) into one file for the Windows app, which
# carries it inside Togeda.exe as a resource and unpacks it on first start
# (src/core/WebPack.h). Format: b"TGWP1\0", then per file a little-endian u32
# path length, the path (UTF-8, "/" between folders), a u64 size and the bytes.
import os, struct, sys

def main(src, out):
    files = []
    for root, dirs, names in os.walk(src):
        dirs.sort()
        for n in sorted(names):
            full = os.path.join(root, n)
            rel = os.path.relpath(full, src).replace(os.sep, "/")
            files.append((rel, full))
    if not any(r == "index.html" for r, _ in files):
        sys.exit(f"{src} has no index.html: not a web build")
    tmp = out + ".part"
    with open(tmp, "wb") as f:
        f.write(b"TGWP1\0")
        for rel, full in files:
            p = rel.encode("utf-8")
            with open(full, "rb") as g:
                data = g.read()
            f.write(struct.pack("<I", len(p)) + p + struct.pack("<Q", len(data)))
            f.write(data)
    os.replace(tmp, out)

if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: pack-web.py <web/dist> <out.pack>")
    main(sys.argv[1], sys.argv[2])
