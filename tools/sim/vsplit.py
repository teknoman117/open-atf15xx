#!/usr/bin/env python3
"""Turn a Verilog design into "gold" Verilog with the split pin interface (pN_in / pN_oe / pN_out).

  python3 tools/sim/vsplit.py --top T [--fit design.fit] [--acf design.acf] [--pin PORT=N ...] -o gold.v a.v [b.v ...]

Yosys reads and elaborates the design (`tribuf; proc; flatten; tribuf -logic; opt; memory`;
tribuf first because proc's opt_expr folds a constant-z mux arm as a don't-care), so the
gold model is the *Verilog semantics* of the source, not anything a fitter did. Then every bit
of every top-level port is bound to a device pin:
  input  bit            -> pN_in drives it;
  output bit            -> pN_oe = 1, pN_out = the bit;
  tri-state output/inout bit (a $tribuf with enable E and data D drives it)
                        -> pN_oe = E, pN_out = E & D, and every reader of the bit inside the
                           design sees the pad: E ? D : pN_in.
Registers without an initial value get 0 (`setundef -zero -init`, the device's power-up
value) unless --init free, where they stay undefined (X in simulation, free in formal).

Pin names: a bit `name[i]` of a vector port is called `namei` (as tools/sim/yosys2tt2.py
and the vendor .fit report name it). Pins come from, in increasing priority: the sources'
port attributes (`LOC`, `PIN` or `CHIP_PIN`, one pin per bit, lowest index first, as
atf15xx-yosys reads them), `set_io` lines of a constraints file (--acf, spec F7.5), the .fit
placement lines (`NAME is placed at pin N`, `NAME assigned to pin N`), and --pin PORT=N
(PORT = name, name[i] or namei). A .fit placement that contradicts an attribute or --acf pin is
an error (the fitter ignored a constraint). Unmapped output bits are an error; unmapped unused
inputs are dropped.
"""
import argparse, json, os, re, subprocess, sys


# The elaborating Yosys: the flow's pinned one (docker/yosys, in the sim image at /opt/yosys-elab),
# so gold and atf15xx-yosys read Verilog alike (async-reset latches, tri-states); $ATF_ELAB_YOSYS
# overrides, plain `yosys` otherwise.
ELAB_YOSYS = os.environ.get('ATF_ELAB_YOSYS') or (
    '/opt/yosys-elab/bin/yosys' if os.path.exists('/opt/yosys-elab/bin/yosys') else 'yosys')


def sanitize(n):
    n = n.lstrip('\\')
    n = re.sub(r'\[(\d+)\]', r'\1', n)
    n = re.sub(r'[^A-Za-z0-9_]', '_', n)
    if not re.match(r'[A-Za-z_]', n):
        n = 'N' + n
    return n


def expand(name):
    """`q[3:0]` -> q[0] .. q[3] (lowest index first, as atf15xx-yosys's constraints do)."""
    m = re.match(r'^(.*)\[(\d+):(\d+)\]$', name)
    if not m:
        return [name]
    lo, hi = sorted((int(m.group(2)), int(m.group(3))))
    return ['%s[%d]' % (m.group(1), i) for i in range(lo, hi + 1)]


def acf_place(text):
    """`set_io` (also `pin`, `loc`) lines of a constraints file: sanitised bit name -> pin."""
    place = {}
    for ln, raw in enumerate(text.splitlines(), 1):
        w = raw.split('#')[0].split()
        if len(w) < 3 or w[0].lower() not in ('set_io', 'pin', 'loc'):
            continue
        names = expand(w[1])
        if len(names) != len(w) - 2:
            sys.exit('vsplit: acf line %d: %d pins for %d bits: %s' % (ln, len(w) - 2, len(names), raw))
        for n, p in zip(names, w[2:]):
            place[sanitize(n)] = int(p)
    return place


def attr_pins(nn):
    """Pins from a netname's LOC / PIN / CHIP_PIN attribute (one per bit, lowest index first)."""
    for k, v in (nn.get('attributes') or {}).items():
        if k.lower() in ('loc', 'pin', 'chip_pin'):
            return [int(x) for x in re.split(r'[\s,]+', str(v).strip()) if x.isdigit()]
    return []


