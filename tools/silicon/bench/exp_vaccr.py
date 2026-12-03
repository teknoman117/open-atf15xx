"""Silicon test of foldbacks hosted on fast input registers (tests/rtl/vaccr.v; spec F2.8 row 3,
F9.15): an 8-bit accumulator as a lookahead adder over foldbacks, its two addend pins (P4, P5)
registered in their own macrocells, which host foldbacks of the adder. Sets the pins, clocks
in random bursts on GCLK2 and compares the accumulator, the two input registers
(boundary-scan SAMPLE through `atf15xx-tool sample --map`) and P81 = q[7] with the expected
values; the addend is one clock behind the pins.
Run from anywhere after `cargo build -p atf15xx-tool`; programs .scratch/silicon/vaccr/vaccr.{svf,jed}
(built by tools/silicon/check.sh)."""
import json, os, random, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
o = os.path.join(ROOT, '.scratch', 'silicon', 'vaccr')
TOOL = os.path.join(ROOT, 'target', 'debug', 'atf15xx-tool')
B0, B1, TOP = 2, 3, 4               # Uno D2 -> P4, D3 -> P5 (driven here); D4 <- P81
ADD = {(0, 0): 0x00, (1, 0): 0x62, (0, 1): 0x9d, (1, 1): 0xff}   # (r0, r1) -> addend


def state():
    """(accumulator, r0, r1) read over JTAG (q[7] is the output register top)."""
    r = subprocess.run([TOOL, 'sample', '--json', '--map', o + '/vaccr.map.json'], capture_output=True, text=True, timeout=60, check=True)
    s = {x['name']: int(x['value']) for x in json.loads(r.stdout)['signals']}
    return sum((s['top'] if i == 7 else s['q[%d]' % i]) << i for i in range(8)), s['r0'], s['r1']


b = Bench(); b.mode(TOP, 'i'); b.mode(5, 'i')
for p in (B0, B1, 9, 8, 19): b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), o + '/vaccr.svf', o + '/vaccr.jed'], capture_output=True, text=True)
assert ' 0 errors' in r.stdout + r.stderr, r.stdout + r.stderr
rnd = random.Random(9); bad = 0; n = 0
val, r0, r1 = state()               # all 0 after programming
n += 1; bad += (val, r0, r1) != (0, 0, 0)
print('after programming: %02x r0 %d r1 %d (expect 00 0 0)' % (val, r0, r1))
for step in range(40):
    b0, b1 = rnd.randint(0, 1), rnd.randint(0, 1)
    b.mode(B0, str(b0)); b.mode(B1, str(b1))
    k = rnd.randint(1, 3); b.burst(k)
    val = (val + ADD[(r0, r1)] + (k - 1) * ADD[(b0, b1)]) & 0xff   # the first clock adds the old registers
    r0, r1 = b0, b1
    got = state(); top = b.read()[TOP]
    ok = got == (val, r0, r1) and top == (val >> 7) & 1
    n += 1; bad += not ok
    if not ok or step < 4:
        print('pins %d%d, %d clocks -> expect %02x %d %d, JTAG reads %02x %d %d, P81 %d %s' % ((b0, b1, k, val, r0, r1) + got + (top, 'OK' if ok else 'WRONG')))
    if not ok:
        val, r0, r1 = got           # go on from what the chip has
b.close()
print('foldbacks on input registers on silicon: %d/%d checks -> %s' % (n - bad, n, 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
