#!/usr/bin/env python3
"""Which macrocell feature combinations does our fitter write that neither a vendor fit nor a
bench image has? (README.md)

    coverage.py --runs DIR... [--ours DIR...] [--vendor-runs DIR...] [--vendor DIR...]
                --bench DIR... [--exclude TEXT...] [--all] [--write-covered covered.tsv]

`--runs`: output directories of the RTL tests with the vendor oracle's fits in them (our fit
`DIR/RUN/NAME.jed`, the vendor's `DIR/RUN/vendor/NAME.jed`); `--vendor-runs`: such directories
of which only the vendor's fits count (older runs). Every `*.jed` under the other directories
is read (`atf15xx-sim combos`: one signature per
macrocell and group of spec F2.8 rows). Prints, per group, the combinations of our fits that
no vendor fit has, each marked `bench` or `NEITHER`; `--all` lists the covered ones too.
Exit 1 if a combination marked NEITHER is not in the accepted list (accepted.tsv next to this
script: group, signature, why it is accepted).

`--write-covered` writes every combination a vendor fit or a bench image has, and the accepted
ones, with where it was seen: the list the RTL tests hold every fit against
(`atf15xx-tool/tests/rtl.rs`), so that a fitter change that writes a new combination fails
there until the combination has its evidence."""
import argparse, collections, csv, os, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
TOOL = os.path.join(os.environ.get('CARGO_TARGET_DIR', os.path.join(ROOT, 'target')), 'release', 'atf15xx-sim')
GROUPS = ('xor', 'dq', 'clk', 'arap', 'oe', 'fold', 'cas', 'casin')


def jeds(dirs, exclude=()):
    out = []
    for d in dirs:
        for base, _, files in os.walk(d):
            out += [os.path.join(base, f) for f in files if f.endswith('.jed')]
    return sorted(p for p in out if not any(x in p for x in exclude))


def combos(paths):
    """{(group, signature): (count, example)} over the fuse maps."""
    if not paths:
        return {}, 0
    with tempfile.NamedTemporaryFile('w', suffix='.lst', delete=False) as f:
        f.write('\n'.join(paths) + '\n')
    try:
        r = subprocess.run([TOOL, 'combos', '@' + f.name], capture_output=True, text=True, check=True)
    finally:
        os.unlink(f.name)
    read = int(r.stderr.strip().splitlines()[-1].split()[0])
    return {(g, s): (int(n), ex) for g, s, n, ex in csv.reader(r.stdout.splitlines(), delimiter='\t')}, read


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--runs', nargs='+', default=[], help='RTL test output directories: our fits and, under vendor/, the vendor\'s')
    ap.add_argument('--vendor-runs', nargs='+', default=[], help='RTL test output directories: only the vendor\'s fits')
    ap.add_argument('--ours', nargs='+', default=[], help='directories of our fitter\'s fuse maps')
    ap.add_argument('--vendor', nargs='+', default=[], help='directories of vendor-written fuse maps')
    ap.add_argument('--bench', nargs='+', default=[], help='directories of images a bench experiment passed with')
    ap.add_argument('--exclude', nargs='+', default=[], help='bench images to leave out: paths containing one of these texts '
                    '(a negative control\'s deliberately broken image)')
    ap.add_argument('--write-covered', metavar='FILE', help='write the covered combinations (vendor, bench, accepted) to FILE')
    ap.add_argument('--all', action='store_true', help='also list the combinations a vendor fit has')
    a = ap.parse_args()
    vdir = os.sep + 'vendor' + os.sep
    ours_paths = jeds(a.ours) + [p for p in jeds(a.runs) if vdir not in p]
    vendor_paths = jeds(a.vendor) + [p for p in jeds(a.runs + a.vendor_runs) if vdir in p]
    (o, no), (v, nv), (b, nb) = combos(ours_paths), combos(vendor_paths), combos(jeds(a.bench, a.exclude))
    accepted = {}
    acc = os.path.join(HERE, 'accepted.tsv')
    if os.path.exists(acc):
        accepted = {(r[0], r[1]): r[2] for r in csv.reader(open(acc), delimiter='\t') if len(r) == 3 and not r[0].startswith('#')}
    print('fuse maps: ours %d, vendor %d, bench %d' % (no, nv, nb))
    by = collections.defaultdict(list)
    for k in o:
        by[k[0]].append(k)
    open_ = 0
    for g in GROUPS:
        ks = by[g]
        nov = [k for k in ks if k not in v]
        neither = [k for k in nov if k not in b]
        print('%s: %d combinations in our fits; %d in no vendor fit; %d of those in no bench image' % (g, len(ks), len(nov), len(neither)))
        for k in sorted(ks if a.all else nov, key=lambda k: -o[k][0]):
            where = 'vendor' if k in v else 'bench' if k in b else 'NEITHER'
            why = ''
            if where == 'NEITHER':
                why = '  (accepted: %s)' % accepted[k] if k in accepted else '  <-- no evidence recorded'
                open_ += k not in accepted
            print('  %6d  %-8s %s%s' % (o[k][0], where, k[1], why))
    print('%d combinations without a vendor fit, a bench image or a recorded reason' % open_)
    if a.write_covered:
        def where(k):
            # the bench first: an image a silicon experiment passed with is the stronger evidence
            if k in b:
                return 'bench', os.path.basename(os.path.dirname(b[k][1])) + '/' + os.path.basename(b[k][1])
            if k in v:
                return 'vendor', '%d macrocells' % v[k][0]
            return 'accepted', accepted[k]
        keys = sorted(set(v) | set(b) | set(accepted), key=lambda k: (GROUPS.index(k[0]), k[1]))
        with open(a.write_covered, 'w') as f:
            f.write('# group\tsignature\tevidence\twhere (written by coverage.py --write-covered; see README.md)\n')
            for k in keys:
                f.write('%s\t%s\t%s\t%s\n' % ((k[0], k[1]) + where(k)))
        print('wrote %s: %d combinations' % (a.write_covered, len(keys)))
    return 1 if open_ else 0


if __name__ == '__main__':
    sys.exit(main())
