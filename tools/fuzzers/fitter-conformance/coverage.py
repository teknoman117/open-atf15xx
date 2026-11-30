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
and the macrocells of each, counted the same way for both from the JED and the placement: the
macrocells that hold a cell or have a product term on (cascade helpers and foldback expanders
included; `atf15xx_fit::search::macrocells_used`). The vendor's own "Total Logic cells used" is
not that count (it leaves out foldback-only macrocells and, on the WinCUPL samples, can exceed
the device's macrocells); it is printed alongside. And the fmax of each JED (our timing analysis,
`atf15xx-sim timing`, spec F8.5, the same model for both). The goal (the user, 2026-11-29): equal
or better than the vendor; more macrocells only with a higher fmax. So a run is *worse* when ours
has more macrocells and no higher fmax; `--density` (a corpus built with `--optimize density`):
worse whenever ours has more macrocells. Needs `atf15xx-tool` and `atf15xx-sim` (`--bin-dir`).

Exit status 1 if any design the vendor fits fails in ours (or, `--flow`, a run is worse).
"""
import argparse, collections, glob, json, os, re, subprocess, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))


def kind(err):
    """Our error with design-specific names and numbers removed, for grouping."""
    e = (err or 'no message').splitlines()[0]
    e = re.sub(r'^\S+\.tt2: ', '', e)
    e = re.sub(r'^[A-Za-z_][\w$\[\]]*: ', '<cell>: ', e)
    e = re.sub(r'block [A-H]\b', 'block X', e)
    return re.sub(r'\d+', 'N', e)


def pt_mcs(tool, jed):
    """Macrocells of a JED with a product term on (`atf15xx-tool config show`)."""
    t = subprocess.run([tool, 'config', 'show', jed], capture_output=True, text=True, check=True).stdout
    return {int(re.match(r'\[mc\.(\d+)\]', m).group(1)) for m in re.split(r'\n(?=\[mc\.)', t)[1:] if re.search(r'^pt[1-5] = ', m, re.M)}


def fmax(sim, jed, dev):
    """fmax in MHz by our timing analysis (None: no register-to-register path)."""
    t = subprocess.run([sim, 'timing', jed, '-d', dev], capture_output=True, text=True).stdout
    m = re.search(r'^fmax: ([\d.]+) MHz', t, re.M)
    return float(m.group(1)) if m else None


def flow(root, tool, sim, density=False):
    rows, vfig, speed = [], {}, {}
    for d in sorted(glob.glob(os.path.join(root, '*-*'))):
        b = os.path.join(d, 'build.json')
        if not os.path.exists(b):
            continue
        r = json.load(open(b))
        ours = None
        jed, mp = glob.glob(os.path.join(d, '*.jed')), glob.glob(os.path.join(d, '*.map.json'))
        if r.get('fit') and jed and mp:
            ours = len(pt_mcs(tool, jed[0]) | {c['mc'] for c in json.load(open(mp[0]))['cells']})
        st, vendor = os.path.join(d, 'vendor', 'status'), None
        vfit, vjed = glob.glob(os.path.join(d, 'vendor', '*.fit')), glob.glob(os.path.join(d, 'vendor', '*.jed'))
        if os.path.exists(st) and open(st).read().strip() == '0' and vjed and vfit:
            # the vendor's cells: the .tt2's outputs and nodes, at the macrocells its .fit names
            fit = open(vfit[0], errors='replace').read()
            ob = re.search(r'^\.ob\s+(.*)$', open(glob.glob(os.path.join(d, '*.tt2'))[0], errors='replace').read(), re.M)
            cells = {o.split('.')[0] for o in ob.group(1).split()} if ob else set()
            mcs = {int(mc) for n, mc in re.findall(r'^(\S+) is placed at .*\(MC (\d+)\)', fit, re.M) if n in cells}
            vendor = len(pt_mcs(tool, vjed[0]) | mcs)
            m = re.search(r'Total Logic cells used\s+(\d+)/', fit)
            vfig[os.path.basename(d)] = int(m.group(1)) if m else None
        if ours is not None and vendor is not None:
            dev = re.search(r'-device (\S+)', open(glob.glob(os.path.join(d, '*.vendor-cmd'))[0]).read()).group(1)
            speed[os.path.basename(d)] = (fmax(sim, jed[0], dev), fmax(sim, vjed[0], dev))
        rows.append((os.path.basename(d), ours, vendor))
    both = [(n, o, v) for n, o, v in rows if o is not None and v is not None]
    print('runs %d; vendor fits %d, ours fits %d, both %d' % (len(rows), sum(v is not None for _, _, v in rows),
                                                              sum(o is not None for _, o, _ in rows), len(both)))
    print('where both fit: ours smaller %d, same %d, larger %d; macrocells ours %d, vendor %d'
          % (sum(o < v for _, o, v in both), sum(o == v for _, o, v in both), sum(o > v for _, o, v in both),
             sum(o for _, o, _ in both), sum(v for _, _, v in both)))
    def faster(n):
        fo, fv = speed[n]
        return fo is not None and (fv is None or fo > fv)
    worse = [n for n, o, v in both if o > v and (density or not faster(n))]
    for n, o, v in both:
        if o != v:
            fo, fv = speed[n]
            f = lambda x: '-' if x is None else '%.1f' % x
            print('  %-36s ours %3d %6s MHz  vendor %3d %6s MHz  (vendor\'s own figure %s)%s'
                  % (n, o, f(fo), v, f(fv), vfig.get(n), '  WORSE' if n in worse else ''))
    print('worse than the vendor (%s): %s' % ('more macrocells' if density else 'more macrocells and not faster',
                                              ' '.join(worse) or '-'))
    gap = [n for n, o, v in rows if o is None and v is not None]
    print('only ours: %s' % ' '.join(n for n, o, v in rows if o is not None and v is None))
    print('only the vendor (the gap): %s' % (' '.join(gap) or '-'))
    print('neither: %s' % ' '.join(n for n, o, v in rows if o is None and v is None))
    return 1 if gap or worse else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('results', nargs='*')
    ap.add_argument('--list', type=int, default=3, help='examples per error kind')
    ap.add_argument('--flow', nargs='?', const='.scratch/flow/corpus', help='Verilog corpus directory')
    ap.add_argument('--density', action='store_true', help='--flow: the corpus was built with --optimize density')
    ap.add_argument('--bin-dir', default=os.path.join(ROOT, 'target', 'release'), help='where atf15xx-tool and atf15xx-sim are')
    a = ap.parse_args()
    if a.flow:
        return flow(a.flow, os.path.join(a.bin_dir, 'atf15xx-tool'), os.path.join(a.bin_dir, 'atf15xx-sim'), a.density)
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
