#!/usr/bin/env python3
"""Compare two builds of the RTL test designs (tests/rtl), run by run.

    tools/flow/rtl_compare.py BASE NEW [--list]

BASE and NEW are output directories of the RTL tests (one NAME-PART directory per run, as
`make -C tests/rtl OUT=...` or `cargo test -p atf15xx-tool --test rtl -- --ignored` writes them
under $CARGO_TARGET_TMPDIR/rtl[-GOAL]). Macrocells come from each run's build.log; fmax is
taken again from the JED with the current `atf15xx-sim timing`, so that both sides are timed by
the same analysis whatever tool version built them (cached in each run directory, keyed by the
analyser's modification time).

Prints the totals (fits, macrocells, geometric-mean fmax, also for the mixed designs of
tests/rtl/Makefile), and the runs that got worse (more macrocells and not faster, or the same
macrocells and slower, or no longer fitting) or were traded (one better, one worse); with
--list also the better ones.
"""
import glob, json, math, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SIM = os.path.join(os.environ.get('CARGO_TARGET_DIR', os.path.join(ROOT, 'target')), 'release', 'atf15xx-sim')


def mixed_designs():
    m = re.search(r'^MIXED := (.*)$', open(os.path.join(ROOT, 'tests', 'rtl', 'Makefile')).read(), re.M)
    return m.group(1).split() if m else []


def retime(d, name):
    cache, key = os.path.join(d, 'retimed.txt'), str(os.path.getmtime(SIM))
    if os.path.exists(cache):
        k, v = open(cache).read().split()
        if k == key:
            return None if v == '-' else float(v)
    dev = json.load(open(os.path.join(d, name + '.pins.json')))['device']
    out = subprocess.run([SIM, 'timing', os.path.join(d, name + '.jed'), '--device', dev], capture_output=True, text=True).stdout
    m = re.search(r'fmax: ([\d.]+) MHz', out)
    open(cache, 'w').write('%s %s\n' % (key, m.group(1) if m else '-'))
    return float(m.group(1)) if m else None


def load(root):
    out = {}
    for d in glob.glob(os.path.join(root, '*-ATF*')):
        run = os.path.basename(d)
        name = run.split('-ATF')[0]
        log = os.path.join(d, 'build.log')
        text = open(log, errors='replace').read() if os.path.exists(log) else ''
        m = re.search(r'— (\d+) of \d+ macrocells used', text)
        if m and os.path.exists(os.path.join(d, name + '.jed')):
            out[run] = (int(m.group(1)), retime(d, name))
        else:
            out[run] = None
    return out


def gmean(xs):
    return math.exp(sum(math.log(x) for x in xs) / len(xs)) if xs else float('nan')


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    if len(args) != 2:
        sys.exit(__doc__)
    show = '--list' in sys.argv
    B, N = load(args[0]), load(args[1])
    runs = sorted(set(B) & set(N))
    if not runs:
        sys.exit('no runs in common')
    mixed = mixed_designs()
    both = [r for r in runs if B[r] and N[r]]
    f = lambda x: x[1] if x[1] else float('inf')
    worse, better, traded = [], [], []
    for r in runs:
        b, n = B[r], N[r]
        if b == n:
            continue
        if not n:
            worse.append((r, b, n))
        elif not b:
            better.append((r, b, n))
        elif (n[0] > b[0] and f(n) <= f(b)) or (n[0] == b[0] and f(n) < f(b)):
            worse.append((r, b, n))
        elif (n[0] < b[0] and f(n) >= f(b)) or (n[0] == b[0] and f(n) > f(b)):
            better.append((r, b, n))
        else:
            traded.append((r, b, n))
    timed = [r for r in both if B[r][1] and N[r][1]]
    mix = [r for r in both if r.split('-ATF')[0] in mixed]
    mixt = [r for r in mix if r in timed]
    print('%d runs: fits %d -> %d | macrocells %d -> %d (mixed %d -> %d) | fmax geo-mean %.1f -> %.1f MHz (mixed %.1f -> %.1f) | better %d, traded %d, worse %d' % (
        len(runs), sum(1 for r in runs if B[r]), sum(1 for r in runs if N[r]),
        sum(B[r][0] for r in both), sum(N[r][0] for r in both), sum(B[r][0] for r in mix), sum(N[r][0] for r in mix),
        gmean([B[r][1] for r in timed]), gmean([N[r][1] for r in timed]), gmean([B[r][1] for r in mixt]), gmean([N[r][1] for r in mixt]),
        len(better), len(traded), len(worse)))
    for tag, rows in (('WORSE', worse), ('traded', traded)) + ((('better', better),) if show else ()):
        for r, b, n in rows:
            print('    %-6s %-34s %s -> %s' % (tag, r, b, n))
    return 1 if worse else 0


if __name__ == '__main__':
    sys.exit(main())
