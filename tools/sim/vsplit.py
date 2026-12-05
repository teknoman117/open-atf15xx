#!/usr/bin/env python3
"""Turn a Verilog design into "gold" Verilog with the split pin interface (pN_in / pN_oe / pN_out).

  python3 tools/sim/vsplit.py --top T [--fit design.fit] [--acf design.acf] [--pin PORT=N ...] -o gold.v a.v [b.v ...]

Yosys reads and elaborates the design (`insbuf; tribuf; proc; techmap pmux_z; insbuf; flatten;
tribuf; opt; memory`; tribuf first because proc's opt_expr folds a constant-z mux arm as a
don't-care; insbuf because Yosys makes one net of the two sides of `assign y = x;`, see below,
before proc, which moves readers from one side to the other, and after it for the assignments
proc makes of `always @*` blocks), so the
gold model is the *Verilog semantics* of the source, not anything a fitter did. Then every bit
of every top-level port is bound to a device pin:
  input  bit            -> pN_in drives it;
  output bit            -> pN_oe = 1, pN_out = the bit;
  tri-state output/inout bit, enabled when E with data D
                        -> pN_oe = E, pN_out = E & D, and every reader of the bit inside the
                           design sees the pad: E ? D : pN_in.
An output that nothing drives is taken as driven low (the flow's choice, with a warning; in
Verilog it is high impedance, and tools/sim/srcsim.py leaves such a pin out).
Tri-state values (E, D) are worked out here, on the elaborated netlist, for any shape of the
source (spec sim/03 §E1a; not by Yosys's `tribuf -logic`, which gives a `'z` behind a
multiplexer a driven value):
  one $tribuf           -> E its enable, D its data;
  several on one net    -> E = any enable, D = the OR of the enabled data; two enabled with
                           different data are a conflict (X in the source);
  a $mux of such values -> E and D selected by the multiplexer (a plain input: E = 1);
  `assign y = x;`       -> a driver of y with x's E and D; where x is a pin (or not tri-state)
                           it drives y always, with the pin's level: `assign y = io;` puts
                           the level of the pin io on y, and y is not released with io
                           (kept as a buffer cell `atf15xx_buf` through elaboration: a module's
                           direct connections onto its output ports);
  a net without a pin   -> its readers get D ('z reads as a don't-care).
If a conflict is possible, gold gets an output `no_conflict` (0 while some tri-state net has
one): tools/sim/equiv.py proves under the assumption that it stays 1 and says so.
Registers without an initial value get 0 (`setundef -zero -init`, the device's power-up
value) unless --init free, where they stay undefined (X in simulation, free in formal).
Don't-cares: where the elaborated design has `x` constants, gold gets an output `pN_x` for
every pin whose value can depend on one (1 there: the pin is not compared; tools/sim/xrail.py,
spec sim/03 §E1c); the value itself is taken with every x as 0.

Pin names: a bit `name[i]` of a vector port is called `namei` (as tools/sim/yosys2tt2.py
and the vendor .fit report name it). Pins come from, in increasing priority: the sources'
port attributes (`LOC`, `PIN` or `CHIP_PIN`, one pin per bit, lowest index first, as
atf15xx-yosys reads them), `set_io` lines of a constraints file (--acf, spec F7.5), the .fit
placement lines (`NAME is placed at pin N`, `NAME assigned to pin N`), and --pin PORT=N
(PORT = name, name[i] or namei). A .fit placement that contradicts an attribute or --acf pin is
an error (the fitter ignored a constraint). Unmapped output bits are an error, and so are
unmapped inputs that the elaborated design reads; unmapped unused inputs are dropped.
"""
import argparse, json, os, re, subprocess, sys


