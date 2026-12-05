"""The Verilog source itself, simulated against the fuse map's model (spec sim/03 §E1b).

Every other check of a Verilog design compares the fuse map with `gold.v`, which Yosys wrote
from the source (tools/sim/vsplit.py): a reading of the source that both sides share is not
seen there. Here the source files go to Icarus Verilog untouched, a second front end with four
values and drive strengths, next to the fuse map's model (`atf15xx-sim verilog`), on the same
random stimulus as tools/sim/equiv.py's simulation.

Pins. Each bit of a port of the top module is a testbench wire. An input bit is driven by its
pin's stimulus; an output or inout bit carries the stimulus with *weak* strength, so that the
design's own drivers win and a released pin reads what the board puts on it. What the source
does with a pin is read from the wire's strength (`%v`):
  St0 / St1     the source drives the pin (two drivers with different data: StX, undefined);
  We0 / We1     the source has released it (only the weak stimulus is left): high impedance;
  HiZ           released, and no stimulus on this pin.
A sample is *defined* when the source's value is 0, 1 or released; an X (a conflict, a register
that never got a value, a memory, a latch not yet open) leaves the fuse map free, as in
equiv.py's simulation, and the number of defined samples is reported.

Power-up. The device's registers start at 0 and its pins are steady; in Verilog a register
without an initial value is X and nothing has run. So:
  time 0   every input goes X -> 0, which runs the combinational blocks (and is a falling edge
           to anything that waits for one: registers on a falling clock load here, wrongly);
  time 1   every flip-flop gets its initial value: the one the source declares (as Icarus has
           it before anything runs, from a first run with the inputs left X) or 0. A flip-flop
           whose asynchronous reset or set is asserted now keeps what its block gave it. The
           assignments repeat until nothing changes (a register may clock another).
Which variables are flip-flops, and their asynchronous controls, is read from Yosys's
elaboration (`vsplit_pre.json`): names only. A flip-flop missed there stays X in this
simulation, which shows as undefined samples, not as a pass.

A flip-flop with an asynchronous set *and* reset is where Verilog's simulation and every
synthesis part: `always @(posedge clk or posedge s or posedge r)` does not run when r falls
while s is high, so the simulated register stays reset and the synthesized one is set. Such a
design needs the inputs kept away from that (--source-assume, e.g. 'not (s and r)': a
constraint on this simulation's stimulus alone, over port names or pN).

Not covered: memories (arrays are not initialised: X until written), latches before they
first open, --init free, and an output that nothing drives (high impedance in Verilog; the
flow drives it low with a warning, and the pin is left out here with a note). A source whose simulation differs from its synthesis in standard
ways (an `always @*` without a signal in it never runs; races between blocking assignments)
shows as undefined samples or as a difference: Icarus's warnings are passed on.
"""
import json, os, re, subprocess

SIMPLE = re.compile(r'^[A-Za-z_][A-Za-z0-9_$]*(\[\d+\])?$')
DRIVEN = ('St', 'Pu', 'Su', 'La', 'Me', 'Sm')


def sh(cmd, cwd, timeout=None):
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout)
    if r.returncode != 0:
        raise RuntimeError('%s failed (%d):\n%s%s' % (' '.join(cmd), r.returncode, r.stdout[-3000:], r.stderr[-3000:]))
    return r


