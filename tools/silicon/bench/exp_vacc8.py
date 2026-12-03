"""Silicon test of an accumulator (tests/rtl/vacc8.v; spec F2.8 row 6a, F9.15): as T flip-flops
with foldbacks, as D flip-flops with the XOR's product term, and as D flip-flops whose XOR
term and sum read foldbacks, depending on the build. Adds 0x00, 0x62, 0x9d or 0xff (b0 = P81, b1 = P80) in random
bursts on GCLK2 from the power-up value 0 and compares all 8 registers (boundary-scan SAMPLE
through `atf15xx-tool sample --map`) and P4 = q[7], P5 = q[0] with the expected sum.
Run from anywhere after `cargo build -p atf15xx-tool`; programs .scratch/silicon/DIR/vacc8.{svf,jed},
DIR the first argument (default vacc8: tools/silicon/check.sh builds the design three ways)."""
import json, os, random, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
o = os.path.join(ROOT, '.scratch', 'silicon', sys.argv[1] if len(sys.argv) > 1 else 'vacc8')
TOOL = os.path.join(ROOT, 'target', 'debug', 'atf15xx-tool')
B0, B1 = 4, 5                       # Uno D4 -> P81, D5 -> P80
ADD = {(0, 0): 0x00, (1, 0): 0x62, (0, 1): 0x9d, (1, 1): 0xff}   # (b0, b1) -> addend


def value():
    """The accumulator read over JTAG (q[7] and q[0] are the output registers top and low)."""
    r = subprocess.run([TOOL, 'sample', '--json', '--map', o + '/vacc8.map.json'], capture_output=True, text=True, timeout=60, check=True)
    s = {x['name']: x['value'] for x in json.loads(r.stdout)['signals']}
    bit = lambda i: s['top'] if i == 7 else s['low'] if i == 0 else s['q[%d]' % i]
    return sum(int(bit(i)) << i for i in range(8))


b = Bench(); b.mode(2, 'i'); b.mode(3, 'i')
for p in (B0, B1, 9, 8, 19): b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), o + '/vacc8.svf', o + '/vacc8.jed'], capture_output=True, text=True)
assert ' 0 errors' in r.stdout + r.stderr, r.stdout + r.stderr
rnd = random.Random(8); bad = 0; n = 0
val = value()                       # 0 after programming
n += 1; bad += val != 0
print('after programming: %02x (expect 00)' % val)
for step in range(40):
    b0, b1 = rnd.randint(0, 1), rnd.randint(0, 1)
    b.mode(B0, str(b0)); b.mode(B1, str(b1))
    k = rnd.randint(1, 3); b.burst(k); val = (val + k * ADD[(b0, b1)]) & 0xff
    got = value(); pins = b.read()
    ok = got == val and pins[2] == (val >> 7) & 1 and pins[3] == val & 1
    n += 1; bad += not ok
    if not ok or step < 4:
        print('+%d x %02x -> expect %02x, JTAG reads %02x, P4/P5 %d/%d %s' % (k, ADD[(b0, b1)], val, got, pins[2], pins[3], 'OK' if ok else 'WRONG'))
    if not ok:
        val = got                   # go on from what the chip has
b.close()
print('accumulator on silicon: %d/%d checks -> %s' % (n - bad, n, 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