def fit_place(text):
    place = {}
    for m in re.finditer(r'^(\S+) (?:is placed at pin|assigned to pin)\s+(\d+)', text.replace('\r', ''), re.M):
        place[m.group(1)] = int(m.group(2))
    return place


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0], epilog=__doc__.split('\n', 2)[2],
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('sources', nargs='+')
    ap.add_argument('--top', required=True)
    ap.add_argument('--fit', help='fitter report with pin placement')
    ap.add_argument('--acf', help='constraints file (set_io lines)')
    ap.add_argument('--pin', action='append', default=[], help='PORT=N (repeatable)')
    ap.add_argument('--init', choices=['zero', 'free'], default='zero')
    ap.add_argument('--module', default='gold')
    ap.add_argument('-o', '--output', required=True)
    ap.add_argument('--work', default='.', help='directory for intermediate files')
    a = ap.parse_args()
    os.makedirs(a.work, exist_ok=True)
    fit = fit_place(open(a.fit, errors='replace').read()) if a.fit else {}
    acf = acf_place(open(a.acf, errors='replace').read()) if a.acf else {}
    given = {}
    for p in a.pin:
        k, _, v = p.partition('=')
        given[sanitize(k)] = int(v)
    pre = os.path.join(a.work, 'vsplit_pre.json')
    ys = ['read_verilog -sv %s' % ' '.join('"%s"' % s for s in a.sources),
          'hierarchy -check -top %s' % a.top, 'tribuf', 'proc', 'flatten', 'tribuf -logic', 'opt -keepdc', 'memory', 'opt_clean']
    if a.init == 'zero':
        ys.append('setundef -zero -init')
    else:
        ys.append('setundef -zero')      # x constants are don't-cares; initial values stay undefined
    ys.append('write_json %s' % pre)
    r = subprocess.run([ELAB_YOSYS, '-q', '-l', os.path.join(a.work, 'vsplit.log'), '-p', '; '.join(ys)],
                       capture_output=True, text=True)
    if r.returncode:
        sys.exit('vsplit: yosys failed:\n' + r.stdout[-2000:] + r.stderr[-2000:])
    j = json.load(open(pre))
    mod = j['modules'][a.top]
    # pins: attributes < --acf < .fit (which must agree with both) < --pin
    place = {}
    for pn, p in mod['ports'].items():
        nn = mod['netnames'].get(pn, {})
        off, upto, w = nn.get('offset', 0), nn.get('upto', 0), len(p['bits'])
        locs = attr_pins(nn)
        names = [sanitize(pn if w == 1 else '%s[%d]' % (pn, off + (w - 1 - i if upto else i))) for i in range(w)]
        # LOC lists pins for the bits lowest index first
        by_index = sorted(range(w), key=lambda i: off + (w - 1 - i if upto else i))
        for k, i in enumerate(by_index):
            if k < len(locs):
                place[names[i]] = locs[k]
    place.update(acf)
    for nm, pin in fit.items():
        if nm in place and place[nm] != pin:
            sys.exit('vsplit: the fit report puts %s on pin %d, but its constraint says pin %d' % (nm, pin, place[nm]))
    place.update(fit)
    place.update(given)
    nxt = [max([b for nn in mod['netnames'].values() for b in nn['bits'] if isinstance(b, int)] + [1]) + 1]

    def new_bit():
        nxt[0] += 1
        return nxt[0]

    tri = {}                      # bit -> (cell name, enable bit, data bit)
    for cn, c in mod['cells'].items():
        if c['type'] == '$tribuf':
            en = c['connections']['EN'][0]
            for d, y in zip(c['connections']['A'], c['connections']['Y']):
                tri[y] = (cn, en, d)
    new_ports, missing = {}, []
    cells = mod['cells']
    drop_tri = set()
    used = {}
    for pn, p in mod['ports'].items():
        # Verilog bit index: Yosys lists bits LSB first; `offset`/`upto` give the declared range
        # (e.g. `input [15:10] a` -> offset 10), so bit k of the list is a[offset + k]
        nn = mod['netnames'].get(pn, {})
        off, upto, w = nn.get('offset', 0), nn.get('upto', 0), len(p['bits'])
        for i, b in enumerate(p['bits']):
            idx = off + (w - 1 - i if upto else i)
            nm = sanitize(pn if len(p['bits']) == 1 else '%s[%d]' % (pn, idx))
            pin = place.get(nm)
            if pin is None:
                if p['direction'] != 'input':
                    missing.append(nm)
                continue
            if pin in used:
                sys.exit('vsplit: %s and %s are both on pin %d' % (used[pin], nm, pin))
            used[pin] = nm
            if p['direction'] == 'input':
                new_ports['p%d_in' % pin] = {'direction': 'input', 'bits': [b]}
                continue
            pin_in = new_bit()
            new_ports['p%d_in' % pin] = {'direction': 'input', 'bits': [pin_in]}
            if b in tri:
                cn, en, d = tri[b]
                drop_tri.add(cn)
                o = new_bit()
                cells['vsplit_out_%d' % pin] = {
                    'hide_name': 0, 'type': '$and', 'parameters': {'A_SIGNED': 0, 'B_SIGNED': 0, 'A_WIDTH': 1, 'B_WIDTH': 1, 'Y_WIDTH': 1},
                    'attributes': {}, 'port_directions': {'A': 'input', 'B': 'input', 'Y': 'output'},
                    'connections': {'A': [en], 'B': [d], 'Y': [o]}}
                cells['vsplit_pad_%d' % pin] = {
                    'hide_name': 0, 'type': '$mux', 'parameters': {'WIDTH': 1}, 'attributes': {},
                    'port_directions': {'A': 'input', 'B': 'input', 'S': 'input', 'Y': 'output'},
                    'connections': {'A': [pin_in], 'B': [d], 'S': [en], 'Y': [b]}}
                new_ports['p%d_oe' % pin] = {'direction': 'output', 'bits': [en]}
                new_ports['p%d_out' % pin] = {'direction': 'output', 'bits': [o]}
            else:
                new_ports['p%d_oe' % pin] = {'direction': 'output', 'bits': ['1']}
                new_ports['p%d_out' % pin] = {'direction': 'output', 'bits': [b]}
    if missing:
        sys.exit('vsplit: no pin for output(s) %s (give --fit or --pin)' % ', '.join(missing))
    for cn in drop_tri:
        c = cells[cn]
        left = [y for y in c['connections']['Y'] if y not in {b for b in tri if tri[b][0] == cn and
                                                             any(b in np['bits'] for np in new_ports.values())}]
        del cells[cn]
        if left:
            pass  # bits of a tri-state bus that are not on a pin: undriven (Z) inside the design
    mod['ports'] = dict(sorted(new_ports.items(), key=lambda kv: (int(re.match(r'p(\d+)', kv[0]).group(1)), kv[0])))
    for nn in mod['netnames'].values():
        nn['hide_name'] = nn.get('hide_name', 0)
    for pn, p in mod['ports'].items():
        mod['netnames'][pn] = {'hide_name': 0, 'bits': p['bits'], 'attributes': {}}
    out = {'creator': 'vsplit', 'modules': {a.module: mod}}
    post = os.path.join(a.work, 'vsplit_post.json')
    json.dump(out, open(post, 'w'))
    r = subprocess.run([ELAB_YOSYS, '-q', '-p', 'read_json %s; opt_clean; write_verilog -noattr %s' % (post, a.output)],
                       capture_output=True, text=True)
    if r.returncode:
        sys.exit('vsplit: yosys write failed:\n' + r.stdout[-2000:] + r.stderr[-2000:])
    text = latches_nonblocking(open(a.output).read())
    open(a.output, 'w').write(text)
    print('vsplit: %s -> %s (%d pins)' % (a.top, a.output, len(used)))


