"""Where the reference model is undefined: a second rail for the source's `x` (spec sim/03 §E1c).

A Verilog source may leave a value open (`default: y = 1'bx;`), and a fit may then drive
anything. The reference model (tools/sim/vsplit.py) is two-valued, so it has to say *where* its
value means nothing. This pass takes the model as fine gates (Yosys `techmap` and
`dfflegalize`, the `x` constants still in it) and builds, for every net `n`, a net `u(n)`: 1
when the value of `n` depends on what an `x` stands for. The rules are three-valued logic, gate
by gate (a gate's output is defined when its defined inputs settle it):

  constant x or z     u = 1                     an input pin, a constant 0 or 1: u = 0
  NOT, BUF            u(A)
  AND                 (u(A) | u(B)) & (u(A) | A) & (u(B) | B)      (a defined 0 settles it)
  OR                  (u(A) | u(B)) & (u(A) | !A) & (u(B) | !B)    (a defined 1 settles it)
  XOR, XNOR           u(A) | u(B)
  MUX  S ? B : A      S defined: u of the selected input; S undefined: u(A) | u(B) | (A ^ B)
  another gate        the OR of its inputs' u
  a net nothing drives, a combinational loop: u = 1

A storage element gets a second one of its own for u(Q): it loads u(D) where the first loads
D, is cleared where the first is set or reset (a defined value), and is set, until the next
load or reset, while a clock, enable, set or reset of the first is undefined. The device's
registers are 0 after power-on reset (the datasheet's power-up reset: defined), so the second
rail starts at 0.

The value rail is the model as it was, every `x` taken as 0; where u is 0 that value is the
same whatever the `x` stand for, so a fit must show it; where u is 1 the pin is not compared.
Output: for every pin whose enable or value can be undefined a port `pN_x`.
"""
import sys

FF = {  # type prefix -> (ports besides D and Q, in order)
    '$_DFF_': None, '$_DFFSR_': None, '$_DLATCH_': None, '$_DLATCHSR_': None,
}


class Unsupported(Exception):
    pass


