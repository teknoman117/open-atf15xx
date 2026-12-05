//! Foldback expanders (spec F4.3, F2.6): the macrocell that hosts each foldback product.

use super::*;

/// Foldback expanders (spec F4.6a): one macrocell per (foldback, block), hosted on free
/// macrocells or on logic with a free PT.
pub(super) fn host_foldbacks(
    design: &Design,
    opts: &Options,
    placed: &mut Placed,
    plans: &mut [PtPlan],
    fold_products: &FoldTable,
) -> Result<Folds, FitError> {
    let Placed { uses, place_of, .. } = placed;
    // ---- foldback expanders: one free macrocell per (product, block), highest first
    let mut fold_mc: BTreeMap<(String, usize), u16> = BTreeMap::new();
    for (i, c) in design.cells.iter().enumerate() {
        let b = (mc_of(place_of, &c.name) as usize - 1) / 16;
        let mut folds_needed: Vec<String> = plans[i]
            .pts
            .values()
            .chain(plans[i].helper_pts.values())
            .flatten()
            .filter_map(|(s, _)| if let Signal::Fold(k) = s { Some(k.clone()) } else { None })
            .collect();
        // a foldback product may itself read foldbacks (NAND of NANDs = OR of products, see
        // one_product): host those in the same block too, inner ones after their readers
        let mut q = 0;
        while q < folds_needed.len() {
            let inner: Vec<String> = fold_products
                .get(&folds_needed[q])
                .map(|p| p.iter().filter_map(|(s, _)| if let Signal::Fold(k) = s { Some(k.clone()) } else { None }).collect())
                .unwrap_or_default();
            for k in inner {
                if !folds_needed.contains(&k) {
                    folds_needed.push(k);
                }
            }
            q += 1;
        }
        for k in &folds_needed {
            {
                {
                    if fold_mc.contains_key(&(k.clone(), b)) {
                        continue;
                    }
                    let taken = |m: usize, fold_mc: &BTreeMap<(String, usize), u16>| fold_mc.values().any(|&x| x as usize == m);
                    // with logic doubling (dense designs) keep free macrocells free: host on logic first
                    let mut m = if opts.logic_doubling || opts.density {
                        None
                    } else {
                        (b * 16 + 1..=b * 16 + 16)
                            .rev()
                            .find(|&m| uses[m].cell.is_none() && uses[m].helper_for.is_none() && !taken(m, &fold_mc))
                    };
                    if m.is_none() {
                        // host on a macrocell with logic whose plan leaves a PT free: move its PT1 there
                        // (also the reading cell itself: its PT1 becomes the foldback line and its sum
                        // reads the fold through another PT, as the vendor does)
                        m = (b * 16 + 1..=b * 16 + 16).rev().find(|&m| {
                            uses[m].helper_for.is_none()
                                && uses[m].cell.map_or(false, |j| !taken(m, &fold_mc) && fold_movable(&plans[j]).is_some())
                        });
                        if let Some(mm) = m {
                            let j = uses[mm].cell.unwrap();
                            let k2 = fold_movable(&plans[j]).unwrap();
                            let pl = &mut plans[j];
                            if let Some(p1) = pl.pts.remove(&1) {
                                pl.pts.insert(k2, p1);
                                pl.in_sum.remove(&1);
                                pl.in_sum.insert(k2);
                            }
                            pl.fold_host = true;
                        }
                    }
                    if m.is_none() {
                        m = (b * 16 + 1..=b * 16 + 16)
                            .rev()
                            .find(|&m| uses[m].cell.is_none() && uses[m].helper_for.is_none() && !taken(m, &fold_mc));
                    }
                    if m.is_none() && std::env::var_os("ATF_FIT_DEBUG").is_some() {
                        let here: Vec<&String> = fold_mc.iter().filter(|((_, bb), _)| *bb == b).map(|((k, _), _)| k).collect();
                        eprintln!("fold hosting: block {b}: {} foldbacks hosted, need {k}; macrocells:", here.len());
                        for h in &here {
                            eprintln!("  hosted: {h}");
                        }
                        for m in b * 16 + 1..=b * 16 + 16 {
                            let why = match uses[m].cell {
                                None if uses[m].helper_for.is_some() => "cascade helper".to_string(),
                                None => "free".into(),
                                Some(j) => {
                                    let pl = &plans[j];
                                    format!(
                                        "{} pts {:?} sum {:?} fold_host {} hosted {} helpers {}",
                                        design.cells[j].name,
                                        pl.pts.keys().collect::<Vec<_>>(),
                                        pl.in_sum,
                                        pl.fold_host,
                                        pl.hosted.is_some(),
                                        pl.helper_pts.len()
                                    )
                                }
                            };
                            eprintln!("  MC{m}: {}{}", if taken(m, &fold_mc) { "[hosts a fold] " } else { "" }, why);
                        }
                    }
                    let Some(m) = m else {
                        return err_r(
                            FitErrorKind::Capacity,
                            Reason::NoFoldbackHost(c.name.clone(), b),
                            format!("{}: no free macrocell for a foldback expander", c.name),
                        );
                    };
                    fold_mc.insert((k.clone(), b), m as u16);
                }
            }
        }
    }
    if std::env::var_os("ATF_FOLD_DEBUG").is_some() {
        let blocks: BTreeSet<usize> = fold_mc.keys().map(|(_, b)| *b).collect();
        for b in blocks {
            let here: Vec<String> = fold_mc
                .iter()
                .filter(|((_, bb), _)| *bb == b)
                .map(|((k, _), m)| format!("{k}@MC{m}{}", if uses[*m as usize].cell.is_none() { "(free)" } else { "" }))
                .collect();
            eprintln!("fold block {}: {}", "ABCDEFGH".as_bytes()[b] as char, here.join(" "));
            for m in b * 16 + 1..=b * 16 + 16 {
                let what = match uses[m].cell {
                    None if uses[m].helper_for.is_some() => "helper".to_string(),
                    None => "free".into(),
                    Some(j) => format!(
                        "{} sum PTs {} movable {} fold_host {}",
                        design.cells[j].name,
                        plans[j].in_sum.len(),
                        fold_movable(&plans[j]).is_some(),
                        plans[j].fold_host
                    ),
                };
                eprintln!("   MC{m}: {what}");
            }
        }
    }
    let fold_at: BTreeMap<u16, Vec<(Signal, bool)>> = fold_mc.iter().map(|((k, _), &m)| (m, fold_products[k].clone())).collect();

    Ok(Folds { fold_mc, fold_at })
}

