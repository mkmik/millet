"""msim --trace-json on stdin -> the one-line-per-bundle form the RTL writes."""

import json
import sys


def lines(src):
    for line in src:
        if not line.startswith('{"cycle"'):
            continue  # fd 2 output shares stderr with the trace
        r = json.loads(line)
        if r.get("stopped"):
            continue  # the program ended inside this call; the RTL does not write it
        yield " ".join(map(str, [r["cycle"], r["frame"], r["bundle"], r["live_in"], r["live_out"],
                                 r.get("nar", 0), r.get("none", 0), *r["belt"]]))


if __name__ == "__main__":
    for out in lines(sys.stdin):
        print(out)
