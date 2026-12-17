"""msim --trace-json on stdin -> the one-line-per-bundle form the RTL writes."""

import json
import sys

for line in sys.stdin:
    if not line.startswith('{"cycle"'):
        continue  # fd 2 output shares stderr with the trace
    r = json.loads(line)
    print(r["cycle"], r["frame"], r["bundle"], r["live_in"], r["live_out"],
          r.get("nar", 0), r.get("none", 0), *r["belt"])