def vcd_vars(path, root):
    """Variables of a VCD below scope `root`: hierarchical name -> (kind, width, (msb, lsb) or
    None, value at the first dump, most significant bit first)."""
    scope, skip, ids, out = [], 0, {}, {}
    text = open(path).read()
    head, _, body = text.partition('$enddefinitions')
    for m in re.finditer(r'\$(scope|upscope|var)\s+(.*?)\s*\$end', head, re.S):
        k, rest = m.group(1), m.group(2).split()
        if k == 'scope':
            if skip or rest[0] in ('function', 'task'):
                skip += 1
            else:
                scope.append(rest[1])
        elif k == 'upscope':
            if skip:
                skip -= 1
            else:
                scope.pop()
        elif not skip and root in scope and rest[0] in ('reg', 'wire'):
            rng = None
            if len(rest) > 4:
                r = re.fullmatch(r'\[(-?\d+)(?::(-?\d+))?\]', rest[4])
                if r:
                    rng = (int(r.group(1)), int(r.group(2) if r.group(2) is not None else r.group(1)))
            name = '.'.join(scope[scope.index(root) + 1:] + [rest[3]])
            out[name] = [rest[0], int(rest[1]), rng, rest[2]]
    for line in body.split('\n'):
        line = line.strip()
        if line.startswith('#') and line != '#0':
            break
        if line[:1] in ('b', 'B'):
            v, _, i = line[1:].partition(' ')
            ids.setdefault(i, v.lower())
        elif line[:1] in '01xXzZ' and len(line) > 1:
            ids.setdefault(line[1:], line[0].lower())
    for name, e in out.items():
        v = ids.get(e[3], 'x')
        if len(v) < e[1]:
            v = ('0' if v[0] == '1' else v[0]) * (e[1] - len(v)) + v
        e[3] = v[-e[1]:]
    return out


def flops(mod, variables):
    """Flip-flop bits of the elaborated design that are variables of the simulation:
    [(target, initial value, asserted expression or None)], and the numbers of flip-flop bits
    without a name in the simulation, with an asynchronous control the simulation has no name
    for, and with two asynchronous controls."""
    names = {}                     # net bit -> expression in the testbench
    kinds = {}                     # net bit -> the same, for variables (reg) only
    for name, nn in mod['netnames'].items():
        v = variables.get(name)
        if v is None or nn.get('hide_name') or len(nn['bits']) != v[1] or not all(SIMPLE.match(s) for s in name.split('.')):
            continue
        for k, b in enumerate(nn['bits']):
            if not isinstance(b, int):
                continue
            if v[2] is None:
                ref = 'dut.%s' % name
            else:
                msb, lsb = v[2]
                ref = 'dut.%s[%d]' % (name, lsb + k if msb >= lsb else lsb - k)
            names.setdefault(b, ref)
            if v[0] == 'reg':
                kinds.setdefault(b, (ref, v[3][v[1] - 1 - k]))

    def level(bit, pol):
        """Verilog expression: is this control at its active level?"""
        if isinstance(bit, str):
            return "1'b1" if bit == str(pol) else None
        return "%s === 1'b%d" % (names[bit], pol) if bit in names else 'unknown'

    out, unnamed, unknown, both = [], 0, 0, 0
    for c in mod['cells'].values():
        k, p = c['connections'], c.get('parameters', {})
        if 'Q' not in k or 'CLK' not in k:
            continue

        def par(n):
            v = p.get(n, 1)
            return int(v, 2) if isinstance(v, str) else int(v)
        for i, q in enumerate(k['Q']):
            if q not in kinds:
                unnamed += 1
                continue
            conds = []
            if 'ARST' in k:
                conds.append(level(k['ARST'][0], par('ARST_POLARITY')))
            if 'ALOAD' in k:
                conds.append(level(k['ALOAD'][0], par('ALOAD_POLARITY')))
            if 'SET' in k:
                conds.append(level(k['SET'][i], par('SET_POLARITY')))
            if 'CLR' in k:
                conds.append(level(k['CLR'][i], par('CLR_POLARITY')))
            unknown += 'unknown' in conds
            both += len(conds) > 1
            conds = [x for x in conds if x and x != 'unknown']
            ref, init = kinds[q]
            out.append((ref, '1' if init == '1' else '0', ' || '.join('(%s)' % x for x in conds) or None))
    return sorted(set(out)), unnamed, unknown, both


