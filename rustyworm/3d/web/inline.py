#!/usr/bin/env python3
"""Put the WebAssembly module into the page as base64, making one HTML file.

usage: python3 inline.py SHELL.html MODULE.wasm OUT.html
"""
import base64
import sys

PLACEHOLDER = "__WASM_BASE64__"


def main(argv):
    if len(argv) != 4:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    shell, wasm, out = argv[1:]
    with open(shell, encoding="utf-8") as f:
        html = f.read()
    found = html.count(PLACEHOLDER)
    if found != 1:
        print(f"inline.py: {shell} must hold {PLACEHOLDER} exactly once, not {found} times", file=sys.stderr)
        return 1
    with open(wasm, "rb") as f:
        data = base64.b64encode(f.read()).decode("ascii")
    page = html.replace(PLACEHOLDER, data)
    with open(out, "w", encoding="utf-8") as f:
        f.write(page)
    print(f"wrote {out} ({len(page.encode('utf-8')) / 1e6:.2f} MB)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
