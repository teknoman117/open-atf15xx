"""The delay of a pin read back by the logic (spec F8.5 item 3: a pad that its macrocell drives
carries the output through the output buffer, tOD, and the pad's input buffer, tIO), measured
with two ring oscillators on the ATF1508AS-PLCC84:

  feedback ring  MC50 (no pin): x = !x through the macrocell feedback (tUIM + tLAD + tCOMB per
                 half period);
  pin ring       MC37 (pin 30, not wired on the bench): x = !pad, its output enabled, so the loop
                 runs through the output buffer and the pin's input buffer as well.

Each ring clocks a ripple counter of 13 D flip-flops (PT4 clocks, D = !Q), whose last stage is on
P4 (feedback ring, bench D2) or P5 (pin ring, bench D3); the bench counts their rising edges for a
second. Two images: the pin ring's output with slow slew (the default) and with fast slew.

The bench's count is stretched: its one-second window is a busy loop (`_delay_ms`) that the
pin-change interrupts slow down, by k per counted edge, so a count c of a true rate f is
f / (1 - k f), and f = c / (1 + k c). A first image calibrates k without assuming the
oscillator's frequency: the bench's 66.6 MHz oscillator (GCLK1, P83) into the same kind of ripple
counter, tapped after 12 stages (P4) and 13 (P5), whose true rates are f and f / 2:
1/c13 - 1/c12 = 1/f, k = 1/f - 1/c12 (2026-12-03: k = 9.3 us, the oscillator 66.67 MHz).

Images written in the configuration text form (spec C2) and built with `atf15xx-tool config
build` into .scratch/silicon/ring/; all keep JTAG (program.sh checks).

  python3 tools/silicon/bench/exp_ring.py
"""
import os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
TOOL = os.path.join(ROOT, 'target', 'release', 'atf15xx-tool')
OUT = os.path.join(ROOT, '.scratch', 'silicon', 'ring')
STAGES = 13
# datasheet maxima at -10 (atf15xx-arch/data/timing.json): tUIM 1, tLAD 5, tCOMB 2; tOD3 5
# (slow slew), tOD1 1 (fast), tIO 0
PREDICT = {'slow': (8.0, 13.0), 'fast': (8.0, 9.0)}


def image(slew):
    s = ['format = "atf15xx-config/1"', 'family = "ATF1508AS"', 'device = "ATF1508AS-PLCC84"', '']

    def ring(mc, through, pin_out):
        lit = '!MC%d.pad' % mc if through == 'pad' else '!MC%d.fb' % mc
        s.extend(['[mc.%d]' % mc, 'pt1 = "%s"' % lit, 'pt_power = "on"'])
        if pin_out:
            s.extend(['oe_mux = "pt5"', 'slew = "%s"' % slew])
        s.append('')

    def chain(src, stages, pins):
        """a ripple counter from `src` (None: GCLK1); the macrocells in `pins` drive their pins"""
        prev = src
        for mc in stages:
            if prev is None:
                s.extend(['[mc.%d]' % mc, 'pt1 = "!MC%d.fb"' % mc, 'pt4_func = "ce"', 'gclk_mux = "gclk1"'])
            else:
                s.extend(['[mc.%d]' % mc, 'pt1 = "!MC%d.fb"' % mc, 'pt4 = "MC%d.fb"' % prev, 'pt4_mux = "special"'])
            s.extend(['pt_power = "on"', 'storage = "ff"', 'fb_mux = "reg"'])
            if mc in pins:
                s.extend(['o_mux = "reg"', 'oe_mux = "pt5"', 'slew = "fast"'])
            s.append('')
            prev = mc

    if slew == 'cal':
        # the oscillator, 12 stages to P4 (MC16), the 13th on P5 (MC14)
        chain(None, list(range(81, 92)) + [16, 14], (16, 14))
    else:
        ring(50, 'fb', False)
        chain(50, list(range(81, 81 + STAGES - 1)) + [16], (16,))    # P4 (bench D2)
        ring(37, 'pad', True)                                         # through pin 30
        chain(37, list(range(65, 65 + STAGES - 1)) + [14], (14,))    # P5 (bench D3)
    return '\n'.join(s) + '\n'


def build(slew):
    os.makedirs(OUT, exist_ok=True)
    toml, jed, svf = (os.path.join(OUT, 'ring_%s.%s' % (slew, x)) for x in ('toml', 'jed', 'svf'))
    open(toml, 'w').write(image(slew))
    subprocess.run([TOOL, 'config', 'build', toml, '-o', jed], check=True, capture_output=True)
    subprocess.run([TOOL, 'svf', '-d', 'ATF1508AS:pv:' + jed, '-o', svf], check=True, capture_output=True)
    return svf, jed


b = Bench()
b.mode(2, 'i'); b.mode(3, 'i')
for p in (4, 5, 8, 9, 19):                    # P81, P80 unused; GCLR, GCLK2/OE2, OE1 tied low
    b.mode(p, '0')
bad = 0
k = None
for slew in ('cal', 'slow', 'fast'):
    svf, jed = build(slew)
    r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), svf, jed], capture_output=True, text=True)
    if ' 0 errors' not in r.stdout + r.stderr:
        print(r.stdout, r.stderr)
        sys.exit(2)
    counts = {2: [], 3: []}
    for _ in range(3):
        for pin in (2, 3):
            counts[pin].append(b.count(pin, 1000))
    c2, c3 = (sorted(counts[p])[1] for p in (2, 3))
    if not c2 or not c3:
        print('%s: nothing counted (%r)' % (slew, counts))
        bad += 1
        continue
    if slew == 'cal':
        f12 = 1 / (1 / c3 - 1 / c2)
        k = 1 / f12 - 1 / c2
        osc = f12 * 2 ** 12
        ok = abs(osc / 66.6e6 - 1) < 0.005
        bad += not ok
        print('calibration: counts %r (/2^12) and %r (/2^13): the oscillator %.2f MHz (%s), the count stretched by %.2f us per edge'
              % (counts[2], counts[3], osc / 1e6, 'as the bench has it' if ok else 'NOT 66.6 MHz', k * 1e6))
        continue
    f_fb, f_pad = (c / (1 + k * c) * 2 ** STAGES for c in (c2, c3))
    h_fb, h_pad = 1e9 / (2 * f_fb), 1e9 / (2 * f_pad)
    p_fb, p_pad = PREDICT[slew]
    print('%s slew: feedback ring %.2f MHz (half period %.2f ns), pin ring %.2f MHz (%.2f ns): the pin adds %+.2f ns'
          % (slew, f_fb / 1e6, h_fb, f_pad / 1e6, h_pad, h_pad - h_fb))
    print('  counts per second (x %d, corrected): D2 %r, D3 %r; the model at -10 (maxima): %.0f and %.0f ns, the pin adds %.0f ns'
          % (2 ** STAGES, counts[2], counts[3], p_fb, p_pad, p_pad - p_fb))
b.close()
sys.exit(1 if bad else 0)
