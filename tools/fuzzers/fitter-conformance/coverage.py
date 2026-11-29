#!/usr/bin/env python3
"""Coverage of our fitter against the vendor's: of the designs the vendor fits, which ones ours
does not, grouped by our error (the goal, 2026-11-29: fit everything the vendor fits, with an
equivalent or better result).

  python3 tools/fuzzers/fitter-conformance/coverage.py RESULTS.json [MORE.json ...] [--list N]
  python3 tools/fuzzers/fitter-conformance/coverage.py --flow [.scratch/flow/corpus]

The `.tt2` corpora: `verify_tt2.py --json` files (designs the vendor failed are not in them).
Prints per family: vendor-fitted designs, how many ours fits (identical / different), and the
designs ours fails, grouped by the first line of our error with up to N examples each.

`--flow`: the Verilog corpus (`tools/flow/corpus.py --stage build`, then `vendor_oracle.sh`,
which fits each run's emitted `.tt2` with the vendor): per run whether ours and the vendor fit,
and the macrocells of each (ours from the flow's log, the vendor's from its `.fit`).

Exit status 1 if any design the vendor fits fails in ours.
"""
import argparse, collections, glob, json, os, re, sys


def kind(err):
    """Our error with design-specific names and numbers removed, for grouping."""
    e = (err or 'no message').splitlines()[0]
    e = re.sub(r'^\S+\.tt2: ', '', e)
    e = re.sub(r'^[A-Za-z_][\w$\[\]]*: ', '<cell>: ', e)
    e = re.sub(r'block [A-H]\b', 'block X', e)
    return re.sub(r'\d+', 'N', e)


def flow(root):
    rows = []
    for d in sorted(glob.glob(os.path.join(root, '*-*'))):
        b = os.path.join(d, 'build.json')
        if not os.path.exists(b):
            continue
        r = json.load(open(b))
        m = re.search(r'(\d+) of \d+ macrocells used', r.get('flow_log', ''))
        ours = int(m.group(1)) if r.get('fit') and m else None
        st, vendor = os.path.join(d, 'vendor', 'status'), None
        vfit = glob.glob(os.path.join(d, 'vendor', '*.fit'))
        if os.path.exists(st) and open(st).read().strip() == '0' and glob.glob(os.path.join(d, 'vendor', '*.jed')) and vfit:
            m = re.search(r'Total Logic cells used\s+(\d+)/', open(vfit[0], errors='replace').read())
            vendor = int(m.group(1)) if m else None
        rows.append((os.path.basename(d), ours, vendor))
    both = [(n, o, v) for n, o, v in rows if o is not None and v is not None]
    print('runs %d; vendor fits %d, ours fits %d, both %d' % (len(rows), sum(v is not None for _, _, v in rows),
                                                              sum(o is not None for _, o, _ in rows), len(both)))
    print('where both fit: ours smaller %d, same %d, larger %d; macrocells ours %d, vendor %d'
          % (sum(o < v for _, o, v in both), sum(o == v for _, o, v in both), sum(o > v for _, o, v in both),
             sum(o for _, o, _ in both), sum(v for _, _, v in both)))
    for n, o, v in both:
        if o != v:
            print('  %-36s ours %3d  vendor %3d' % (n, o, v))
    gap = [n for n, o, v in rows if o is None and v is not None]
    print('only ours: %s' % ' '.join(n for n, o, v in rows if o is not None and v is None))
    print('only the vendor (the gap): %s' % (' '.join(gap) or '-'))
    print('neither: %s' % ' '.join(n for n, o, v in rows if o is None and v is None))
    return 1 if gap else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('results', nargs='*')
    ap.add_argument('--list', type=int, default=3, help='examples per error kind')
    ap.add_argument('--flow', nargs='?', const='.scratch/flow/corpus', help='Verilog corpus directory')
    a = ap.parse_args()
    if a.flow:
        return flow(a.flow)
    rows = [r for f in a.results for r in json.load(open(f))]
    fams = sorted({r['family'] for r in rows})
    gap = 0
    for fam in fams:
        rs = [r for r in rows if r['family'] == fam]
        st = collections.Counter(r['status'] for r in rs)
        fails = [r for r in rs if r['status'] == 'ours-failed']
        gap += len(fails)
        fit = len(rs) - len(fails)
        print('ATF%sAS: vendor fits %d; ours fits %d (%.2f %%: identical %d, different %d), fails %d'
              % (fam, len(rs), fit, 100.0 * fit / max(1, len(rs)), st['identical'], st['different'], len(fails)))
        groups = collections.defaultdict(list)
        for r in fails:
            groups[kind(r.get('error'))].append(r)
        for k, v in sorted(groups.items(), key=lambda kv: -len(kv[1])):
            print('  %5d  %s' % (len(v), k))
            for r in v[:a.list]:
                print('         %s' % os.path.relpath(r['tt2']))
    return 1 if gap else 0


if __name__ == '__main__':
    sys.exit(main())
