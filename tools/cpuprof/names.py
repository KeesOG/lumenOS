#!/usr/bin/env python3
"""Names what `cargo xtask run cpuprof` sampled: cpuprof.py OUTPUT [LINES]. Our programs' symbols come from the
unstripped builds under target/ (install the same build first); idle time is left out."""
import collections, glob, os, re, subprocess, sys

lines = open(sys.argv[1], errors="replace").read().splitlines()
top = int(sys.argv[2]) if len(sys.argv) > 2 else 40
root = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
rows, idle, total = [], 0, 0
for l in lines:
    if l.startswith("#"):
        print(l)
        continue
    w = l.split()
    if len(w) != 4 or not w[0].isdigit():
        continue
    n, proc, where, at = int(w[0]), w[1], w[2], int(w[3], 16)
    total += n
    if proc == "pid0":
        idle += n
    else:
        rows.append((n, proc, where, at))
busy = max(total - idle, 1)
print(f"idle {100 * idle / max(total, 1):.1f} %, busy {busy} samples")
def build(where):
    # /bin/shell, /init, an app's program: the build of the same name.
    n = os.path.basename(where)
    n = {"init": "lumen-init"}.get(n, n)
    for d in ("release", "release-dev"):
        for p in glob.glob(f"{root}/target/aarch64*/{d}/{n}"):
            return p
    return None
def segments(p):
    out = subprocess.run(["readelf", "-lW", p], capture_output=True, text=True).stdout
    return [tuple(int(x, 16) for x in m) for m in re.findall(r"LOAD\s+(\S+)\s+(\S+)\s+\S+\s+(\S+)", out)]
want = collections.defaultdict(set)
for n, proc, where, at in rows:
    if where.startswith("/") and build(where):
        want[where].add(at)
named = {}
for where, ats in want.items():
    p, ats = build(where), sorted(ats)
    segs = segments(p)
    def va(at):
        return next((v + at - o for o, v, s in segs if o <= at < o + s), at)
    q = "\n".join(hex(va(a)) for a in ats)
    out = subprocess.run(["llvm-symbolizer" if os.system("command -v llvm-symbolizer >/dev/null") == 0 else "addr2line"]
        + (["--functions", "--demangle", "--no-inlines", "--output-style=GNU", "-e", p] if os.system("command -v llvm-symbolizer >/dev/null") == 0 else ["-fCe", p]),
        input=q + "\n", capture_output=True, text=True).stdout.splitlines()
    for a, i in zip(ats, range(0, len(out), 2)):
        named[where, a] = out[i]
by_proc, by_fn = collections.Counter(), collections.Counter()
for n, proc, where, at in rows:
    by_proc[proc] += n
    fn = named.get((where, at)) or (where if where.startswith("[kernel]") else os.path.basename(where))
    by_fn[proc, fn] += n
print("\nby process")
for p, n in by_proc.most_common(12):
    print(f"{100 * n / busy:5.1f} %  {p}")
print("\nby function")
for (p, f), n in by_fn.most_common(top):
    print(f"{100 * n / busy:5.1f} %  {p:16} {f[:110]}")