def source_sim(work, gate_v, regs, spins, rows, cmp, ignore_until, timeout):
    """Simulate. `regs`: the fuse map model's registers (equiv.regs_of); `spins`, `rows`: the
    stimulus (pins in column order, one dict per step); `cmp`: the pins to compare. Returns
    (status, message, details)."""
    info = json.load(open(os.path.join(work, 'vsplit_ports.json')))
    mod = json.load(open(os.path.join(work, 'vsplit_pre.json')))['modules'][info['top']]
    srcs = info['sources']
    gate_file = os.path.join(work, 'src_gate.v')
    open(gate_file, 'w').write(re.sub(r'^module gate\b', 'module atf_jed_model', gate_v, flags=re.M))
    tin = sorted({int(p) for p in re.findall(r'\binput\s+(?:wire\s+)?p(\d+)_in\b', gate_v)})
    tout = sorted({int(p) for p in re.findall(r'\boutput\s+(?:wire\s+)?p(\d+)_oe\b', gate_v)})

    def port_name(n):
        return n if re.fullmatch(r'[A-Za-z_][A-Za-z0-9_$]*', n) else '\\%s ' % n

    # outputs that nothing drives (high impedance here, driven low by the flow): not compared
    floating = {pin for p in info['ports'] for pin, u in zip(p['pins'], p.get('undriven', [])) if u and pin is not None}

    def dut(lines):
        """The design under its ports' wires s<k>; returns {pin: wire bit} of what it can drive."""
        drives, conn = {}, []
        for k, p in enumerate(info['ports']):
            w = len(p['pins'])
            lines.append('  wire [%d:0] s%d;' % (w - 1, k))
            conn.append('.%s(s%d)' % (port_name(p['name']), k))
            for i, pin in enumerate(p['pins']):
                if p['direction'] == 'input':
                    lines.append('  assign s%d[%d] = %s;' % (k, i, 'p%d_in' % pin if pin in spins else "1'b0"))
                else:
                    if pin in spins:
                        lines.append('  assign (weak1, weak0) s%d[%d] = p%d_in;' % (k, i, pin))
                    if pin is not None and pin not in floating:
                        drives[pin] = 's%d[%d]' % (k, i)
        lines.append('  %s dut (%s);' % (info['top'], ', '.join(conn)))
        return drives

    # first run: the inputs left X, so nothing but the declared initial values happens
    t = ['`timescale 1ns/1ps', 'module atf_srcsim_tb;'] + ['  reg p%d_in;' % p for p in spins]
    dut(t)
    t += ['  initial begin $dumpfile("src_init.vcd"); $dumpvars(0, dut); #1 $finish; end', 'endmodule']
    open(os.path.join(work, 'src_init_tb.v'), 'w').write('\n'.join(t) + '\n')
    try:
        r = sh(['iverilog', '-g2012', '-s', 'atf_srcsim_tb', '-o', 'src_init.vvp', 'src_init_tb.v'] + srcs, cwd=work)
        sh(['vvp', '-n', 'src_init.vvp'], cwd=work, timeout=timeout)
    except RuntimeError as e:
        return 'ERROR', 'iverilog on the source: %s' % str(e).strip().splitlines()[-1], {'log': str(e)}
    except subprocess.TimeoutExpired:
        return 'ERROR', 'iverilog did not finish', {}
    warnings = sorted({l.strip() for l in r.stderr.splitlines() if 'warning' in l})
    variables = vcd_vars(os.path.join(work, 'src_init.vcd'), 'dut')
    ffs, unnamed, unknown, both = flops(mod, variables)

    with open(os.path.join(work, 'src_stim.mem'), 'w') as f:
        for row in rows:
            f.write(''.join(str(row[p]) for p in spins) + '\n')
    steps = len(rows)
    t = ['`timescale 1ns/1ps', 'module atf_srcsim_tb;'] + ['  reg p%d_in;' % p for p in spins]
    drives = dut(t)
    t += ['  wire t_p%d_oe, t_p%d_out;' % (p, p) for p in tout]
    t.append('  atf_jed_model u (%s);' % ', '.join(['.p%d_in(p%d_in)' % (p, p) for p in tin] +
                                                   ['.p%d_oe(t_p%d_oe), .p%d_out(t_p%d_out)' % (p, p, p, p) for p in tout]))
    t += ['  reg [%d:0] stim [0:%d];' % (len(spins) - 1, steps - 1), '  integer i, f, rounds;', '  reg changed;', '  initial begin',
          '    $readmemb("src_stim.mem", stim);', '    $dumpfile("src.vcd"); $dumpvars(0, atf_srcsim_tb);']
    t += ["    p%d_in = 1'b0;" % p for p in spins]
    t += ['    #1;', '    changed = 1; rounds = 0;', '    while (changed && rounds < 1000) begin', '      changed = 0;']
    for ref, init, asserted in ffs:
        cond = "%s !== 1'b%s" % (ref, init)
        if asserted:
            cond = '!(%s) && %s' % (asserted, cond)
        t.append("      if (%s) begin %s = 1'b%s; changed = 1; end" % (cond, ref, init))
    t += ['      rounds = rounds + 1; #1;', '    end', '    if (changed) $display("SRCSIM-UNSETTLED");']
    for i, v, lat, ar, ap in regs:
        if lat:
            continue
        cond = ' && '.join(["u.%s_%s !== 1'b1" % (k, i) for k, h in (('ar', ar), ('ap', ap)) if h]) or '1'
        t.append('    if (%s) u.q_%s = %s;' % (cond, i, v))
    t += ['    #5;', '    f = $fopen("src_out.csv", "w");', '    for (i = 0; i < %d; i = i + 1) begin' % steps,
          '      {%s} = stim[i];' % ', '.join('p%d_in' % p for p in spins), '      #10;', '      $fwrite(f, "%0d", i);']
    for p in cmp:
        t.append('      $fwrite(f, ",%%v", %s);' % drives[p] if p in drives else '      $fwrite(f, ",HiZ");')
        if p in tout:
            t.append("      if (t_p%d_oe === 1'b1) $fwrite(f, \",%%b\", t_p%d_out); else if (t_p%d_oe === 1'b0) $fwrite(f, \",Z\"); else $fwrite(f, \",X\");" % (p, p, p))
        else:
            t.append('      $fwrite(f, ",Z");')
    t += ['      $fwrite(f, "\\n");', '    end', '    $fclose(f); $finish;', '  end', 'endmodule']
    open(os.path.join(work, 'src_tb.v'), 'w').write('\n'.join(t) + '\n')
    try:
        sh(['iverilog', '-g2012', '-s', 'atf_srcsim_tb', '-o', 'src.vvp', 'src_tb.v', 'src_gate.v'] + srcs, cwd=work)
        r = sh(['vvp', '-n', 'src.vvp'], cwd=work, timeout=timeout)
    except RuntimeError as e:
        return 'ERROR', 'iverilog on the source: %s' % str(e).strip().splitlines()[-1], {'log': str(e)}
    except subprocess.TimeoutExpired:
        return 'ERROR', 'iverilog did not finish (oscillating combinational loop?)', {}
    d = {'steps': steps, 'flip_flops': len(ffs), 'flip_flops_unnamed': unnamed, 'async_unknown': unknown, 'set_and_reset': both, 'warnings': warnings,
         'unsettled': 'SRCSIM-UNSETTLED' in r.stdout, 'undriven_pins': sorted(floating)}
    samples = defined = 0
    for line in open(os.path.join(work, 'src_out.csv')).read().splitlines():
        f = line.split(',')
        i = int(f[0])
        if i < ignore_until:
            continue
        for j, p in enumerate(cmp):
            if p in floating:
                continue
            s, tv = f[1 + 2 * j], f[2 + 2 * j]
            samples += p in drives           # (counted over the pins the source has)
            if s[:2] in DRIVEN:
                if s[-1] not in '01':
                    continue                 # the source's value is undefined here
                s = s[-1]
            else:
                s = 'Z'                      # released: only the board's (weak) value, or nothing
            defined += p in drives
            if s != tv:
                d.update(samples=samples, defined=defined)
                return 'FAIL', 'step %d pin %d: the source %s, the JED %s (stimulus %s)' % (
                    i, p, 'releases the pin' if s == 'Z' else 'drives ' + s, 'releases it' if tv == 'Z' else 'drives ' + tv,
                    ' '.join('p%d=%d' % (q, rows[i][q]) for q in spins)), d
    d.update(samples=samples, defined=defined)
    d['pins'] = len([p for p in cmp if p in drives])
    return 'PASS', "%d steps, %d of %d samples of the source's %d pins defined (%d flip-flop bits set to their power-up value)" % (
        steps, defined, samples, d['pins'], len(ffs)), d
