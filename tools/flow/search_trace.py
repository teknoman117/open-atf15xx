#!/usr/bin/env python3
"""Where the strategy search spends its time, what it repeats, and what an early stop would cost.

    ATF15XX_SEARCH_TRACE=1 make -C tests/rtl build BUILD_FLAGS="--fit-time 600" OUT=DIR
    tools/flow/search_trace.py DIR [--stop K,K,...] [--cover] [--runs]

Reads the `trace:` lines that `atf15xx-tool build` writes with ATF15XX_SEARCH_TRACE set (one per
strategy run: search = candidate netlist, order = placement order, si = position in that order's
queue, the seconds in the cached netlist passes, the .tt2, the late passes, the fit-cache key and
the fit, whether the fit came from the cache, hashes of the netlist and of the fuses, and the
result) from every NAME-PART/build.log under DIR. A full scan (a long --fit-time) is what the
stop rules are simulated on.

Prints:
* the time by part, and how much of it the fit cache saved;
* repeated work: fits whose netlist another candidate of the same build had already fitted,
  fits that produced fuses an earlier fit of the build had produced;
* per goal (density, area, speed: the same fits, ranked by macrocells x delay^e), --stop: for
  each K, the scan of an order ended after K strategies in a row without a better fit: the runs
  whose result gets worse, and the time saved;
* --cover: the strategies (knobs, whatever the order) that reach a run's best result, as a
  greedy cover: how few strategies give every run its best;
* --runs: per run, when its best fit was found.
"""
import collections, glob, math, os, re, sys

GOALS = (('density', 0.1), ('area', 0.5), ('speed', 2.0))
LINE = re.compile(
    r'trace: search (\d+) order (\d) si (\d+) t ([\d.]+) prep ([\d.]+) tt2 ([\d.]+) late ([\d.]+) key ([\d.]+) fit ([\d.]+) '
    r'hit (\w+) net (\w+) cells (\d+)(?: need \d+)?(?: expect [\d.]+)? (ok mcs (\d+) delay ([\d.]+) met (\w+) measure ([\d.]+) fuses (\w+)|fail (\w+)) \| Strategy \{ (.*) \}')


def parse(log):
    out = []
    for l in open(log, errors='replace'):
        m = LINE.search(l)
        if not m:
            continue
        st = dict(kv.split(': ') for kv in m.group(20).split(', '))
        e = dict(search=int(m.group(1)), order=int(m.group(2)), si=int(m.group(3)), t=float(m.group(4)), prep=float(m.group(5)),
                 tt2=float(m.group(6)), late=float(m.group(7)), key=float(m.group(8)), fit=float(m.group(9)), hit=m.group(10) == 'true',
                 net=m.group(11), ok=m.group(14) is not None, st=st)
        if e['ok']:
            e.update(mcs=int(m.group(14)), delay=float(m.group(15)), met=m.group(16) == 'true', measure=float(m.group(17)), fuses=m.group(18))
        else:
            e.update(kind=m.group(19), measure=0.0)
        # the strategy without its placement order, and the knobs the cached passes depend on
        e['sig'] = ', '.join('%s: %s' % kv for kv in st.items() if kv[0] != 'order')
        # (the mapper's netlists are computed once per prices and limits; the scan's passes, in
        # traces before 2026-12-03, once per their knobs)
        keys = ('mp', 'cut_lambda', 'fold_price', 'max_in', 'input') if 'map' in st else ('mp', 'toggles', 'enables', 'ties', 'cuts', 'cut_lambda', 'groups')
        e['prefix'] = tuple(st.get(k) for k in keys)
        out.append(e)
    return out


