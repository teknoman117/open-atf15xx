"""Silicon: lender cells (spec F4.3, docs/worklog/02-fitter.md 2026-11-29). A combinational
ATF1508AS-PLCC84 design that runs out of macrocells: 20 outputs Y0..Y19, each the parity of 4 of
the 8 inputs (8 products: the macrocell and one cascade helper below it), 80 buried one-product
nodes N0..N79 kept as macrocells (`SOFT_BUFFER`; half of them `!a # b`, the complement of one
product, so the lender's `Invert` is used), and 16 outputs O0..O15, each the OR of 5 nodes. 20 +
20 helpers + 80 + 16 = 136 macrocells of 128: some nodes must share a helper's macrocell (PT2 to
the XOR, `Pt2Mux` = 1, the helper's other PTs to the cascade, `CasMux` = 1, `N = PT2 ⊕ Invert`).
On this package the pins cannot run out first (60 usable I/O pins; the helpers mostly land on
pinless macrocells), so the output form of lender cells is not what this tests.

The script generates the `.tt2`, fits it with our fitter (`target/release/atf15xx-fit`), checks
that lender cells are there, refuses an image that disables JTAG, programs it
(`tools/silicon/program.sh`), then drives the inputs over JTAG EXTEST (`atf15xx-tool seq`) with
N random vectors (default 64) and the 8 one-hot vectors, and checks every output each time (an O
is wrong if one of its nodes is).

Bench: the Uno's lines on I/O pins (D2-D5: P4, P5, P81, P80, through 1 kOhm) are set to inputs, the
dedicated inputs P1 (GCLR, D8), P2 (GCLK2, D9) and P84 (OE1, A5) are held low; the design uses no
dedicated input. Run from the repository root after `cargo build --release`:
    python3 tools/silicon/bench/exp_lender.py [N] [--patch NODE.Bit=V]
`--patch` (a negative control): set a fuse of the macrocell holding NODE (`atf15xx-sim mc --set`)
before programming, e.g. `--patch N73.Invert=0`; the run must then report wrong outputs."""
import json, os, random, re, subprocess, sys
sys.path.insert(0, os.path.join(os.path.dirname(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
W = os.path.join(ROOT, '.scratch', 'silicon', 'lender')
BIN = os.path.join(ROOT, 'target', 'release')
NY, NN, NO = 20, 80, 16
A = ['A%d' % i for i in range(8)]


def y_vars(w):
    """the 4 inputs of Y_w's parity"""
    return sorted(random.Random(w).sample(range(8), 4))


def n_fn(i):
    """(a, b, inverted): N = a & !b, or (inverted) N = !a # b; the 56 ordered pairs, then again"""
    pairs = [(a, b) for a in range(8) for b in range(8) if a != b]
    a, b = pairs[(i * 11) % len(pairs)]
    return a, b, i % 2 == 1


def o_nodes(j):
    return [j * 5 + k for k in range(5)]


def node_value(i, v):
    a, b, inv = n_fn(i)
    p = (v >> a) & 1 and not (v >> b) & 1
    return int(not p) if inv else int(p)


def expect(v):
    out = {}
    for w in range(NY):
        out['Y%d' % w] = sum((v >> k) & 1 for k in y_vars(w)) % 2
    for j in range(NO):
        out['O%d' % j] = int(any(node_value(i, v) for i in o_nodes(j)))
    return out


def tt2():
    nodes = ['N%d' % i for i in range(NN)]
    ilb = A + nodes
    ob = ['Y%d' % w for w in range(NY)] + nodes + ['O%d' % j for j in range(NO)]
    rows = []

    def row(lits, o):
        cube = ''.join(lits.get(n, '-') for n in ilb)
        rows.append(cube + ' ' + ''.join('1' if x == o else '0' for x in ob))
    for w in range(NY):
        vs = y_vars(w)
        for m in range(16):
            if bin(m).count('1') % 2:
                row({A[vs[k]]: '1' if (m >> k) & 1 else '0' for k in range(4)}, 'Y%d' % w)
    for i in range(NN):
        a, b, inv = n_fn(i)
        if inv:   # !a # b: two products, its complement a & !b is one
            row({A[a]: '0'}, nodes[i])
            row({A[b]: '1'}, nodes[i])
        else:
            row({A[a]: '1', A[b]: '0'}, nodes[i])
    for j in range(NO):
        for i in o_nodes(j):
            row({nodes[i]: '1'}, 'O%d' % j)
    pins = A + ['Y%d' % w for w in range(NY)] + ['O%d' % j for j in range(NO)]
    return ('#$ TOOL CUPL\r\n#$ TITLE  lender\r\n#$ MODULE  lender\r\n#$ JEDECFILE  lender\r\n#$ DEVICE  f1508plcc84\r\n'
            '#$ PROPERTY ATMEL SOFT_BUFFER = %s\r\n'
            '#$ PINS %3d %s \r\n#$ NODES %2d %s \r\n.i %d\r\n.o %d\r\n.type f\r\n.ilb  %s \r\n.ob   %s \r\n.phase %s\r\n.p %d\r\n%s\r\n.e\r\n'
            % (', '.join(nodes), len(pins), ' '.join(p + '+' for p in pins), len(nodes), ' '.join(n + '+' for n in nodes),
               len(ilb), len(ob), ' '.join(ilb), ' '.join(ob), '1' * len(ob), len(rows), '\r\n'.join(rows)))


def main():
    args = sys.argv[1:]
    patch = None
    if '--patch' in args:
        i = args.index('--patch')
        patch = args[i + 1]
        del args[i:i + 2]
    n = int(args[0]) if args else 64
    os.makedirs(W, exist_ok=True)
    src = os.path.join(W, 'lender.tt2')
    open(src, 'w', newline='').write(tt2())
    out = os.path.join(W, 'lender')
    subprocess.run([os.path.join(BIN, 'atf15xx-fit'), src, '-d', 'P1508C84', '-o', out, '-q'], check=True)
    jed, svf, mp = out + '.jed', out + '.svf', out + '.map.json'
    cells = {c['name']: c for c in json.load(open(mp))['cells']}
    ymc = {cells['Y%d' % w]['mc'] for w in range(NY)}
    lenders = sorted(z for z in cells if z.startswith('N') and cells[z]['mc'] + 1 in ymc)
    print('lender cells (N on a Y helper\'s macrocell): %d: %s' % (len(lenders), ' '.join(lenders)))
    assert lenders, 'no lender cell: the design does not test what it should'
    if patch:
        node, setting = patch.split('.', 1)
        pj = out + '-patched.jed'
        subprocess.run([os.path.join(BIN, 'atf15xx-sim'), 'mc', jed, '-d', 'P1508C84', '-o', pj, '--set', 'MC%d.%s' % (cells[node]['mc'], setting)],
                       check=True, capture_output=True)
        print('negative control: MC%d (%s) %s' % (cells[node]['mc'], node, setting))
        jed, svf = pj, pj[:-4] + '.svf'
    subprocess.run([os.path.join(BIN, 'atf15xx-tool'), 'svf', '-d', 'ATF1508AS:pv:' + jed, '-o', svf], check=True, capture_output=True)
    g = subprocess.run([os.path.join(BIN, 'atf15xx-tool'), 'jtag-guard', '--jed', jed, '--svf', svf])
    assert g.returncode == 0, 'the image would disable JTAG: not programmed'
    b = Bench()
    for p in (2, 3, 4, 5):          # the Uno lines on P4, P5, P81, P80: inputs (the design may drive those pins)
        b.mode(p, 'i')
    for p in (8, 9, 19):            # GCLR, GCLK2, OE1: held low
        b.mode(p, '0')
    r = subprocess.run([os.path.join(ROOT, 'tools', 'silicon', 'program.sh'), svf, jed], capture_output=True, text=True)
    assert ' 0 errors' in r.stdout + r.stderr, r.stdout[-800:] + r.stderr[-800:]
    dbg = subprocess.Popen([os.path.join(BIN, 'atf15xx-tool'), 'seq', '--map', mp, '--yes-drive-pins', '--allow-inputs', '-'],
                           stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)

    def tx(cmd):
        dbg.stdin.write(cmd + '\n')
        dbg.stdin.flush()
        while True:
            line = dbg.stdout.readline()
            if not line:
                raise RuntimeError('atf15xx-tool seq exited')
            line = line.strip()
            if line.startswith(('ok', 'MISMATCH', 'ERROR')) or '=' in line:
                if line.startswith('ERROR'):
                    raise RuntimeError(line)
                return line
    rnd = random.Random(1508)
    vectors = [1 << k for k in range(8)] + [rnd.randrange(256) for _ in range(n)]
    bad = 0
    lender_bad = 0
    for v in vectors:
        tx('drive ' + ' '.join('%s=%d' % (A[k], (v >> k) & 1) for k in range(8)))
        tx('scan')
        tx('scan')   # the outputs follow one scan late
        want = expect(v)
        got = dict(kv.split('=') for kv in tx('print ' + ' '.join(want)).split())
        wrong = [k for k in want if int(got[k]) != want[k]]
        bad += bool(wrong)
        lender_bad += any(i in [int(x[1:]) for x in lenders] for k in wrong if k[0] == 'O' for i in o_nodes(int(k[1:])))
        if wrong:
            print('inputs %08s: wrong %s' % (bin(v)[2:].zfill(8), ' '.join('%s=%s (want %d)' % (k, got[k], want[k]) for k in wrong)))
    dbg.stdin.close()
    dbg.wait()
    b.close()
    print('%d vectors, %d with a wrong output (%d of them reading a lender cell); %d outputs, %d lender cells' %
          (len(vectors), bad, lender_bad, len(expect(0)), len(lenders)))
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
