"""Silicon test of a counter whose outputs have an output enable (tests/rtl/voecnt.v; log 06, the
vendor's pad feedback): q[0] on P4 (bench D2), q[1] on P5 (bench D3), both enabled by OE1 (P84,
bench A5); clock GCLK2 (P2, bench D9 bursts), clear P1 (bench D8).

Each round clears the counter, counts it to a value q with the outputs on, turns them off, drives
the two pins from the bench to a value w, gives one clock, releases the pins, turns the outputs on
and reads them. Three readings of the round are told apart:
  source  the registers read themselves (q + 1), what the Verilog says;
  P4 pad  q[0] read back through its pin (q[0] := !w0, q[1] toggles when w0): a fit that feeds
          the register back through the pad, as the vendor fitter does for this design;
  pads    both bits read back through their pins (w + 1).
Arguments: the image directories (each with voecnt.jed; the SVF is written next to it), in the
order to program them; exit 0 if every image follows the source, 1 if not, 2 on a bench error.
  python3 tools/silicon/bench/exp_voecnt.py .scratch/silicon/voecnt/vendor .scratch/silicon/voecnt/ours
"""
import os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
TOOL = os.path.join(ROOT, 'target', 'release', 'atf15xx-tool')
P4, P5, CLR, CLK, OE = 2, 3, 8, 9, 19          # Uno lines


def readings(q, w):
    """The next value under each reading, from the count q and the driven pins w."""
    inc = lambda b0, b1: ((1 - b0) | ((b1 ^ b0) << 1))
    q0, q1, w0, w1 = q & 1, q >> 1, w & 1, w >> 1
    return {'source': inc(q0, q1), 'P4 pad': inc(w0, q1), 'pads': inc(w0, w1)}


def run(b, d):
    jed, svf = os.path.join(d, 'voecnt.jed'), os.path.join(d, 'voecnt.svf')
    subprocess.run([TOOL, 'svf', '-d', 'ATF1508AS:pv:' + jed, '-o', svf], check=True, capture_output=True)
    r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), svf, jed], capture_output=True, text=True)
    if ' 0 errors' not in r.stdout + r.stderr:
        print(r.stdout, r.stderr)
        return None
    pins = lambda: (lambda r: r[P4] | r[P5] << 1)(b.read())
    fits = {k: 0 for k in ('source', 'P4 pad', 'pads')}
    rounds = bad_count = 0
    for rep in range(2):
        for q in range(4):
            for w in range(4):
                b.mode(CLR, '1'); b.mode(CLR, '0')
                if q:
                    b.burst(q)
                if pins() != q:
                    bad_count += 1
                    print('  count to %d with the outputs on: read %d' % (q, pins()))
                    continue
                b.mode(OE, '0')
                b.mode(P4, str(w & 1)); b.mode(P5, str(w >> 1))
                b.burst(1)
                b.mode(P4, 'i'); b.mode(P5, 'i')
                b.mode(OE, '1')
                got = pins()
                exp = readings(q, w)
                rounds += 1
                for k, v in exp.items():
                    fits[k] += got == v
                if rep == 0:
                    print('  q=%d, pins driven to %d, one clock -> %d   (source %d, P4 pad %d, pads %d)'
                          % (q, w, got, exp['source'], exp['P4 pad'], exp['pads']))
    return rounds, bad_count, fits


b = Bench()
b.mode(P4, 'i'); b.mode(P5, 'i')
for p in (4, 5):                                # P81, P80: unused inputs, tied low
    b.mode(p, '0')
b.mode(CLR, '0'); b.mode(CLK, '0'); b.mode(OE, '1')
status = 0
for d in sys.argv[1:]:
    print('%s:' % d)
    r = run(b, d)
    if r is None:
        status = 2
        continue
    rounds, bad_count, fits = r
    whole = [k for k, v in fits.items() if v == rounds and rounds]
    print('  %d rounds (%d counts wrong with the outputs on); every round as: %s' % (rounds, bad_count, ', '.join(whole) or 'none'))
    ok = bad_count == 0 and whole == ['source']
    print('  %s' % ('PASS (the registers read themselves)' if ok else 'FAIL (not the source)'))
    status = max(status, 0 if ok else 1)
b.close()
sys.exit(status)