def family(e):
    """The part of the queue a strategy run belongs to (search.rs builds the queue from these)."""
    st = e['st']
    if 'map' in st:
        # the mapper's queue (spec F11.9, since 2026-12-03)
        if st['retime'] == 'true' or st['flat'] != '0':
            return 'refine'
        if st['seed'] != '0' or st['spread'] == 'true' or st['rescue'] == 'true' or int(st['mp']) < 30:
            return 'other placements, last resorts'
        if st['max_in'] != '0' or st['input'] != '0':
            return 'after a routing failure'
        if st['fold_price'] not in ('0', '25'):
            return 'macrocells short'
        if st['pack_inputs'] == 'false':
            return 'unpacked'
        return 'map point %s' % st['map']
    # (a refinement of a shuffled or rescued strategy exists only because of that strategy)
    if st['seed'] != '0':
        return 'shuffled'
    if st['rescue'] == 'true' and st['cuts'] != 'true':
        return 'rescue'
    if st['retime'] == 'true' or st['flat'] != '0':
        return 'refine: groups' if st['groups'] == 'true' else 'refine: flat' if st['flat'] != '0' else 'refine: retime'
    if st['cuts'] == 'true':
        return 'cuts'
    if st['vcollapse'] == 'true':
        return 'vendor collapse'
    if st['special_foldback'] == 'true':
        return 'foldback signals'
    if st['pack_inputs'] == 'false':
        return 'unpacked'
    if int(st['mp']) > 10:
        return 'wider sums'
    return 'plain'


def cost(e, exp):
    return (math.log(max(e['mcs'], 1)) + exp * math.log(max(e['delay'], 1e-3)), e['mcs'])


def best(entries, exp):
    ok = [e for e in entries if e['ok']]
    met = [e for e in ok if e['met']] or ok
    return min(met, key=lambda e: cost(e, exp)) if met else None


def work(entries):
    """Seconds of work: the cached passes once per (search, knobs), the rest per strategy run."""
    prep = {}
    for e in entries:
        k = (e['search'], e['prefix'])
        prep[k] = max(prep.get(k, 0.0), e['prep'])
    rest = sum(e['tt2'] + e['late'] + e['key'] + e['measure'] + (0.0 if e['hit'] else e['fit']) for e in entries)
    return sum(prep.values()) + rest


def is_tail_refinement(e):
    # the best strategy's refinements at the end of a queue (the early ones are at si 1..8)
    return (e['st']['retime'] == 'true' or e['st']['flat'] != '0') and e['si'] > 8


def stopped(entries, k, exp):
    """The entries a scan keeps when each order stops after k strategies without a better fit."""
    keep = []
    by = collections.defaultdict(list)
    for e in entries:
        by[(e['search'], e['order'])].append(e)
    for seq in by.values():
        seq.sort(key=lambda e: e['si'])
        cur, since, stop = None, 0, False
        for e in seq:
            if stop and not is_tail_refinement(e):
                continue
            keep.append(e)
            if e['ok'] and (cur is None or cost(e, exp) < cur):
                cur, since = cost(e, exp), 0
            elif cur is not None:
                since += 1
                stop = stop or since >= k
    return keep


