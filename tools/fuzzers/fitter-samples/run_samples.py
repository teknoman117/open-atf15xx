#!/usr/bin/env python3
"""The vendor's CUPL sample designs as a coverage corpus: each sample retargeted to the ATF1502AS,
ATF1504AS and ATF1508AS, compiled by CUPL and fitted by the vendor fitter, so that
`../fitter-conformance/verify_tt2.py` and `coverage.py` can measure which of them our fitter fits.

  python3 tools/fuzzers/fitter-samples/run_samples.py [--examples DIR] [--out DIR] [--only NAME ...]

Samples: every *.PLD under DIR (default: the WinCUPL install's Examples directory,
$WINEPREFIX/drive_c/Wincupl/Examples), read in place, never copied into the repository. For each
sample and target device: the `Device` line is replaced, pin and node numbers are removed (the
fitter places every signal), CUPL compiles it (`cupl.exe -uabm2`), and the vendor fitter fits
it with its default options. Writes OUT/<name>_<device>/<name>.{pld,tt2,jed,fit} (default
.scratch/oracle/samples) and OUT/summary.json: per case 'cupl-failed', 'vendor-failed' or
'vendor-fit'. Cases run in parallel (`--workers`, default 4): each has its own directory, so
CUPL and the fitter never share one (../common/CLAUDE.md).
"""
import argparse, glob, json, os, re, sys
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, '..', 'common'))
import fitter_oracle as F  # noqa: E402

ROOT = os.path.join(HERE, '..', '..', '..')
DEVICES = {'f1502plcc44': ('1502', 'P1502C44'), 'f1504plcc44': ('1504', 'P1504C44'),
           'f1508plcc84': ('1508', 'P1508C84'), 'f1504tqfp100': ('1504', 'P1504T100'),
           'f1508tqfp100': ('1508', 'P1508T100')}


def retarget(text, device):
    """The sample for `device`: its Device line replaced, pin/node numbers removed."""
    t = re.sub(r'(?im)^(\s*device\s+)\S+?(\s*;)', lambda m: m.group(1) + device + m.group(2), text)
    if not re.search(r'(?im)^\s*device\s', t):
        t = 'Device %s;\n' % device + t
    # `Pin 2 = A;`, `PIN [2..5] = [A0..3];`, `pinnode 25 = X;` -> numbers left to the fitter
    t = re.sub(r'(?im)^(\s*(?:pin|pinnode|node)\b)\s*(?:\[[^\]=]*\]|[\d\s,]+)\s*=', r'\1 =', t)
    return t


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--examples', default=os.path.join(F.PREFIX, 'drive_c', 'Wincupl', 'Examples'))
    ap.add_argument('--out', default=os.path.join(ROOT, '.scratch', 'oracle', 'samples'))
    ap.add_argument('--only', nargs='*')
    ap.add_argument('--devices', nargs='*', default=list(DEVICES))
    ap.add_argument('--workers', type=int, default=4)
    a = ap.parse_args()
    plds = sorted(glob.glob(os.path.join(a.examples, '**', '*.[Pp][Ll][Dd]'), recursive=True))
    jobs = []
    for p in plds:
        name = re.sub(r'[^A-Za-z0-9_]', '_', os.path.splitext(os.path.basename(p))[0]).lower()
        if a.only and name not in a.only:
            continue
        src = open(p, 'rb').read().decode('latin-1').replace('\r', '')
        for dev in a.devices:
            jobs.append((name, src, dev))

    def one(job):
        name, src, dev = job
        fam, fdev = DEVICES[dev]
        case = '%s_%s' % (name, dev)
        d = os.path.join(a.out, case)
        os.makedirs(d, exist_ok=True)
        for f in glob.glob(os.path.join(d, '*')):
            os.remove(f)
        try:
            tt2 = F.compile_pld(retarget(src, dev), name, d)
        except Exception as e:  # noqa: BLE001 - CUPL refuses many generic-PLD features
            tt2 = None
            open(os.path.join(d, 'cupl.log'), 'w').write(str(e))
        if not tt2 or not os.path.exists(tt2):
            res = 'cupl-failed'
        else:
            r = F.run_fitter(tt2, fam, fdev, [], d)
            res = 'vendor-fit' if r.get('fits') else 'vendor-failed'
        print('%-34s %s' % (case, res), flush=True)
        return case, res

    with ThreadPoolExecutor(a.workers) as ex:
        summary = dict(ex.map(one, jobs))
    json.dump(summary, open(os.path.join(a.out, 'summary.json'), 'w'), indent=1)
    c = {k: list(summary.values()).count(k) for k in ('vendor-fit', 'vendor-failed', 'cupl-failed')}
    print('%d cases: %s' % (len(summary), ', '.join('%s %d' % kv for kv in c.items())))


if __name__ == '__main__':
    main()