# The elaborating Yosys: the one on the PATH, as atf15xx-tool build uses it, so gold and the flow
# read Verilog alike (async-reset latches, tri-states; the dev image's is the flow's pinned one);
# $ATF_ELAB_YOSYS overrides.
ELAB_YOSYS = os.environ.get('ATF_ELAB_YOSYS') or 'yosys'
PMUX_Z = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'atf15xx-yosys', 'data', 'pmux_z.v')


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
    # `assign y = x;` onto an output port as a cell: Yosys would make x and y one net, and a
    # continuous assignment drives y with x's value, it does not join them
    insbuf = 'insbuf -buf atf15xx_buf A Y o:*'
    ys = ['read_verilog -sv %s' % ' '.join('"%s"' % s for s in a.sources),
          'hierarchy -check -top %s' % a.top, insbuf, 'tribuf', 'proc',
          # a `case` with a 'z branch: its $pmux (constant 'z input) as two-way multiplexers, which
          # tribuf turns into tri-state buffers (the rewrite is a `case` written as nested `?:`)
          'techmap -autoproc -map "%s" t:$pmux' % PMUX_Z,
          insbuf,
          'flatten', 'tribuf', 'opt -keepdc', 'memory', 'opt_clean']
    # (the x constants stay in: where the model's value depends on one is worked out below)
    ys.append('write_json %s' % pre)
    r = subprocess.run([ELAB_YOSYS, '-q', '-l', os.path.join(a.work, 'vsplit.log'), '-p', '; '.join(ys)],
                       capture_output=True, text=True)
    if r.returncode:
        sys.exit('vsplit: yosys failed:\n' + r.stdout[-2000:] + r.stderr[-2000:])
    j = json.load(open(pre))
    mod = j['modules'][a.top]
    # don't-cares of the source: x constants that a cell reads
    dont_care = sum(b == 'x' for c in mod['cells'].values() for p, bs in c['connections'].items()
                    if c.get('port_directions', {}).get(p) == 'input' for b in bs)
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

    cells = mod['cells']
    # tri-state values: the drivers of each net, and the multiplexers that may select them
    drivers, muxes = {}, {}       # bit -> [(enable, data)]; bit -> (a, b, select)
    bufs = {}                     # bit -> [the right-hand sides of its `assign`s]
    for cn, c in cells.items():
        k = c['connections']
        if c['type'] == 'atf15xx_buf':
            c['port_directions'] = {'A': 'input', 'Y': 'output'}
            bufs.setdefault(k['Y'][0], []).append(k['A'][0])
        elif c['type'] == '$tribuf':
            for d, y in zip(k['A'], k['Y']):
                drivers.setdefault(y, []).append((k['EN'][0], d))
        elif c['type'] == '$mux':
            for x, y, z in zip(k['A'], k['B'], k['Y']):
                muxes[z] = (x, y, k['S'][0])
    made = [0]

    def gate(kind, **conn):
        made[0] += 1
        y = new_bit()
        par = {'WIDTH': 1} if kind == '$mux' else {'A_SIGNED': 0, 'A_WIDTH': 1, 'Y_WIDTH': 1}
        if kind in ('$and', '$or', '$xor'):
            par.update({'B_SIGNED': 0, 'B_WIDTH': 1})
        dirs = {p: 'input' for p in conn}
        dirs['Y'] = 'output'
        cells['vsplit_tri_%d' % made[0]] = {'hide_name': 0, 'type': kind, 'parameters': par, 'attributes': {},
                                            'port_directions': dirs, 'connections': dict({p: [b] for p, b in conn.items()}, Y=[y])}
        return y

    def g_and(x, y):
        return '0' if '0' in (x, y) else y if x == '1' else x if y == '1' or x == y else gate('$and', A=x, B=y)

    def g_or(x, y):
        return '1' if '1' in (x, y) else y if x == '0' else x if y == '0' or x == y else gate('$or', A=x, B=y)

    def g_xor(x, y):
        return '0' if x == y else gate('$xor', A=x, B=y)

    def g_mux(x, y, s):
        return x if x == y else gate('$mux', A=x, B=y, S=s)

    tri_memo, value = {}, {}

    port_bits = {b for p in mod['ports'].values() for b in p['bits']}

    def is_tri(b):
        if b not in tri_memo:
            tri_memo[b] = False            # (a loop through multiplexers is not a tri-state)
            tri_memo[b] = (b in drivers or any(carries(x) for x in bufs.get(b, []))
                           or (b in muxes and (carries(muxes[b][0]) or carries(muxes[b][1]))))
        return tri_memo[b]

    def carries(b):
        """Does the bit hand a tri-state value to its readers? Not a port: its readers see the pad."""
        return b not in port_bits and is_tri(b)

    def tri_input(b):
        """(enable, data, conflict) of a bit as an input of a driver or multiplexer."""
        return tri_value(b) if carries(b) else ('1', b, '0')

    def tri_value(b):
        """(enable, data, conflict) of a bit; a plain bit is always enabled."""
        if not is_tri(b):
            return ('1', b, '0')
        if b in value:
            if value[b] is None:
                sys.exit('vsplit: a tri-state value that depends on itself')
            return value[b]
        value[b] = None
        if b in drivers or b in bufs:
            if b in muxes:
                sys.exit('vsplit: a net with a tri-state driver and another driver')
            ds = [(e,) + tri_input(d)[1:] for e, d in drivers.get(b, [])] + [tri_input(x) for x in bufs.get(b, [])]
            en, data, conflict = '0', '0', '0'
            for i, (e, d, x) in enumerate(ds):
                en, data = g_or(en, e), g_or(data, g_and(e, d))
                conflict = g_or(conflict, g_and(e, x))
                for e2, d2, _ in ds[:i]:
                    conflict = g_or(conflict, g_and(g_and(e, e2), g_xor(d, d2)))
            if len(ds) == 1:
                en, data = ds[0][0], ds[0][1]
        else:
            x, y, s = muxes[b]
            (ex, dx, cx), (ey, dy, cy) = tri_input(x), tri_input(y)
            en, data, conflict = g_mux(ex, ey, s), g_mux(dx, dy, s), g_mux(cx, cy, s)
        value[b] = (en, data, conflict)
        return value[b]

    tri = {}                      # bit -> (enable bit, data bit)
    conflicts = []
    for b in list(drivers) + [z for z in list(muxes) + list(bufs) if z not in drivers and is_tri(z)]:
        en, data, conflict = tri_value(b)
        tri[b] = (en, data)
        if conflict != '0':
            conflicts.append(conflict)
    # the old drivers off their nets, and the readers of a tri-state net without a pin onto its data
    for cn in [cn for cn, c in cells.items() if c['type'] == '$tribuf' or (c['type'] == 'atf15xx_buf' and c['connections']['Y'][0] in tri)]:
        del cells[cn]
    for c in cells.values():
        if c['type'] == 'atf15xx_buf':
            # a plain assignment (or one that reads a pin): the value, always driven
            c['type'], c['parameters'] = '$pos', {'A_SIGNED': 0, 'A_WIDTH': 1, 'Y_WIDTH': 1}
    for cn, c in cells.items():
        k = c['connections']
        if c['type'] == '$mux' and not cn.startswith('vsplit_tri_') and any(y in tri for y in k['Y']):
            k['Y'] = [new_bit() if y in tri else y for y in k['Y']]
        for p, d in c['port_directions'].items():
            if d == 'input':
                k[p] = [tri[b][1] if b in tri and b not in port_bits else b for b in k[p]]
    new_ports, missing = {}, []
    used = {}
    port_pins = []                # for tools/sim/srcsim.py: each port's pins, bit 0 of the list first
    read_bits = {b for c in cells.values() for p, d in c['port_directions'].items() if d == 'input' for b in c['connections'][p]}
    driven_bits = {b for c in cells.values() for p, d in c['port_directions'].items() if d == 'output' for b in c['connections'][p]}
    driven_bits |= {b for p in mod['ports'].values() if p['direction'] == 'input' for b in p['bits']}
    unread, undriven = [], []
    for pn, p in mod['ports'].items():
        # Verilog bit index: Yosys lists bits LSB first; `offset`/`upto` give the declared range
        # (e.g. `input [15:10] a` -> offset 10), so bit k of the list is a[offset + k]
        nn = mod['netnames'].get(pn, {})
        off, upto, w = nn.get('offset', 0), nn.get('upto', 0), len(p['bits'])
        port_pins.append({'name': pn, 'direction': p['direction'], 'pins': [], 'bits': [], 'undriven': []})
        for i, b in enumerate(p['bits']):
            idx = off + (w - 1 - i if upto else i)
            nm = sanitize(pn if len(p['bits']) == 1 else '%s[%d]' % (pn, idx))
            pin = place.get(nm)
            port_pins[-1]['pins'].append(pin)
            port_pins[-1]['bits'].append(nm)
            # an output that nothing drives: high impedance in Verilog; the flow drives it low
            # (with a warning), and so does gold (tools/sim/srcsim.py leaves the pin out)
            floats = p['direction'] == 'output' and isinstance(b, int) and b not in driven_bits and b not in tri
            port_pins[-1]['undriven'].append(floats)
            if floats:
                undriven.append(nm)
                b = '0'
            # (an inout that nothing drives is an input)
            as_input = p['direction'] == 'input' or (p['direction'] == 'inout' and isinstance(b, int) and b not in driven_bits and b not in tri)
            if pin is None:
                if not as_input:
                    missing.append(nm)
                elif b in read_bits:
                    unread.append(nm)
                continue
            if pin in used:
                sys.exit('vsplit: %s and %s are both on pin %d' % (used[pin], nm, pin))
            used[pin] = nm
            if as_input:
                new_ports['p%d_in' % pin] = {'direction': 'input', 'bits': [b]}
                continue
            pin_in = new_bit()
            new_ports['p%d_in' % pin] = {'direction': 'input', 'bits': [pin_in]}
            if b in tri:
                en, d = tri[b]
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
    if undriven:
        print('vsplit: note: nothing drives the output(s) %s: taken as driven low, as the flow builds them' % ', '.join(undriven))
    if unread:
        # (an input the fit report does not place is one the fitted design does not read)
        sys.exit('vsplit: the design reads input(s) %s, which have no pin: the fit does not use them (or give --pin)' % ', '.join(unread))
    info = {'top': a.top, 'sources': [os.path.abspath(s) for s in a.sources], 'ports': port_pins, 'dont_care': dont_care}
    json.dump(info, open(os.path.join(a.work, 'vsplit_ports.json'), 'w'), indent=1)
    if conflicts:
        # 0 while two drivers of some tri-state net are on with different data
        bad = '0'
        for c in conflicts:
            bad = g_or(bad, c)
        new_ports['no_conflict'] = {'direction': 'output', 'bits': [gate('$not', A=bad)]}
    mod['ports'] = dict(sorted(new_ports.items(), key=lambda kv: (int(re.match(r'p(\d+)', kv[0]).group(1)) if kv[0][0] == 'p' else 10 ** 6, kv[0])))
    for nn in mod['netnames'].values():
        nn['hide_name'] = nn.get('hide_name', 0)
    for pn, p in mod['ports'].items():
        mod['netnames'][pn] = {'hide_name': 0, 'bits': p['bits'], 'attributes': {}}
    out = {'creator': 'vsplit', 'modules': {a.module: mod}}
    post = os.path.join(a.work, 'vsplit_post.json')
    json.dump(out, open(post, 'w'))
    # registers without an initial value start at 0 (the device's power-on reset); --init free
    # leaves them open. The x constants that are left become 0
    undef = 'setundef -zero -init' if a.init == 'zero' else 'setundef -zero'

    def yosys(script, what):
        r = subprocess.run([ELAB_YOSYS, '-q', '-p', script], capture_output=True, text=True)
        if r.returncode:
            sys.exit('vsplit: yosys %s failed:\n' % what + r.stdout[-2000:] + r.stderr[-2000:])

    masked = None
    if dont_care:
        # where the source's value depends on an x, a fit may drive anything: the model as fine
        # gates (no `opt`, which would settle the x), and a second rail for "undefined" on
        # them (tools/sim/xrail.py, spec sim/03 §E1c)
        import xrail
        fine = os.path.join(a.work, 'vsplit_fine.json')
        yosys('read_json %s; opt_clean; techmap; dfflegalize -cell $_DFF_?_ 01 -cell $_DFF_?P?_ 01 -cell $_DFFSR_?PP_ 01 '
              '-cell $_DLATCH_P_ 01 -cell $_DLATCH_PP?_ 01 -cell $_DLATCHSR_PPP_ 01; opt_clean; write_json %s' % (post, fine), 'techmap')
        fj = json.load(open(fine))
        try:
            masked = xrail.add(fj['modules'][a.module])
            json.dump(fj, open(post, 'w'))
        except xrail.Unsupported as e:
            print('vsplit: note: no second rail for the don\'t-cares (%s): they are taken as 0' % e)
    yosys('read_json %s; %s; opt_clean; write_verilog -noattr %s' % (post, undef, a.output), 'write')
    text = latches_nonblocking(open(a.output).read())
    open(a.output, 'w').write(text)
    if dont_care:
        info['undefined_pins'] = masked
        json.dump(info, open(os.path.join(a.work, 'vsplit_ports.json'), 'w'), indent=1)
        print('vsplit: note: the source has %d don\'t-care (x) bits: %s' % (dont_care, 'taken as 0' if masked is None else
              'no pin depends on them' if not masked else 'pin(s) %s are undefined where their value depends on one' % ', '.join(map(str, masked))))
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