def main():
    argv = sys.argv[1:]
    ks = [12, 16, 24, 32, 48]
    if '--stop' in argv:
        i = argv.index('--stop')
        ks = [int(x) for x in argv[i + 1].split(',')]
        del argv[i:i + 2]
    args = [a for a in argv if not a.startswith('--')]
    if len(args) != 1:
        sys.exit(__doc__)
    runs = {}
    for d in sorted(glob.glob(os.path.join(args[0], '*-ATF*'))):
        log = os.path.join(d, 'build.log')
        if os.path.exists(log):
            e = parse(log)
            if e:
                runs[os.path.basename(d)] = e
    if not runs:
        sys.exit('no trace lines under ' + args[0])
    allv = [e for es in runs.values() for e in es]
    n = len(allv)

    # time by part
    prep = sum(max(e['prep'] for e in es if (e['search'], e['prefix']) == k) for es in runs.values() for k in {(e['search'], e['prefix']) for e in es})
    part = {k: sum(e[k] for e in allv) for k in ('tt2', 'late', 'key', 'measure')}
    fit = sum(e['fit'] for e in allv if not e['hit'])
    total = prep + fit + sum(part.values())
    hits = sum(1 for e in allv if e['hit'])
    print('%d runs, %d strategy runs (%.0f per run), %d of them fits from the cache (%.0f %%)' % (len(runs), n, n / len(runs), hits, 100 * hits / n))
    print('work %.0f s: fits %.0f s (%.0f %%), cached netlist passes %.0f s (%.0f %%), late passes %.0f s (%.0f %%), cache key %.0f s (%.0f %%), .tt2 %.0f s (%.0f %%), timing %.0f s (%.0f %%)' % (
        total, fit, 100 * fit / total, prep, 100 * prep / total, part['late'], 100 * part['late'] / total, part['key'], 100 * part['key'] / total,
        part['tt2'], 100 * part['tt2'] / total, part['measure'], 100 * part['measure'] / total))
    failed = [e for e in allv if not e['ok'] and not e['hit']]
    print('failed fits: %d, %.0f s (%.0f %% of the fitting time); by kind: %s' % (
        len(failed), sum(e['fit'] for e in failed), 100 * sum(e['fit'] for e in failed) / max(fit, 1e-9),
        ', '.join('%s %d (%.0f s)' % (k, c, sum(e['fit'] for e in failed if e['kind'] == k)) for k, c in collections.Counter(e['kind'] for e in failed).most_common())))

    # repeated work
    cross = same_fuses = 0
    cross_s = same_s = 0.0
    for es in runs.values():
        seen_net, seen_f = {}, set()
        for e in sorted(es, key=lambda e: e['t']):
            if not e['hit']:
                if e['net'] in seen_net and seen_net[e['net']] != e['search']:
                    cross += 1
                    cross_s += e['fit']
                seen_net.setdefault(e['net'], e['search'])
                if e['ok']:
                    if e['fuses'] in seen_f:
                        same_fuses += 1
                        same_s += e['fit']
                    seen_f.add(e['fuses'])
    print('repeated: %d fits (%.0f s) of a netlist another candidate of the build had fitted; %d fits (%.0f s) gave fuses an earlier fit of the build gave' % (
        cross, cross_s, same_fuses, same_s))
    distinct = sum(len({(e['mcs'], e['delay']) for e in es if e['ok']}) for es in runs.values())
    print('distinct results (macrocells, delay): %.1f per run from %.0f fitted strategy runs per run' % (
        distinct / len(runs), sum(1 for e in allv if e['ok']) / len(runs)))

    # early stop
    full_work = {r: work(es) for r, es in runs.items()}
    for goal, exp in GOALS:
        print('goal %s:' % goal)
        full = {r: best(es, exp) for r, es in runs.items()}
        for k in ks:
            worse, saved, lost_mc, slow = [], 0.0, 0, []
            for r, es in runs.items():
                kept = stopped(es, k, exp)
                saved += full_work[r] - work(kept)
                b, f = best(kept, exp), full[r]
                if f and (not b or cost(b, exp) > cost(f, exp)):
                    worse.append((r, (f['mcs'], f['delay']), (b['mcs'], b['delay']) if b else None))
            print('  stop after %2d without a better fit: %5.1f %% of the work saved; %d of %d runs end worse%s' % (
                k, 100 * saved / sum(full_work.values()), len(worse), len(runs),
                (': ' + '; '.join('%s %s -> %s' % (r.replace('-ATF', ' ').split('AS-')[0], f, b) for r, f, b in worse[:6]) + (' …' if len(worse) > 6 else '')) if worse else ''))

    # what each part of the queue costs and brings
    fams = sorted({family(e) for e in allv})
    for e in allv:
        e['fam'] = family(e)
    print('by part of the queue (work without it: the cached passes it alone needs are not counted):')
    print('  %-18s %7s %7s %7s %6s | runs that end worse without it: density, area, speed | per order: left out of order 1 and 2' % ('part', 'runs', 'work s', 'share', 'fail'))
    tot_work = sum(full_work.values())
    for f in fams:
        mine = [e for e in allv if e['fam'] == f]
        w = sum(e['tt2'] + e['late'] + e['key'] + e['measure'] + (0.0 if e['hit'] else e['fit']) for e in mine)
        cols = []
        for goal, exp in GOALS:
            worse = worse_o = 0
            for r, es in runs.items():
                full = best(es, exp)
                if not full:
                    continue
                b = best([e for e in es if e['fam'] != f], exp)
                worse += b is None or cost(b, exp) > cost(full, exp)
                b = best([e for e in es if e['fam'] != f or e['order'] == 0], exp)
                worse_o += b is None or cost(b, exp) > cost(full, exp)
            cols.append((worse, worse_o))
        print('  %-18s %7d %7.0f %6.1f%% %5.0f%% | %31s | %s' % (
            f, len(mine), w, 100 * w / tot_work, 100 * sum(1 for e in mine if not e['ok']) / max(len(mine), 1),
            ', '.join('%d' % c[0] for c in cols), ', '.join('%d' % c[1] for c in cols)))
    # candidates that are the same netlist
    dup = dup_s = 0
    for es in runs.values():
        by = collections.defaultdict(list)
        for e in es:
            by[e['search']].append(e)
        seen = set()
        for s, se in sorted(by.items()):
            k = frozenset((e['order'], e['si'], e['net']) for e in se)
            if k in seen:
                dup += 1
                dup_s += work(se)
            seen.add(k)
    print('candidates identical to another candidate of their build: %d searches, %.0f s' % (dup, dup_s))
    # the orders
    for goal, exp in GOALS:
        only = collections.Counter()
        for r, es in runs.items():
            full = best(es, exp)
            if not full:
                continue
            reach = {o for o in (0, 1, 2) if (lambda b: b and cost(b, exp) <= cost(full, exp))(best([e for e in es if e['order'] == o], exp))}
            only['+'.join(str(o) for o in sorted(reach))] += 1
        print('goal %s: orders that reach the best result alone: %s' % (goal, ', '.join('%s: %d runs' % kv for kv in sorted(only.items()))))

    if '--runs' in sys.argv:
        print('per run (area): work, strategy runs, when the best fit was found (s, strategy position)')
        for r, es in sorted(runs.items(), key=lambda x: -full_work[x[0]]):
            b = best(es, 0.5)
            print('  %-34s %6.1f s %4d runs  best %s' % (r, full_work[r], len(es), 'at %.1f s, si %d (%d MC, %.1f ns)' % (b['t'], b['si'], b['mcs'], b['delay']) if b else '-'))

    if '--cover' in sys.argv:
        for goal, exp in GOALS:
            reach = collections.defaultdict(set)
            fits = {r: best(es, exp) for r, es in runs.items()}
            for r, es in runs.items():
                if not fits[r]:
                    continue
                c = cost(fits[r], exp)
                for e in es:
                    if e['ok'] and e['met'] == fits[r]['met'] and cost(e, exp) <= c:
                        reach[e['sig']].add(r)
            todo = {r for r in runs if fits[r]}
            order = []
            while todo:
                sig = max(reach, key=lambda s: (len(reach[s] & todo), s))
                got = reach[sig] & todo
                if not got:
                    break
                order.append((sig, len(got)))
                todo -= got
            print('goal %s: %d strategies give every run its best (of %d distinct strategies run):' % (goal, len(order), len(reach)))
            short = lambda s: ' '.join(kv.replace(': ', '=') for kv in s.split(', ') if not kv.endswith(': false') and not kv.endswith(': 0'))
            for sig, c in order[:40]:
                print('  %3d  %s' % (c, short(sig)))


if __name__ == '__main__':
    main()
