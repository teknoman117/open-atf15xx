#!/usr/bin/env python3
"""Coverage of our fitter against the vendor's: of the designs the vendor fits, which ones ours
does not, grouped by our error (the goal, 2026-11-29: fit everything the vendor fits, with an
equivalent or better result).

  python3 tools/fuzzers/fitter-conformance/coverage.py RESULTS.json [MORE.json ...] [--list N]

The inputs are `verify_tt2.py --json` files (designs the vendor failed are not in them). Prints
per family: vendor-fitted designs, how many ours fits (identical / different), and the designs
ours fails, grouped by the first line of our error with up to N examples each. Exit status 1 if
any design the vendor fits fails in ours.
"""
import argparse, collections, json, os, re, sys


def kind(err):
    """Our error with design-specific names and numbers removed, for grouping."""
    e = (err or 'no message').splitlines()[0]
    e = re.sub(r'^\S+\.tt2: ', '', e)
    e = re.sub(r'^[A-Za-z_][\w$\[\]]*: ', '<cell>: ', e)
    e = re.sub(r'block [A-H]\b', 'block X', e)
    return re.sub(r'\d+', 'N', e)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('results', nargs='+')
    ap.add_argument('--list', type=int, default=3, help='examples per error kind')
    a = ap.parse_args()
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