def add(mod):
    """Add the second rail to a module of fine gates (Yosys JSON). Returns the pins that got a
    `pN_x` port. Raises Unsupported for a cell this pass has no rule for."""
    cells = mod['cells']
    nxt = [max([b for nn in mod['netnames'].values() for b in nn['bits'] if isinstance(b, int)] +
               [b for c in cells.values() for bs in c['connections'].values() for b in bs if isinstance(b, int)] + [1]) + 1]
    made = [0]

    def gate(kind, **conn):
        made[0] += 1
        nxt[0] += 1
        y = nxt[0]
        dirs = {p: 'input' for p in conn}
        dirs['Y'] = 'output'
        cells['xrail_%d' % made[0]] = {'hide_name': 1, 'type': kind, 'parameters': {}, 'attributes': {}, 'port_directions': dirs,
                                       'connections': dict({p: [b] for p, b in conn.items()}, Y=[y])}
        return y

    def val(b):
        return '0' if b in ('x', 'z') else b

    def g_not(a):
        return '1' if a == '0' else '0' if a == '1' else gate('$_NOT_', A=a)

    def g_and(a, b):
        return '0' if '0' in (a, b) else b if a == '1' else a if b == '1' or a == b else gate('$_AND_', A=a, B=b)

    def g_or(a, b):
        return '1' if '1' in (a, b) else b if a == '0' else a if b == '0' or a == b else gate('$_OR_', A=a, B=b)

    def g_xor(a, b):
        return '0' if a == b else b if a == '0' else a if b == '0' else g_not(b) if a == '1' else g_not(a) if b == '1' else gate('$_XOR_', A=a, B=b)

    def g_mux(a, b, s):
        return a if a == b or s == '0' else b if s == '1' else gate('$_MUX_', A=a, B=b, S=s)

    driver = {}
    for name, c in list(cells.items()):
        dirs = c.get('port_directions')
        if dirs is None:
            if c['connections']:
                raise Unsupported('cell %s of type %s' % (name, c['type']))
            continue
        for p, d in dirs.items():
            if d == 'output':
                for b in c['connections'][p]:
                    if isinstance(b, int):
                        driver[b] = (c, p)
    inputs = {b for p in mod['ports'].values() if p['direction'] == 'input' for b in p['bits']}
    memo = {}
    shadow = {}                       # storage Q bit -> u(Q), made before its inputs are looked at

    def storage(c):
        t = c['type']
        return next((k for k in FF if t.startswith(k) and t[len(k):len(k) + 1] in 'PN'), None)

    for c in list(cells.values()):
        if storage(c):
            nxt[0] += 1
            shadow[c['connections']['Q'][0]] = nxt[0]

    def u(b):
        if not isinstance(b, int):
            return '1' if b in ('x', 'z') else '0'
        if b in inputs:
            return '0'
        if b in shadow:
            return shadow[b]
        if b in memo:
            return memo[b] if memo[b] is not None else '1'     # (a combinational loop)
        memo[b] = None
        if b not in driver:
            r = '1'
        else:
            c, _ = driver[b]
            k = {p: v[0] for p, v in c['connections'].items()}
            t = c['type']
            if t in ('$_NOT_', '$_BUF_'):
                r = u(k['A'])
            elif t in ('$_AND_', '$_NAND_', '$_OR_', '$_NOR_', '$_ANDNOT_', '$_ORNOT_'):
                ua, ub, a, bb = u(k['A']), u(k['B']), val(k['A']), val(k['B'])
                # the level of each input that settles the output alone
                if t in ('$_AND_', '$_NAND_'):
                    sa, sb = g_not(a), g_not(bb)
                elif t in ('$_OR_', '$_NOR_'):
                    sa, sb = a, bb
                elif t == '$_ANDNOT_':            # A & !B
                    sa, sb = g_not(a), bb
                else:                             # A | !B
                    sa, sb = a, g_not(bb)
                r = g_and(g_or(ua, ub), g_and(g_or(ua, g_not(sa)), g_or(ub, g_not(sb))))
            elif t in ('$_XOR_', '$_XNOR_'):
                r = g_or(u(k['A']), u(k['B']))
            elif t in ('$_MUX_', '$_NMUX_'):
                ua, ub, us = u(k['A']), u(k['B']), u(k['S'])
                r = g_mux(g_mux(ua, ub, val(k['S'])), g_or(g_or(ua, ub), g_xor(val(k['A']), val(k['B']))), us)
            elif t.startswith('$_') and 'Q' not in k and all(len(v) == 1 for v in c['connections'].values()):
                r = '0'
                for p, d in c['port_directions'].items():
                    if d == 'input':
                        r = g_or(r, u(k[p]))
            else:
                raise Unsupported('cell type %s' % t)
        memo[b] = r
        return r

    # the storage elements' second rail
    for name, c in list(cells.items()):
        kind = storage(c)
        if not kind:
            continue
        k = {p: v[0] for p, v in c['connections'].items()}
        t = c['type']
        pol = t[len(kind):].rstrip('_')            # clock or enable polarity first
        gatep = 'E' if 'LATCH' in kind else 'C'
        act = lambda p, i: val(k[p]) if pol[i] == 'P' else g_not(val(k[p]))      # noqa: E731
        bad = u(k[gatep])
        clear = '0'
        if kind in ('$_DFFSR_', '$_DLATCHSR_'):                  # polarities: clock, set, reset
            bad = g_or(bad, g_or(u(k['S']), u(k['R'])))
            clear = g_or(act('S', 1), act('R', 2))
        elif len(pol) == 3:                                      # clock, reset polarity, reset value
            bad = g_or(bad, u(k['R']))
            clear = act('R', 1)
        elif len(pol) != 1:
            raise Unsupported('cell type %s' % t)
        clear = g_and(clear, g_not(bad))
        base = '$_DLATCH' if 'LATCH' in kind else '$_DFF'
        conn = {gatep: [k[gatep]], 'D': [u(k['D'])], 'Q': [shadow[k['Q']]]}
        if bad == '0' and clear == '0':
            ty = '%s_%s_' % (base, pol[0])
        elif clear == '0':
            ty, conn['R'] = '%s_%sP1_' % (base, pol[0]), [bad]
        elif bad == '0':
            ty, conn['R'] = '%s_%sP0_' % (base, pol[0]), [clear]
        else:
            ty, conn['S'], conn['R'] = '%sSR_%sPP_' % (base, pol[0]), [bad], [clear]
        dirs = {p: 'input' for p in conn}
        dirs['Q'] = 'output'
        made[0] += 1
        cells['xrail_q%d' % made[0]] = {'hide_name': 1, 'type': ty, 'parameters': {}, 'attributes': {}, 'port_directions': dirs, 'connections': conn}
        mod['netnames']['xrail_u%d' % made[0]] = {'hide_name': 1, 'bits': [shadow[k['Q']]], 'attributes': {'init': '0'}}

    # the pins
    masked = []
    ports = mod['ports']
    for pn in sorted(ports):
        if not (pn.startswith('p') and pn.endswith('_oe')):
            continue
        pin = pn[1:-3]
        x = g_or(u(ports[pn]['bits'][0]), u(ports['p%s_out' % pin]['bits'][0]))
        if x != '0':
            ports['p%s_x' % pin] = {'direction': 'output', 'bits': [x]}
            mod['netnames']['p%s_x' % pin] = {'hide_name': 0, 'bits': [x], 'attributes': {}}
            masked.append(int(pin))
    if 'no_conflict' in ports:
        # (a conflict that depends on an x counts as one)
        nc = ports['no_conflict']['bits'][0]
        ok = g_and(val(nc), g_not(u(nc)))
        ports['no_conflict']['bits'] = [ok]
        mod['netnames']['no_conflict']['bits'] = [ok]
    # the value rail: every x as 0
    for c in cells.values():
        for p, d in c['port_directions'].items():
            if d == 'input':
                c['connections'][p] = [val(b) for b in c['connections'][p]]
    for p in ports.values():
        if p['direction'] == 'output':
            p['bits'] = [val(b) for b in p['bits']]
    for pn, p in ports.items():
        if pn in mod['netnames']:
            mod['netnames'][pn]['bits'] = p['bits']
    return masked


if __name__ == '__main__':
    sys.exit(__doc__)
