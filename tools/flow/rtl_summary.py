#!/usr/bin/env python3
"""Summarise a build of an RTL test corpus (tests/rtl/*/Makefile, rules in tests/rtl/rules.mk).

  python3 tools/flow/rtl_summary.py [--check] OUT RUN...

RUN = NAME-PART, one per design and part; OUT/RUN/ holds build.status (the tool's exit status),
build.log and, with --check, check.log (tools/sim/equiv.py's output). Writes OUT/RUN/build.json (what
tools/fuzzers/fitter-conformance/coverage.py reads), OUT/results.json and OUT/results.md (one row per
run: fit, macrocells, Yosys version, formal and simulation results). With --check, exit status 1 if
a design that fits fails its check. The Makefiles run it at the end of `make build` and `make check`.
"""
import argparse, json, os, re, sys


def run_result(out, run, check):
    d = os.path.join(out, run)
    name, part = run.split('-ATF', 1)
    part = 'ATF' + part
    res = {'design': name, 'part': part, 'work': d, 'fit': False}
    try:
        status = int(open(os.path.join(d, 'build.status')).read().strip())
    except (OSError, ValueError):
        res['error'] = 'not built'
        return res
    log = open(os.path.join(d, 'build.log'), errors='replace').read() if os.path.exists(os.path.join(d, 'build.log')) else ''
    res['flow_log'] = log.strip()
    # (the build's files are named after its top module, which a design with a fixed pinout
    # shares with the design it is the pinout of: NAME_pinned-PART holds NAME.jed)
    res['fit'] = status == 0 and any(f.endswith('.jed') for f in os.listdir(d))
    if not res['fit']:
        res['error'] = (log.strip().splitlines() or ['exit %d' % status])[-1]
    m = re.search(r'— (\d+) of \d+ macrocells used, (.*?); Yosys', log)
    if m:
        res['cells'], res['strategy'] = int(m.group(1)), m.group(2)
    yl = os.path.join(d, 'yosys.log')
    m = re.search(r'Yosys (\d+\.\d+)', open(yl, errors='replace').read()) if os.path.exists(yl) else None
    res['yosys'] = m.group(1) if m else '?'
    json.dump(res, open(os.path.join(d, 'build.json'), 'w'))
    if check and res['fit']:
        cl = os.path.join(d, 'check.log')
        text = open(cl, errors='replace').read() if os.path.exists(cl) else ''
        for key, pat in (('formal', r'formal:\s+(\S+)'), ('sim', r'sim:\s+(\S+)'), ('result', r'RESULT:\s+(\S+)')):
            m = re.search(pat, text)
            res[key] = m.group(1) if m else ('-' if key != 'result' else 'ERROR')
        m = re.search(r'GUARANTEE:\s+(.*?)\s*(\(|$)', text, re.M)
        res['guarantee'] = m.group(1) if m else '-'
    return res


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--check', action='store_true', help='the runs were checked: report and judge the checks')
    ap.add_argument('out')
    ap.add_argument('runs', nargs='*')
    a = ap.parse_args()
    results = [run_result(a.out, r, a.check) for r in a.runs]
    os.makedirs(a.out, exist_ok=True)
    json.dump(results, open(os.path.join(a.out, 'results.json'), 'w'), indent=1)
    rows = ['| design | part | fit | MCs | yosys | formal | sim | result |', '|---|---|---|---|---|---|---|---|']
    bad = 0
    for r in results:
        if not r['fit']:
            rows.append('| %s | %s | no: %s | | | | | |' % (r['design'], r['part'], r.get('error', '?').replace('|', '/')))
            continue
        result = r.get('result', '-') if a.check else 'built'
        if a.check and result != 'PASS':
            bad += 1
        rows.append('| %s | %s | yes | %s | %s | %s | %s | %s |' % (
            r['design'], r['part'], r.get('cells', '?'), r.get('yosys', '?'), r.get('formal', '-'), r.get('sim', '-'), result))
    open(os.path.join(a.out, 'results.md'), 'w').write('\n'.join(rows) + '\n')
    fits = sum(r['fit'] for r in results)
    print('%s: %d runs, %d fit%s; %s' % (a.out, len(results), fits,
                                        ', %d failing their check' % bad if a.check else '', os.path.join(a.out, 'results.md')))
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
