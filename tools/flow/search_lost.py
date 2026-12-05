#!/usr/bin/env python3
"""What the strategy search lost to the fitter: mapped netlists that failed to fit, or fitted
slower than mapped, although at their mapped delay they would have beaten the build's result.

    ATF15XX_SEARCH_TRACE=1 make -C tests/rtl build OUT=DIR
    tools/flow/search_lost.py DIR [EXPONENT]

Reads the `trace:` lines of every NAME-PART/build.log under DIR (as tools/flow/search_trace.py
does): `need` is the macrocells a netlist asks for (cells and cascade helpers, before
placement), `expect` the delay the mapper mapped it for. A netlist's hoped cost is
need x expect^EXPONENT (0.5, the area goal's; 0.07 density, 2 speed); the result's is its
macrocells x delay^EXPONENT. Listed: per run and failure reason, the failed netlist with the
lowest hoped cost if it is under 97 % of the result's; `SLOW`: the same for fits slower than
mapped by more than 0.5 ns; `NOFIT`: runs without a fit, with their failures. A total per
reason first.

Not every line is a loss: foldback hosts on macrocells of their own are not in `need`, and
a combinational design's `expect` can be under the pin-to-pin floor. It says where to look
(2026-12-04: cascade helpers kept off input pins' macrocells, blocks without a foldback host,
the second placer's routing failure not repaired; worklog 02).
"""
import collections, glob, os, re, sys

if len(sys.argv) < 2:
    sys.exit(__doc__)
E = float(sys.argv[2]) if len(sys.argv) > 2 else 0.5
RX = re.compile(r'cells \d+ need (\d+) expect ([\d.]+) (ok mcs (\d+) delay ([\d.]+)|fail (\w+))')
total = collections.Counter()
rows = []
for d in sorted(glob.glob(os.path.join(sys.argv[1], '*-ATF*'))):
    best, slow, fails = None, None, {}
    try:
        log = open(os.path.join(d, 'build.log'), errors='replace')
    except OSError:
        continue
    for line in log:
        if not line.startswith('trace:'):
            continue
        m = RX.search(line)
        if not m:
            continue
        need, expect = int(m[1]), float(m[2])
        if m[4]:
            mcs, delay = int(m[4]), float(m[5])
            cost = mcs * delay ** E
            if best is None or cost < best[0]:
                best = (cost, mcs, delay)
            if expect > 0 and delay > expect + 0.5:
                hoped = mcs * expect ** E
                if slow is None or hoped < slow[0]:
                    slow = (hoped, mcs, delay, expect)
        elif expect > 0:
            hoped = need * expect ** E
            if m[6] not in fails or hoped < fails[m[6]][0]:
                fails[m[6]] = (hoped, need, expect)
    run = os.path.basename(d)
    if best is None:
        total['NOFIT'] += 1
        rows.append((run, 'NOFIT', ', '.join('%s (%d macrocells @ %.0f ns)' % (r, v[1], v[2]) for r, v in sorted(fails.items()))))
        continue
    for reason, (hoped, need, expect) in sorted(fails.items()):
        if hoped < 0.97 * best[0]:
            total[reason] += 1
            rows.append((run, reason, '%d macrocells @ %.0f ns against the result %d @ %.0f ns: x%.2f' % (need, expect, best[1], best[2], hoped / best[0])))
    if slow and slow[0] < 0.97 * best[0]:
        total['SLOW'] += 1
        rows.append((run, 'SLOW', '%d macrocells fitted at %.0f ns, mapped for %.0f, against the result %d @ %.0f ns: x%.2f'
                     % (slow[1], slow[2], slow[3], best[1], best[2], slow[0] / best[0])))
print(', '.join('%s %d' % kv for kv in sorted(total.items())) or 'nothing lost')
for r in rows:
    print('  %-34s %-28s %s' % r)