def latches_nonblocking(v):
    """Latches (`always @*` blocks of write_verilog) with non-blocking assignments, as the JED
    emitter writes them (atf15xx-sim, docs/architecture/sim/02-verilog.md): a latch opened by a
    clock edge then changes after every flip-flop clocked by that edge has sampled it, as on the
    chip. With blocking assignments the simulator may let the flip-flop see the new value (a race,
    seen on examples/motioncontroller's input synchroniser, 2026-11-29). Each latch block is also
    repeated as `initial #0`: `always @*` waits for its first input change, so a latch open from
    time zero would otherwise show its initial value instead of D (as in the JED emitter)."""
    out, block = [], None
    for line in v.split('\n'):
        if block is not None:
            if re.match(r'^\s+(?:else\s+)?if\b|^\s+else\b', line):
                # the first `=` that is not part of ==, <=, >=, != is the assignment
                line = re.sub(r'(?<![=!<>])=(?!=)', '<=', line, count=1)
                block.append(line)
                out.append(line)
                continue
            if len(block) > 1:
                out.extend(T0_OPEN + ['  initial #0'] + block[1:] + T0_CLOSE)
            block = None
        if re.match(r'^\s*always @\*\s*$', line):
            block = [line]
        out.append(line)
    if block is not None and len(block) > 1:
        out.extend(T0_OPEN + ['  initial #0'] + block[1:] + T0_CLOSE)
    return '\n'.join(out)


# Icarus Verilog only (it predefines __ICARUS__): Yosys rejects non-constant initial blocks, and
# Verilator evaluates latches at time 0 itself
T0_OPEN = ['`ifdef __ICARUS__']
T0_CLOSE = ['`endif']


if __name__ == '__main__':
    main()
