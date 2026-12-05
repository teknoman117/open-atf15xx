#!/usr/bin/env python3
"""Compare two builds of the RTL test designs (tests/rtl), run by run.

    tools/flow/rtl_compare.py BASE NEW [--list] [--goal area|density|speed]
    tools/flow/rtl_compare.py --pinned DIR
    tools/flow/rtl_compare.py --same A B
    tools/flow/rtl_compare.py --save DIR FILE.tsv

BASE and NEW are output directories of the RTL tests (one NAME-PART directory per run, as
`make -C tests/rtl OUT=...` or `cargo test -p atf15xx-tool --test rtl -- --ignored` writes them
under $CARGO_TARGET_TMPDIR/rtl[-GOAL]), or baselines saved from such directories (a `.tsv`:
run, macrocells, fmax; `tests/rtl/baseline/GOAL.tsv` are the committed ones). Macrocells come
from each run's build.log; fmax is taken again from the JED with the current `atf15xx-sim
timing`, so that both sides are timed by the same analysis whatever tool version built them
(cached in each run directory, keyed by the analyser's modification time).

--goal GOAL: also rank every run by the goal's own cost (spec F8.7: macrocells × delay^e, e
= 0.07 density, 0.5 area, 2 speed; delay = 1/fmax): the runs better and worse by it, a run
that no longer fits worse, and the geometric mean of the cost ratio. Exit 1 if any is worse.

--save DIR FILE.tsv: write DIR's results as a baseline.

--pinned DIR: within one build, each design with a fixed pinout (NAME_pinned) against the same
design with its pins free (NAME, same part): a pinout must not cost macrocells or speed.

--same A B: two builds by the same tools, every run's fuse map byte for byte (the JEDEC file
without its first line, which names the tool's version); exit 1 if any differs. A build is a function of its input (CLAUDE.md): the same tools give the same fuses.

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
    jed = jed_of(d)
    dev = json.load(open(jed[:-4] + '.pins.json'))['device']
    out = subprocess.run([SIM, 'timing', jed, '--device', dev], capture_output=True, text=True).stdout
    m = re.search(r'fmax: ([\d.]+) MHz', out)
    open(cache, 'w').write('%s %s\n' % (key, m.group(1) if m else '-'))
    return float(m.group(1)) if m else None


def jed_of(d):
    """The fuse map of a run directory, if it fitted (named after the build's top module, which a
    design with a fixed pinout shares with the design it is the pinout of)."""
    j = sorted(glob.glob(os.path.join(d, '*.jed')))
    return j[0] if j else None


def load(root):
    if root.endswith('.tsv'):
        out = {}
        for line in open(root):
            if line.startswith('#') or not line.strip():
                continue
            run, mcs, fmax = line.split()
            out[run] = None if mcs == '-' else (int(mcs), None if fmax == '-' else float(fmax))
        return out
    out = {}
    for d in glob.glob(os.path.join(root, '*-ATF*')):
        run = os.path.basename(d)
        name = run.split('-ATF')[0]
        log = os.path.join(d, 'build.log')
        text = open(log, errors='replace').read() if os.path.exists(log) else ''
        m = re.search(r'— (\d+) of \d+ macrocells used', text)
        if m and jed_of(d):
            out[run] = (int(m.group(1)), retime(d, name))
        else:
            out[run] = None
    return out


def gmean(xs):
    return math.exp(sum(math.log(x) for x in xs) / len(xs)) if xs else float('nan')


# the goals' exchange rates between macrocells and delay (spec F8.7, search::delay_exponent)
EXPONENT = {'density': 0.07, 'area': 0.5, 'speed': 2.0}


def by_goal(B, N, runs, goal, show):
    """Every run ranked by the goal's own cost; the number worse."""
    e = EXPONENT[goal]
    cost = lambda v: v[0] * (1000.0 / v[1] if v[1] else 10.0) ** e
    better, worse, logs = [], [], []
    for r in runs:
        b, n = B[r], N[r]
        if not b and not n:
            continue
        if not n:
            worse.append((r, b, n, float('inf')))
            continue
        if not b:
            better.append((r, b, n, 0.0))
            continue
        q = cost(n) / cost(b)
        logs.append(math.log(q))
        if q > 1.0005:
            worse.append((r, b, n, q))
        elif q < 0.9995:
            better.append((r, b, n, q))
    print('by the %s goal\'s cost: better %d, worse %d; geometric mean of the cost ratio %.4f' % (
        goal, len(better), len(worse), math.exp(sum(logs) / len(logs)) if logs else 1.0))
    for tag, rows in (('WORSE', worse),) + ((('better', better),) if show else ()):
        for r, b, n, q in sorted(rows, key=lambda x: -x[3]):
            print('    %-6s %-34s %s -> %s  x%.3f' % (tag, r, b, n, q))
    return len(worse)


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    show = '--list' in sys.argv
    goal = None
    if '--goal' in sys.argv:
        i = sys.argv.index('--goal')
        goal = sys.argv[i + 1] if i + 1 < len(sys.argv) else None
        if goal not in EXPONENT:
            sys.exit('--goal: one of ' + ', '.join(EXPONENT))
        args = [a for a in args if a != goal]
    if '--save' in sys.argv and len(args) == 2:
        A = load(args[0])
        with open(args[1], 'w') as f:
            f.write('# run, macrocells, fmax (MHz; - for none): %s\n' % os.path.basename(os.path.normpath(args[0])))
            for run in sorted(A):
                v = A[run]
                f.write('%s\t%s\t%s\n' % (run, v[0] if v else '-', ('%.1f' % v[1]) if v and v[1] else '-'))
        print('%d runs saved to %s' % (len(A), args[1]))
        return 0
    if '--same' in sys.argv and len(args) == 2:
        # two builds by the same tools: every fuse map byte for byte (a build is a function of
        # its input; the Makefile fixes the date in the files). The file's first line, the
        # comment that names the tool and its version, is left out: a release changes it.
        body = lambda p: open(p, 'rb').read().split(b'\n', 1)[-1]
        runs = sorted(set(os.path.basename(d) for r in args for d in glob.glob(os.path.join(r, '*-ATF*'))))
        differ = []
        for run in runs:
            a, b = (jed_of(os.path.join(r, run)) for r in args)
            if (a is None) != (b is None) or (a and body(a) != body(b)):
                differ.append(run)
        print('%d runs: %d with the same fuse map (or no fit) in both, %d different%s' % (len(runs), len(runs) - len(differ), len(differ), ': ' + ' '.join(differ) if differ else ''))
        sys.exit(1 if differ else 0)
    if '--pinned' in sys.argv and len(args) == 1:
        A = load(args[0])
        N = {r.replace('_pinned-ATF', '-ATF'): v for r, v in A.items() if '_pinned-ATF' in r}
        B = {r: A.get(r) for r in N}
        show = True
    elif len(args) == 2:
        B, N = load(args[0]), load(args[1])
    else:
        sys.exit(__doc__)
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
    if goal:
        return 1 if by_goal(B, N, runs, goal, show) else 0
    for tag, rows in (('WORSE', worse), ('traded', traded)) + ((('better', better),) if show else ()):
        for r, b, n in rows:
            print('    %-6s %-34s %s -> %s' % (tag, r, b, n))
    return 1 if worse else 0


if __name__ == '__main__':
    sys.exit(main())
