#!/usr/bin/env python3
"""Parametric benchmark designs for mapping and density work (docs/plan/structural.md E5):
registered compares, muxes, adders, accumulators, loadable counters, parity trees and decoders
of several widths, and combinational routing stress (`rnd`), each as NAME.v (top module NAME) with
NAME.parts (the parts to try).

  python3 tools/flow/structures.py OUT_DIR [--only cmp mux ...]

Every design but `rnd` registers its inputs and outputs (one clock `clk`), so the logic between is
what the mapping decides, and the fit has a register-to-register fmax. `rnd` designs are sums of
pseudo-random products over many inputs (fixed seeds), so that the blocks run short of UIM inputs
and the input pins decide whether they route (spec F4.5 "pin search"). The parts are the smallest of
ATF1502AS-PLCC44 / ATF1504AS-TQFP100 / ATF1508AS-TQFP100 whose I/O pins hold the ports, and the
next larger one.
"""
import argparse, os, random

# usable I/O pins with JTAG on, and the dedicated inputs (one of them the clock)
PARTS = [('ATF1502AS-PLCC44', 28 + 3), ('ATF1504AS-TQFP100', 64 - 4 + 3), ('ATF1508AS-TQFP100', 80 - 4 + 3)]


def parts_for(n_ports):
    fit = [p for p, n in PARTS if n >= n_ports]
    return fit[:2]


def cmp(n):
    return n * 2 + 2, f'''module cmp{n}(input clk, input [{n-1}:0] a, input [{n-1}:0] b, output reg eq, output reg lt);
  reg [{n-1}:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    eq <= ra == rb;
    lt <= ra < rb;
  end
endmodule
'''


def mux(n):
    s = max(1, (n - 1).bit_length())
    w = 1 << s
    # a select beyond the inputs (n not a power of 2) gives 0, not x: the data padded to 2^s bits
    # (an index past a vector's end is x in Yosys, which the equivalence proof cannot take)
    pad = f"  wire [{w-1}:0] pd = {{{{{w - n}{{1'b0}}}}, rd}};\n" if w != n else ''
    pick = 'pd[rs]' if w != n else 'rd[rs]'
    return n + s + 1, f'''module mux{n}(input clk, input [{n-1}:0] d, input [{s-1}:0] sel, output reg y);
  reg [{n-1}:0] rd; reg [{s-1}:0] rs;
{pad}  always @(posedge clk) begin
    rd <= d; rs <= sel;
    y <= {pick};
  end
endmodule
'''


def add(n):
    return n * 3 + 1, f'''module add{n}(input clk, input [{n-1}:0] a, input [{n-1}:0] b, output reg [{n}:0] s);
  reg [{n-1}:0] ra, rb;
  always @(posedge clk) begin
    ra <= a; rb <= b;
    s <= ra + rb;
  end
endmodule
'''


def acc(n):
    return n * 2, f'''module acc{n}(input clk, input [{n-1}:0] x, output reg [{n-1}:0] q);
  reg [{n-1}:0] rx;
  always @(posedge clk) begin
    rx <= x;
    q <= q + rx;
  end
endmodule
'''


def cnt(n):
    return n * 2 + 2, f'''module cnt{n}(input clk, input load, input en, input [{n-1}:0] d, output reg [{n-1}:0] q);
  always @(posedge clk)
    if (load) q <= d;
    else if (en) q <= q + 1;
endmodule
'''


def par(n):
    return n + 1, f'''module par{n}(input clk, input [{n-1}:0] d, output reg p);
  reg [{n-1}:0] rd;
  always @(posedge clk) begin
    rd <= d;
    p <= ^rd;
  end
endmodule
'''


def dec(n):
    w = 1 << n
    return n + w, f'''module dec{n}(input clk, input [{n-1}:0] a, input en, output reg [{w-1}:0] y);
  reg [{n-1}:0] ra; reg ren;
  always @(posedge clk) begin
    ra <= a; ren <= en;
    y <= ren ? ({w}'b1 << ra) : {w}'b0;
  end
endmodule
'''


def rnd(spec):
    """Routing stress: P inputs, K combinational outputs, each an OR of NP products of NL literals
    of inputs chosen pseudo-randomly (fixed seed; NP, NL default 3): blocks run short of their 40
    UIM inputs."""
    p, k, n_p, n_l = (tuple(spec) + (3, 3))[:4]
    g = random.Random(p * 1000 + k + n_p * 7 + n_l)
    terms = []
    for j in range(k):
        prods = []
        for _ in range(n_p):
            lits = g.sample(range(p), n_l)
            prods.append(' & '.join(('' if g.random() < 0.5 else '~') + f'x[{i}]' for i in lits))
        terms.append(f'  assign y[{j}] = ' + ' | '.join(f'({q})' for q in prods) + ';')
    body = '\n'.join(terms)
    name = f'rnd{p}x{k}' if (n_p, n_l) == (3, 3) else f'rnd{p}x{k}p{n_p}l{n_l}'
    return p + k, f'''module {name}(input [{p-1}:0] x, output [{k-1}:0] y);
{body}
endmodule
'''


FAMILIES = {
    'cmp': (cmp, [6, 8, 10, 12, 16, 20, 22, 24]),
    'mux': (mux, [8, 12, 16, 24, 32]),
    'add': (add, [8, 12, 16, 20]),
    'acc': (acc, [8, 16, 24, 32]),
    'cnt': (cnt, [8, 16, 24]),
    'par': (par, [8, 16, 24, 32]),
    'dec': (dec, [3, 4, 5]),
    'rnd': (rnd, [(16, 12), (20, 10), (36, 20), (40, 20), (44, 16), (56, 20), (60, 16),
                  (40, 20, 6, 4), (44, 16, 6, 4), (48, 12, 6, 4), (40, 20, 5, 5), (56, 20, 6, 4), (60, 16, 6, 5)]),
}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('out')
    ap.add_argument('--only', nargs='*')
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    n = 0
    for fam, (gen, widths) in FAMILIES.items():
        if a.only and fam not in a.only:
            continue
        for w in widths:
            ports, text = gen(w)
            parts = parts_for(ports)
            if not parts:
                continue
            name = text.split('module ', 1)[1].split('(', 1)[0]
            open(os.path.join(a.out, name + '.v'), 'w').write(text)
            open(os.path.join(a.out, name + '.parts'), 'w').write('\n'.join(parts) + '\n')
            n += 1
    print('%d designs in %s' % (n, a.out))


if __name__ == '__main__':
    main()
