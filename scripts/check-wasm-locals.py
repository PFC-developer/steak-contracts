#!/usr/bin/env python3
"""Fail if a Wasm artifact has a function wasmvm 2 refuses to store.

    python3 scripts/check-wasm-locals.py artifacts/*.wasm

wasmvm 2 (Terra and other chains on wasmd 0.50+) rejects a contract at
MsgStoreCode when any function declares more than 100 locals. `cosmwasm-check`
does not report this, so a build can pass it and still be refused on chain.
"""

import sys

LIMIT = 100


def leb(data, i):
    value = shift = 0
    while True:
        byte = data[i]
        i += 1
        value |= (byte & 0x7F) << shift
        shift += 7
        if byte < 0x80:
            return value, i


def function_locals(path):
    """Declared locals per function body, in code-section order."""
    data = open(path, "rb").read()
    i, result = 8, []
    while i < len(data):
        section, i = data[i], i + 1
        size, i = leb(data, i)
        end = i + size
        if section == 10:
            count, j = leb(data, i)
            for _ in range(count):
                body_size, j = leb(data, j)
                body_end = j + body_size
                groups, j = leb(data, j)
                total = 0
                for _ in range(groups):
                    n, j = leb(data, j)
                    j += 1  # value type
                    total += n
                result.append(total)
                j = body_end
        i = end
    return result


def main(paths):
    failed = False
    for path in paths:
        counts = function_locals(path)
        worst = max(counts, default=0)
        over = sum(1 for n in counts if n > LIMIT)
        status = "FAIL" if over else "ok"
        print(f"{status:4} {path}: largest function declares {worst} locals (limit {LIMIT})")
        failed |= bool(over)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
