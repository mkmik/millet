"""The monitor's protocol, on msim: packets in, exact replies out. What a bad
packet must not do is change memory or keep the monitor from the next one.

    test_mon.py <msim> <mon.mil>"""

import subprocess
import sys


def p(body):
    return "$%s#%02x" % (body, sum(body.encode()) % 256)


OK, E01 = "+$OK#9a", "+$E01#a6"
data = lambda s: "+" + p(s)
CASES = [
    ("write, read back", p("M1000,2:abcd") + p("m1000,2"), OK + data("abcd")),
    ("bad checksum writes nothing", "$M1000,1:ab#00" + p("m1000,1"), "-" + E01),
    ("outside memory", p("M8000,1:00") + p("M7fff,2:0102") + p("M5ffff,2:0102")
     + p("Mffffffffffffffff,2:0102") + p("m7fff,1"), E01 * 5),
    ("end of RAM", p("M7ffe,2:0102") + p("m7ffe,2"), OK + data("0102")),
    ("DRAM, both ends", p("M10000000,2:abcd") + p("M1fffffff,1:ef") + p("m10000000,2") + p("m1fffffff,1"),
     OK * 2 + data("abcd") + data("ef")),
    ("over the ends of the DRAM", p("Mfffffff,2:0102") + p("M1fffffff,2:0102") + p("m1fffffff,1"), E01 * 3),
    ("program memory", p("M10000,1:02"), OK),
    ("fewer bytes than promised", p("M1000,2:ab") + p("m1000,1"), E01 * 2),
    ("more bytes than promised", p("M1000,1:abcd") + p("m1000,1"), E01 * 2),
    ("half a byte", p("M1000,1:a") + p("m1000,1"), E01 * 2),
    ("a byte and a half", p("M1000,1:aba") + p("m1000,1"), E01 * 2),
    ("a byte, then not hex", p("M1000,1:abz") + p("m1000,1"), E01 * 2),
    ("not hex", p("M1000,1:zz") + p("m1000,1"), E01 * 2),
    ("cut off in the data, sent again", "$M1000,ffff:ab" + p("M1000,1:11") * 2 + p("m1000,1"),
     "-" + OK + data("11")),
    ("cut off in the address, sent again", "$M10" + p("M1000,1:11") * 2 + p("m1000,1"),
     "-" + OK + data("11")),
    ("zero bytes", p("M1000,1:11") + p("m1000,0") + p("M1000,0:"), OK + data("") + OK),
    ("zero bytes where the DRAM starts", p("M10000000,0:"), OK),
    ("256 bytes", p("M0,100:" + "a5" * 256) + p("mff,1"), OK + data("a5")),
    ("257 bytes", p("M0,101:" + "a5" * 257) + p("m0,1"), E01 * 2),
    ("unknown packet", p("qSupported") + p("m0,1"), data("") + E01),
]
msim, mon = sys.argv[1:]
bad = 0
for name, sent, want in CASES:
    r = subprocess.run([msim, mon], input=sent.encode(), capture_output=True, timeout=20)
    if r.returncode or r.stdout.decode() != want:
        bad += 1
        print(f"FAIL monitor, {name}: got {r.stdout.decode()!r} (exit {r.returncode}), want {want!r}")
print(f"monitor: {len(CASES) - bad} of {len(CASES)} cases passed")
sys.exit(bad != 0)
