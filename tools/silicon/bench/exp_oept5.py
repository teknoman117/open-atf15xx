"""Silicon: the output enable from PT5 (spec F2.8 rule 13, F2.3.2). Base design
`tools/silicon/designs/oept5.tt2`: Y on P4 (MC16) = b, enabled by PT5 = e & d (b = P1, e = P81,
d = P80; OE code 7). Each variant patches (Pt5Mux, Pt5Func) of MC16, is programmed, and the pin
is read as 0, 1 or Z (high impedance: the bench drives the line through its 1 kOhm to 0 and
to 1 and releases it; an undriven line, held by the bus keeper, reads what the bench drove)
for the 8 input values. The rule: with Pt5Func = 0 the enable is PT5's special-function line,
which carries PT5 only if Pt5Mux = 1; with PT5 in the sum (Pt5Mux = 0) the pin is never
enabled. With Pt5Func = 1 the pin is always enabled.
    target/release/atf15xx-tool fit tools/silicon/designs/oept5.tt2 -d P1508C84 -o .scratch/silicon/oept5/oept5
    python3 tools/silicon/bench/exp_oept5.py
Exit 0 when every variant matches the model ('ours')."""
import itertools, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
W = os.path.join(ROOT, '.scratch', 'silicon', 'oept5')
Y, E, D, B = 2, 4, 5, 8             # Uno D2 <-> P4; D4 -> P81; D5 -> P80; D8 -> P1


def hyps(b, e, d, mux, func):
    """The pin (0, 1 or 'Z') for candidate readings."""
    pt5 = e & d
    data = b | (0 if mux else pt5)  # PT5 is in the sum when Pt5Mux = 0
    return {
        'ours (rule 13)': data if func else (data if (mux and pt5) else 'Z'),
        'enable = PT5 whatever Pt5Mux': data if func else (data if pt5 else 'Z'),
        'always enabled with PT5 in the sum': data if (func or not mux) else (data if pt5 else 'Z'),
    }


b_ = Bench()
for p in (E, D, B, 9, 19): b_.mode(p, '0')
b_.mode(Y, 'i'); b_.mode(3, 'i')


def look(p):
    b_.mode(p, '0'); b_.mode(p, 'i'); r0 = b_.read()[p]
    b_.mode(p, '1'); b_.mode(p, 'i'); r1 = b_.read()[p]
    return 'Z' if (r0, r1) == (0, 1) else (r0 if r0 == r1 else '?')


bad = 0
for mux, func in ((1, 0), (0, 0), (1, 1), (0, 1)):
    jed = os.path.join(W, 'v%d%d.jed' % (mux, func)); svf = jed[:-4] + '.svf'
    subprocess.run([os.path.join(ROOT, 'target/release/atf15xx-sim'), 'mc', os.path.join(W, 'oept5.jed'), '-d', 'P1508C84', '-o', jed,
                    '--set', 'MC16.Pt5Mux=%d' % mux, '--set', 'MC16.Pt5Func=%d' % func], check=True, capture_output=True)
    subprocess.run([os.path.join(ROOT, 'target/release/atf15xx-tool'), 'svf', '-d', 'ATF1508AS:pv:' + jed, '-o', svf], check=True, capture_output=True)
    r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), svf, jed], capture_output=True, text=True)
    assert ' 0 errors' in r.stdout + r.stderr, r.stdout[-500:] + r.stderr[-500:]
    rows = []
    for bv, e, d in itertools.product((0, 1), repeat=3):
        for line, v in ((B, bv), (E, e), (D, d)): b_.mode(line, str(v))
        rows.append(((bv, e, d), look(Y)))
    fits = [h for h in hyps(0, 0, 0, mux, func) if all(hyps(bv, e, d, mux, func)[h] == got for (bv, e, d), got in rows)]
    ok = any('ours' in h for h in fits); bad += not ok
    print('Pt5Mux=%d Pt5Func=%d: b,e,d>pin %s | fits: %s' % (mux, func, ' '.join('%d%d%d>%s' % (k + (g,)) for k, g in rows), '; '.join(fits) or 'NONE'))
b_.close()
print('output enable from PT5 on silicon: %d/4 variants as modelled -> %s' % (4 - bad, 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