/// Foldbacks hosted on a macrocell that holds no cell (each one a macrocell more): per such
/// host, its block and the cells of that block that read it, the reading cell of a cascade
/// helper being the cell its chain feeds (spec F4.6a).
pub(super) fn free_fold_hosts(r: &FitResult) -> Vec<(u16, u16, Vec<String>)> {
    use atf15xx_arch::decode::{Literal, PtUse};
    let names: BTreeSet<&str> = r.design.cells.iter().map(|c| c.name.as_str()).collect();
    let mut cell_at: BTreeMap<u16, &str> = BTreeMap::new();
    for (n, p) in &r.placement {
        if let (true, Place::Pin { mc, .. } | Place::Node { mc }) = (names.contains(n.as_str()), p) {
            cell_at.entry(*mc).or_insert(n.as_str());
        }
    }
    let dec = atf15xx_arch::decode::decode(r.device.family, &r.fuses.bits);
    let cfg: BTreeMap<u16, &atf15xx_arch::decode::MacrocellConfig> = dec.macrocells.iter().map(|m| (m.mc, m)).collect();
    // the cell a macrocell's product terms serve: its own, or (a cascade helper) the next one's
    let owner = |mut m: u16| -> Option<&str> {
        for _ in 0..16 {
            if let Some(n) = cell_at.get(&m) {
                return Some(n);
            }
            if !cfg.get(&m).is_some_and(|c| c.cascade_out) {
                return None;
            }
            m += 1;
        }
        None
    };
    let mut out = vec![];
    for m in &dec.macrocells {
        if m.pt_use[0] != PtUse::Foldback || cell_at.contains_key(&m.mc) {
            continue;
        }
        let b = (m.mc - 1) / 16;
        let local = ((m.mc - 1) % 16) as u8;
        let mut readers: BTreeSet<String> = BTreeSet::new();
        for o in dec.macrocells.iter().filter(|o| (o.mc - 1) / 16 == b) {
            let reads = o.pts.iter().flatten().any(|p| p.iter().any(|l| *l == Literal::Foldback { local }));
            if reads {
                if let Some(n) = owner(o.mc) {
                    readers.insert(n.to_string());
                }
            }
        }
        out.push((b, m.mc, readers.into_iter().collect()));
    }
    out
}

/// Foldback hosting repair (spec F4.6a): while a fit hosts foldbacks on macrocells of their own,
/// fit again with a reader of those foldbacks kept out of their block (the reader that reads the
/// most of them first; cells with a pin constraint stay), and keep a fit that uses fewer
/// macrocells. At most [`FOLD_REPAIR_ROUNDS`] rounds of [`FOLD_REPAIR_TRIES`] attempts.
pub(super) fn repair_fold_hosting(
    r: FitResult,
    avoid: &BTreeSet<(String, u16)>,
    attempt: impl Fn(&BTreeSet<(String, u16)>) -> Result<FitResult, FitError>,
    deadline: Option<std::time::Instant>,
) -> FitResult {
    let mut best = r;
    let mut used = crate::search::macrocells_used(&best);
    let mut av = avoid.clone();
    for _ in 0..FOLD_REPAIR_ROUNDS {
        let free = free_fold_hosts(&best);
        if free.is_empty() {
            break;
        }
        // candidates: (block, reader) by the number of free-hosted foldbacks it reads there
        let mut count: BTreeMap<(u16, String), usize> = BTreeMap::new();
        for (b, _, readers) in &free {
            for n in readers {
                if best.design.cell(n).is_some_and(|c| c.pin.is_none() && c.node.is_none()) && !av.contains(&(n.clone(), *b)) {
                    *count.entry((*b, n.clone())).or_insert(0) += 1;
                }
            }
        }
        let mut cands: Vec<((u16, String), usize)> = count.into_iter().collect();
        cands.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut improved = false;
        for ((b, n), _) in cands.into_iter().take(FOLD_REPAIR_TRIES) {
            if deadline.is_some_and(|t| std::time::Instant::now() >= t) {
                return best;
            }
            let mut a2 = av.clone();
            a2.insert((n, b));
            if let Ok(r2) = attempt(&a2) {
                let u2 = crate::search::macrocells_used(&r2);
                if u2 < used {
                    best = r2;
                    used = u2;
                    av = a2;
                    improved = true;
                    break;
                }
            }
        }
        if !improved {
            break;
        }
    }
    best
}

/// [`repair_fold_hosting`]'s bounds: rounds, and attempts per round.
const FOLD_REPAIR_ROUNDS: usize = 4;
const FOLD_REPAIR_TRIES: usize = 6;
