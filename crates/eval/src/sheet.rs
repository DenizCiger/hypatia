use crate::expr::{Scope, UserFn, each, eval, eval_each, range_names};
use crate::kept::{self, Budget, Kept, Open};
use crate::labels::defined;
use crate::locate::{Place, check_statement, find_statement, find_symbolic, under};
use crate::matrix::Place as Written;
use crate::symbolic::{Defs, Exact, fill};
use crate::{Error, Func, Symbolic, Value};
use hypatia_model::{Content, Expr, Ident, Plot, Region, Worksheet};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What evaluating one math region gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub region: u32,
    /// `Ok(None)`: nothing to compute (`P(X > 200) = 0.8` written down without evaluation).
    pub value: Result<Option<Value>, Error>,
    /// The parts of the formula the error is in, which get a red frame.
    pub at: Place,
    /// Uses a symbolic result stored in the file, which is stale if its inputs changed.
    pub uses_stored_symbolic: bool,
    /// The region's expression with fresh symbolic results, if it has any `→`.
    pub filled: Option<Expr>,
    /// For a plot: its traces and scales.
    pub plot: Option<crate::PlotOutcome>,
    /// Not worked out yet; the rest then says nothing.
    pub waiting: Option<Waiting>,
    /// The names in it which the sheet has defined further up.
    pub taken: Vec<Ident>,
    /// `ORIGIN` where it stands: the number of the first row and column.
    pub origin: i64,
}

/// What a formula waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waiting {
    /// The answer to a `→` of its own.
    Answer,
    /// A name from a formula above that waits.
    Name,
}

impl Outcome {
    fn waiting(region: u32, why: Waiting) -> Self {
        Self { waiting: Some(why), ..Self::without_value(region) }
    }

    fn without_value(region: u32) -> Self {
        Self {
            region,
            value: Ok(None),
            at: vec![],
            uses_stored_symbolic: false,
            filled: None,
            plot: None,
            waiting: None,
            taken: vec![],
            origin: 0,
        }
    }
}

/// Room for `MAX_DEPTH` nested evaluations, also in debug builds.
pub(crate) const STACK_BYTES: usize = 64 * 1024 * 1024;

/// All math regions in reading order. An error in one region does not stop the others.
/// Runs on its own thread, so that deep recursion cannot overflow the caller's stack.
/// Symbolic results are taken from the file.
pub fn evaluate(ws: &Worksheet) -> std::io::Result<Vec<Outcome>> {
    evaluate_with(ws, None)
}

/// With the results in `kept`, and no longer than `budget`: the rest waits.
pub fn evaluate_kept(
    ws: &Worksheet,
    sym: Option<&mut (dyn Symbolic + Send)>,
    kept: &Kept,
    budget: Budget,
) -> std::io::Result<(Vec<Outcome>, Open)> {
    apart(|| kept::with(kept, budget, || with_usual_operators(ws, sym)))
}

/// With a symbolic engine, every `→` is worked out afresh.
pub fn evaluate_with(
    ws: &Worksheet,
    sym: Option<&mut (dyn Symbolic + Send)>,
) -> std::io::Result<Vec<Outcome>> {
    apart(|| with_usual_operators(ws, sym))
}

/// `f` on a thread with a stack that is large enough.
fn apart<T: Send>(f: impl FnOnce() -> T + Send) -> std::io::Result<T> {
    std::thread::scope(|s| {
        let worker = std::thread::Builder::new().stack_size(STACK_BYTES).spawn_scoped(s, f)?;
        worker.join().map_err(|_| std::io::Error::other("evaluation panicked"))
    })
}

fn with_usual_operators(ws: &Worksheet, sym: Option<&mut (dyn Symbolic + Send)>) -> Vec<Outcome> {
    let Some(usual) = crate::written::usual(ws) else { return all(ws, sym) };
    let mut outcomes = all(&usual, sym);
    for o in &mut outcomes {
        if let (Some(done), Some(r)) = (&mut o.filled, ws.region(o.region))
            && let Content::Math(m) = &r.content
        {
            *done = crate::written::as_written(&m.expr, done);
        }
    }
    outcomes
}

/// The name whose value the statement `e` changes.
pub(crate) fn changed_name(e: &Expr) -> Option<&Ident> {
    let Expr::Define { lhs, .. } = e else { return None };
    match lhs.as_ref() {
        Expr::Id { name, .. } => Some(name),
        lhs => match (target(lhs), lhs) {
            (Some((name, ..)), _) => Some(name),
            (None, Expr::Call { func, .. }) => match func.as_ref() {
                Expr::Id { name, .. } => Some(name),
                _ => None,
            },
            _ => None,
        },
    }
}

fn all(ws: &Worksheet, mut sym: Option<&mut (dyn Symbolic + Send)>) -> Vec<Outcome> {
    let mut scope = Scope::new();
    let mut exact = Exact::default();
    let mut defs = Defs::new();
    let mut formulas = Scope::new();
    // Names whose value is not known yet, because the formula that defines them waits.
    let mut open: HashSet<Ident> = HashSet::new();
    // The names of the sheet at this point, also those without a value yet.
    let mut names: HashSet<Ident> = HashSet::new();
    // What names stand for matters only to `→`, and to matrices written place by place.
    let stand_for = ws.regions.iter().flat_map(Region::with_formulas).any(|r| match &r.content {
        Content::Math(m) => {
            has_symbolic(&m.expr)
                || matches!(&m.expr, Expr::Define { lhs, .. } if target(lhs).is_some())
        }
        _ => false,
    });
    let mut outcome = |r: &Region| {
        let origin = crate::expr::origin(&scope) as i64;
        let o = match &r.content {
            Content::Math(m) if !is_clear_call(&m.expr, &scope) && needs(&m.expr, &open) => {
                wait(&m.expr, &mut open, &mut scope, &mut formulas, &mut exact, &mut defs);
                Some(Outcome::waiting(r.id, Waiting::Name))
            }
            Content::Math(m) => {
                let symbolic = has_symbolic(&m.expr);
                // Of several arrows those that have a result keep it when a later one fails.
                let mut front = None;
                let filled = match &mut sym {
                    Some(sym) if symbolic => {
                        let known = with_formulas(&scope, &formulas);
                        let filled = fill(&m.expr, &known, &exact, &defs, &mut **sym);
                        if sym.missing() | kept::missing() {
                            drop(known);
                            wait(
                                &m.expr,
                                &mut open,
                                &mut scope,
                                &mut formulas,
                                &mut exact,
                                &mut defs,
                            );
                            return Some((Outcome::waiting(r.id, Waiting::Answer), origin));
                        }
                        Some(filled.map_err(|e| {
                            let mut works = |part: &Expr| {
                                let e = Expr::SymEval {
                                    expr: Box::new(part.clone()),
                                    command: None,
                                    result: None,
                                };
                                fill(&e, &known, &exact, &defs, &mut **sym).is_ok()
                            };
                            let at = locate_symbolic(&m.expr, &e, &mut works);
                            front = front_filled(&m.expr, &mut |e: &Expr| {
                                fill(e, &known, &exact, &defs, &mut **sym).ok()
                            });
                            (e, at)
                        }))
                    }
                    _ => None,
                };
                // Where the error is, is not known yet either.
                if sym.as_mut().is_some_and(|sym| sym.missing()) | kept::missing() {
                    wait(&m.expr, &mut open, &mut scope, &mut formulas, &mut exact, &mut defs);
                    return Some((Outcome::waiting(r.id, Waiting::Answer), origin));
                }
                known_again(&m.expr, &scope, &mut open);
                let old = match &m.expr {
                    Expr::Define { lhs, .. } => target(lhs).and_then(|t| scope.get(t.0).cloned()),
                    _ => None,
                };
                let (value, filled, stored) = match filled {
                    Some(Ok(filled)) => (kept::statement(&filled, &mut scope), Some(filled), false),
                    Some(Err(e)) => {
                        forget(&m.expr, &mut scope);
                        (Some(Err(e)), front, false)
                    }
                    None => (kept::statement(&m.expr, &mut scope), None, symbolic),
                };
                let Some(value) = value else {
                    kept::missing();
                    wait(&m.expr, &mut open, &mut scope, &mut formulas, &mut exact, &mut defs);
                    return Some((Outcome::waiting(r.id, Waiting::Answer), origin));
                };
                let formula = match &value {
                    Err((Error::Undefined(_), _)) => {
                        formula_of(&m.expr, &with_formulas(&scope, &formulas))
                    }
                    _ => None,
                };
                forget(&m.expr, &mut formulas);
                formulas.extend(formula);
                let (value, at) = match value {
                    Ok(v) => (Ok(v), vec![]),
                    Err((e, at)) => (Err(e), at),
                };
                let done = filled.as_ref().unwrap_or(&m.expr);
                let places = with_place(done, &value, old, &scope, &exact, &defs);
                if stand_for {
                    remember(done, &value, &scope, &mut exact, &mut defs);
                }
                if let Some((name, matrix)) = places {
                    // It has no value while there are names without one in it.
                    scope.remove(&name);
                    defs.insert(name, matrix);
                }
                // `C := x + 1 →` has its result, though `C` has no value.
                let finished = matches!(value, Err(Error::Undefined(_)))
                    && matches!(&filled, Some(Expr::Define { rhs, .. })
                        if matches!(rhs.as_ref(), Expr::SymEval { result: Some(_), .. }));
                let (value, at) = if finished { (Ok(None), vec![]) } else { (value, at) };
                Some(Outcome {
                    region: r.id,
                    value,
                    at,
                    uses_stored_symbolic: stored,
                    filled,
                    plot: None,
                    waiting: None,
                    taken: vec![],
                    origin: 0,
                })
            }
            Content::Plot(p) if plot_formulas(p).any(|e| needs(e, &open)) => {
                Some(Outcome::waiting(r.id, Waiting::Name))
            }
            Content::Plot(p) => Some(match kept::plot(p, &scope) {
                None => Outcome::waiting(r.id, Waiting::Answer),
                Some(o) => Outcome {
                    region: r.id,
                    value: Ok(None),
                    at: vec![],
                    uses_stored_symbolic: false,
                    filled: None,
                    plot: Some(o),
                    waiting: None,
                    taken: vec![],
                    origin: 0,
                },
            }),
            _ => None,
        };
        o.map(|o| (o, origin))
    };
    // What is defined with `≡` holds everywhere, also above it. `:=` for the same name is an error, and so
    // is each of several `≡` for one name, which then has no value (recorded).
    let global = |r: &Region| matches!(&r.content, Content::Math(m) if matches!(m.expr, Expr::Define { global: true, .. }));
    let off = |r: &Region| matches!(&r.content, Content::Math(m) if m.is_off());
    let order = ws.reading_order().into_iter().filter(|r| !off(r));
    let order: Vec<_> = order.enumerate().collect();
    let mut everywhere: HashMap<&Ident, usize> = HashMap::new();
    for (_, r) in order.iter().filter(|(_, r)| global(r)) {
        if let Content::Math(m) = &r.content
            && let Some((name, _)) = defined(&m.expr)
        {
            *everywhere.entry(name).or_default() += 1;
        }
    }
    let (first, rest): (Vec<_>, Vec<_>) = order.into_iter().partition(|(_, r)| global(r));
    let mut outcomes: Vec<_> = (first.into_iter().chain(rest))
        .filter_map(|(at, r)| {
            let own_name = match &r.content {
                Content::Math(m) => defined(&m.expr).map(|(name, _)| name),
                _ => None,
            };
            if let Some(name) = own_name {
                let error = match everywhere.get(name) {
                    Some(_) if !global(r) => Some(Error::Global(name.clone())),
                    Some(2..) => Some(Error::GlobalTwice(name.clone())),
                    _ => None,
                };
                if let Some(e) = error {
                    let all = Outcome { at: vec![vec![]], ..Outcome::without_value(r.id) };
                    return Some((at, Outcome { value: Err(e), ..all }));
                }
            }
            let (mut o, origin) = outcome(r)?;
            let mut own = vec![];
            match &r.content {
                Content::Math(m) => {
                    used(&m.expr, &names, &mut own);
                    match (defined(&m.expr), &m.expr) {
                        (Some((name, _)), _) if o.value.is_ok() => {
                            names.insert(name.clone());
                        }
                        (Some((name, _)), _) => {
                            names.remove(name);
                        }
                        (None, Expr::Call { func, args }) if is_clear_name(func, &names) => {
                            for a in args {
                                if let Expr::Id { name, .. } = a {
                                    names.remove(name);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Content::Plot(p) => plot_formulas(p).for_each(|e| used(e, &names, &mut own)),
                _ => {}
            }
            (o.taken, o.origin) = (own, origin);
            Some((at, o))
        })
        .collect();
    outcomes.sort_by_key(|(at, _)| *at);
    outcomes.into_iter().map(|(_, o)| o).collect()
}

/// Which of `names` are in `e`.
fn used(e: &Expr, names: &HashSet<Ident>, out: &mut Vec<Ident>) {
    match e {
        Expr::Id { name, .. } if names.contains(name) && !out.contains(name) => {
            out.push(name.clone());
        }
        Expr::Define { lhs: a, rhs: b, .. } => {
            used(a, names, out);
            used(b, names, out);
        }
        Expr::Parens(a) | Expr::Eval { expr: a, .. } => used(a, names, out),
        Expr::SymEval { expr, result, .. } => {
            used(expr, names, out);
            result.iter().for_each(|r| used(r, names, out));
        }
        Expr::Call { func, args } => {
            used(func, names, out);
            args.iter().for_each(|a| used(a, names, out));
        }
        Expr::Apply { args: all, .. }
        | Expr::Sequence(all)
        | Expr::Stack(all)
        | Expr::Matrix { items: all, .. } => all.iter().for_each(|a| used(a, names, out)),
        _ => {}
    }
}

fn is_clear_name(func: &Expr, names: &HashSet<Ident>) -> bool {
    matches!(func, Expr::Id { name, .. } if *name == Ident::new("clear") && !names.contains(name))
}

/// `e` cannot be worked out yet: what it defines is not known, and an older value does not count.
fn wait(
    e: &Expr,
    open: &mut HashSet<Ident>,
    scope: &mut Scope,
    formulas: &mut Scope,
    exact: &mut Exact,
    defs: &mut Defs,
) {
    forget(e, scope);
    forget(e, formulas);
    if let Some((name, _)) = defined(e) {
        exact.forget(name);
        defs.remove(name);
        open.insert(name.clone());
    }
}

/// `e` is worked out: what it defines or clears waits no longer.
fn known_again(e: &Expr, scope: &Scope, open: &mut HashSet<Ident>) {
    if open.is_empty() {
        return;
    }
    if let Some((name, _)) = defined(e) {
        open.remove(name);
    }
    if let Expr::Call { func, args } = e
        && is_clear(func, scope)
    {
        for a in args {
            if let Expr::Id { name, .. } = a {
                open.remove(name);
            }
        }
    }
}

fn is_clear_call(e: &Expr, scope: &Scope) -> bool {
    matches!(e, Expr::Call { func, .. } if is_clear(func, scope))
}

/// Whether one of the `open` names is needed to work out `e`. A name a definition only gives a value
/// to, or the argument of a function, is not.
fn needs(e: &Expr, open: &HashSet<Ident>) -> bool {
    if open.is_empty() {
        return false;
    }
    let any = |all: &[Expr]| all.iter().any(|a| needs(a, open));
    match e {
        Expr::Id { name, .. } => open.contains(name),
        Expr::Define { lhs, rhs, .. } => match lhs.as_ref() {
            Expr::Id { .. } => needs(rhs, open),
            Expr::Call { func, args } if matches!(func.as_ref(), Expr::Id { .. }) => {
                let mut open = open.clone();
                for a in args {
                    if let Expr::Id { name, .. } = a {
                        open.remove(name);
                    }
                }
                needs(rhs, &open)
            }
            lhs => needs(lhs, open) || needs(rhs, open),
        },
        Expr::Parens(a) | Expr::Eval { expr: a, .. } => needs(a, open),
        // The old result says nothing.
        Expr::SymEval { expr, command, .. } => {
            needs(expr, open) || command.as_deref().is_some_and(|c| needs(c, open))
        }
        Expr::Apply { args, .. } => any(args),
        Expr::Call { func, args } => needs(func, open) || any(args),
        Expr::Sequence(items) | Expr::Stack(items) | Expr::Matrix { items, .. } => any(items),
        Expr::Real(_) | Expr::Str(_) | Expr::Placeholder | Expr::Raw(_) => false,
    }
}

/// Everything a plot is calculated from.
fn plot_formulas(p: &Plot) -> impl Iterator<Item = &Expr> {
    [&p.x, &p.y].into_iter().flat_map(|a| {
        let names = a.names.iter().flat_map(|n| [&n.expr, &n.unit]);
        names.chain(&a.start).chain(&a.second).chain(&a.end)
    })
}

/// What is known to `→`: also the functions whose formula has a name that is not defined.
fn with_formulas<'a>(scope: &'a Scope, formulas: &Scope) -> Cow<'a, Scope> {
    if formulas.is_empty() {
        return Cow::Borrowed(scope);
    }
    let mut all = scope.clone();
    all.extend(formulas.iter().map(|(n, f)| (n.clone(), f.clone())));
    Cow::Owned(all)
}

/// `f(x) := x + a` without a value for `a`: `f` is undefined for `=`, but `f(b) →` is `b + a`.
fn formula_of(e: &Expr, scope: &Scope) -> Option<(Ident, Value)> {
    let Expr::Define { lhs, rhs, .. } = e else { return None };
    if !matches!(lhs.as_ref(), Expr::Call { func, .. } if matches!(func.as_ref(), Expr::Id { .. }))
    {
        return None;
    }
    let (name, value) = function(lhs, rhs, scope).ok()?;
    Some((name.clone(), value))
}

/// A failed statement must not leave an older value of its name behind.
fn forget(e: &Expr, scope: &mut Scope) {
    if let Expr::Call { func, args } = e
        && is_clear(func, scope)
    {
        for a in args {
            if let Expr::Id { name, .. } = a {
                scope.remove(name);
            }
        }
    }
    if let Expr::Define { lhs, .. } = e {
        if let Some((name, ..)) = target(lhs) {
            scope.remove(name);
        }
        match lhs.as_ref() {
            Expr::Id { name, .. } => {
                scope.remove(name);
            }
            Expr::Call { func, .. } => {
                if let Expr::Id { name, .. } = func.as_ref() {
                    scope.remove(name);
                }
            }
            _ => {}
        }
    }
}

/// `a → →` whose last arrows have no result: those before them with theirs. `None` if there is none.
fn front_filled(e: &Expr, fill: &mut dyn FnMut(&Expr) -> Option<Expr>) -> Option<Expr> {
    match e {
        Expr::SymEval { expr, command, .. } if matches!(**expr, Expr::SymEval { .. }) => {
            let front = fill(expr).or_else(|| front_filled(expr, fill))?;
            Some(Expr::SymEval { expr: Box::new(front), command: command.clone(), result: None })
        }
        Expr::Define { lhs, rhs, global } => {
            let rhs = Box::new(front_filled(rhs, fill)?);
            Some(Expr::Define { lhs: lhs.clone(), rhs, global: *global })
        }
        _ => None,
    }
}

/// The place of a `→` in a formula and what is wrong there.
fn locate_symbolic(e: &Expr, why: &Error, works: &mut dyn FnMut(&Expr) -> bool) -> Place {
    match e {
        // The arrow in front, if it already has no result.
        Expr::SymEval { expr, .. } if matches!(**expr, Expr::SymEval { .. }) && !works(expr) => {
            under(0, locate_symbolic(expr, why, works))
        }
        Expr::SymEval { expr, command, .. } => find_symbolic(expr, command.as_deref(), why, works),
        Expr::Define { rhs, .. } => under(1, locate_symbolic(rhs, why, works)),
        Expr::Eval { expr, .. } => under(0, locate_symbolic(expr, why, works)),
        _ => vec![vec![]],
    }
}

/// Work out a statement; an error comes with the parts of the formula it is in.
pub(crate) fn run_located(e: &Expr, scope: &mut Scope) -> Result<Option<Value>, (Error, Place)> {
    if let Some((error, at)) = check_statement(e, scope) {
        forget(e, scope);
        return Err((error, vec![at]));
    }
    // Only a definition changes what is known, and only over an older value that matters.
    let before = match e {
        Expr::Define { lhs, .. } => match lhs.as_ref() {
            Expr::Id { name, .. } => scope.contains_key(name).then(|| scope.clone()),
            Expr::Call { func, .. } if matches!(func.as_ref(), Expr::Id { .. }) => None,
            _ => Some(scope.clone()),
        },
        _ => None,
    };
    run(e, scope).map_err(|error| {
        let at = find_statement(e, before.as_ref().unwrap_or(scope));
        (error, at)
    })
}

fn run(e: &Expr, scope: &mut Scope) -> Result<Option<Value>, Error> {
    match e {
        Expr::Define { lhs, rhs, .. } => define(lhs, rhs, scope).map(Some),
        // Several solutions are a column of values, which have no `Value` yet.
        Expr::SymEval { result: Some(r), .. } if matches!(r.as_ref(), Expr::Sequence(_)) => {
            Ok(None)
        }
        // A symbolic result that still holds unknowns (`x² − 4.0`) is not a value, and no error.
        Expr::SymEval { result: Some(_), .. } => Ok(eval(e, scope, 0).ok()),
        Expr::Eval { .. } => eval_each(e, scope).map(Some),
        Expr::Call { func, args } if is_clear(func, scope) => {
            for a in args {
                if let Expr::Id { name, .. } = a {
                    scope.remove(name);
                }
            }
            Ok(None)
        }
        // A bare expression is only written down. Mathcad reports no error for `μ = ?` either.
        _ => Ok(None),
    }
}

/// `v[i] := i·a` with a name in it that has no value: the matrix with this place, for `v →`. The places
/// in between are 0.
fn with_place(
    e: &Expr,
    value: &Result<Option<Value>, Error>,
    old: Option<Value>,
    scope: &Scope,
    exact: &Exact,
    defs: &Defs,
) -> Option<(Ident, Expr)> {
    let Expr::Define { lhs, rhs, .. } = e else { return None };
    let (name, idx, _) = target(lhs)?;
    if !matches!(lhs.as_ref(), Expr::Call { .. }) {
        return None;
    }
    let before = match defs.get(name) {
        Some(Expr::Matrix { rows, cols, items }) => Some((*rows, *cols, items.clone())),
        _ => match old {
            Some(Value::Matrix(m)) => {
                let number = |v: &f64| Expr::Real(crate::literal(*v));
                Some((m.rows, m.cols, m.data.iter().map(number).collect()))
            }
            None => None,
            Some(_) => return None,
        },
    };
    let numbers = |all: &[Expr]| all.iter().all(|e| kept::value(e, scope).is_some());
    let named = before.as_ref().is_some_and(|(.., items)| !numbers(items));
    if !(matches!(value, Err(Error::Undefined(_))) || value.is_ok() && named) {
        return None;
    }
    let rhs = match rhs.as_ref() {
        Expr::SymEval { result: Some(r), .. } => r,
        r => r,
    };
    let mut names = index_ranges(lhs, scope);
    names.dedup();
    let origin = crate::expr::origin(scope);
    let mut places: Vec<(usize, usize, Expr)> = vec![];
    let done = each(&names, &mut scope.clone(), &mut |s| {
        let mut at = idx.iter().map(|a| {
            let n = eval(a, s, 0)?.real()? - origin;
            if n.fract() == 0.0 && (0.0..1000.0).contains(&n) {
                Ok(n as usize)
            } else {
                Err(Error::Dimension)
            }
        });
        let r = at.next().ok_or(Error::Dimension)??;
        let c = at.next().transpose()?.unwrap_or(0);
        places.push((r, c, exact.place(rhs, s).ok_or(Error::Dimension)?));
        Ok(())
    });
    done.ok()?;
    let (rows, cols, items) = before.unwrap_or_default();
    if idx.len() == 1 && cols > 1 {
        return None;
    }
    let new_rows = places.iter().map(|p| p.0 + 1).max()?.max(rows);
    let new_cols = places.iter().map(|p| p.1 + 1).max()?.max(cols);
    let mut new = vec![Expr::real("0"); new_rows * new_cols];
    for (i, e) in items.into_iter().enumerate() {
        new[i / rows * new_rows + i % rows] = e;
    }
    for (r, c, e) in places {
        new[c * new_rows + r] = e;
    }
    Some((name.clone(), Expr::Matrix { rows: new_rows, cols: new_cols, items: new }))
}

/// Keep track of what names stand for before `→`.
fn remember(
    e: &Expr,
    value: &Result<Option<Value>, Error>,
    scope: &Scope,
    exact: &mut Exact,
    defs: &mut Defs,
) {
    let ok = value.is_ok();
    match e {
        // The formula of a matrix whose places were changed holds no more; its numbers do.
        Expr::Define { lhs, .. } if target(lhs).is_some() => {
            if let Some((name, ..)) = target(lhs) {
                defs.remove(name);
                exact.forget(name);
            }
        }
        Expr::Define { lhs, rhs, .. } => {
            exact.define(lhs, rhs, value, scope);
            let name = match lhs.as_ref() {
                Expr::Id { name, .. } => name,
                Expr::Call { func, .. } => match func.as_ref() {
                    Expr::Id { name, .. } => name,
                    _ => return,
                },
                _ => return,
            };
            // Behind `→` its result counts.
            let worked = match rhs.as_ref() {
                Expr::SymEval { result: Some(r), .. } if matches!(**r, Expr::Matrix { .. }) => r,
                r => r,
            };
            match worked.clone() {
                r if (ok
                    || matches!(&r, Expr::Matrix { items, .. } if !items.contains(&Expr::Placeholder)))
                    && matches!(lhs.as_ref(), Expr::Id { .. }) =>
                {
                    // The names in a matrix are those of this place.
                    let known = match &r {
                        Expr::Matrix { rows, cols, items } => {
                            let items: Option<Vec<Expr>> =
                                items.iter().map(|e| exact.place(e, scope)).collect();
                            items.map(|items| Expr::Matrix { rows: *rows, cols: *cols, items })
                        }
                        _ => None,
                    };
                    defs.insert(name.clone(), known.unwrap_or(r))
                }
                // A formula with matrices in it and names without a value.
                r if matches!(value, Err(Error::Undefined(_)))
                    && matches!(lhs.as_ref(), Expr::Id { .. })
                    && let Some(r) = crate::symmatrix::with_matrices(&r, defs, scope)
                    && let Some(r) = exact.place(&r, scope) =>
                {
                    defs.insert(name.clone(), r)
                }
                _ => defs.remove(name),
            };
        }
        Expr::Call { func, args } if is_clear(func, scope) => {
            for a in args {
                if let Expr::Id { name, .. } = a {
                    defs.remove(name);
                    exact.forget(name);
                }
            }
        }
        _ => {}
    }
}

fn is_clear(func: &Expr, scope: &Scope) -> bool {
    matches!(func, Expr::Id { name, .. }
        if name.base == "clear" && name.sub.is_none() && !scope.contains_key(name))
}

/// The left side of `v[i] := x`, `A⟨n⟩ := x` and the same for a row: the matrix, the numbers of the place, and
/// how to make the place of them.
type Target<'a> = (&'a Ident, &'a [Expr], fn(Vec<f64>) -> Written);

fn target(lhs: &Expr) -> Option<Target<'_>> {
    use hypatia_model::Op;
    fn id(e: &Expr) -> Option<&Ident> {
        if let Expr::Id { name, .. } = e { Some(name) } else { None }
    }
    match lhs {
        Expr::Call { func, args } => match func.as_ref() {
            Expr::Apply { op: Op::Index, args: base } => {
                Some((id(base.first()?)?, args, Written::Element))
            }
            _ => None,
        },
        Expr::Apply { op: Op::Column, args } => {
            Some((id(args.first()?)?, args.get(1..2)?, |n| Written::Column(n[0])))
        }
        Expr::Apply { op: Op::Row, args } => {
            Some((id(args.first()?)?, args.get(1..2)?, |n| Written::Row(n[0])))
        }
        _ => None,
    }
}

/// The range variables in the index of `v[i] := x`.
pub(crate) fn index_ranges(lhs: &Expr, scope: &Scope) -> Vec<Ident> {
    let idx = target(lhs).map_or(&[][..], |t| t.1);
    idx.iter().flat_map(|i| range_names(i, scope)).collect()
}

/// `v[i] := x`: changes the stored matrix, for a range in the index one place after the other, so that
/// `v[i + 1] := 2 v[i]` sees what it has just written. The result is what was written.
fn assign_into((name, idx, place): Target, rhs: &Expr, scope: &mut Scope) -> Result<Value, Error> {
    let mut names: Vec<Ident> = vec![];
    for n in idx.iter().flat_map(|i| range_names(i, scope)) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let origin = crate::expr::origin(scope);
    let mut written = vec![];
    each(&names, scope, &mut |s| {
        let at = idx
            .iter()
            .map(|a| eval(a, s, 0)?.real().map(|n| n - origin))
            .collect::<Result<_, _>>()?;
        let x = eval(rhs, s, 0)?;
        written.push(x.clone());
        let new = crate::matrix::assign(s.remove(name), &place(at), x)?;
        s.insert(name.clone(), new);
        Ok(())
    })?;
    Ok(match written.pop() {
        Some(x) if names.is_empty() => x.listed(),
        last => {
            written.extend(last);
            Value::of_items(written.len(), 1, written)
        }
    })
}

/// The function that `lhs := rhs` defines, `lhs` being `f(x, …)`.
fn function<'a>(lhs: &'a Expr, rhs: &Expr, scope: &Scope) -> Result<(&'a Ident, Value), Error> {
    let Expr::Call { func, args } = lhs else {
        return Err(Error::Unsupported("linke Seite der Definition"));
    };
    let Expr::Id { name, .. } = func.as_ref() else {
        return Err(Error::Unsupported("linke Seite der Definition"));
    };
    let params: Option<Vec<Ident>> = args
        .iter()
        .map(|a| if let Expr::Id { name, .. } = a { Some(name.clone()) } else { None })
        .collect();
    let params = params.ok_or(Error::Unsupported("Funktionsparameter"))?;
    let f = UserFn::new(name.clone(), params, rhs.clone(), scope);
    Ok((name, Value::Func(Func::User(Arc::new(f)))))
}

fn define(lhs: &Expr, rhs: &Expr, scope: &mut Scope) -> Result<Value, Error> {
    if let Some(target) = target(lhs) {
        let done = assign_into(target, rhs, scope);
        if done.is_err() {
            scope.remove(target.0);
        }
        return done;
    }
    let (name, value) = match lhs {
        Expr::Id { name, .. } => (name, eval(rhs, scope, 0)),
        Expr::Call { .. } => {
            let (name, f) = function(lhs, rhs, scope)?;
            (name, Ok(f))
        }
        Expr::Placeholder => return Err(Error::Placeholder),
        _ => return Err(Error::Unsupported("linke Seite der Definition")),
    };
    // A failed definition must not leave an older value behind.
    match &value {
        Ok(v) => scope.insert(name.clone(), v.clone()),
        Err(_) => scope.remove(name),
    };
    value.map(Value::listed)
}

fn has_symbolic(e: &Expr) -> bool {
    match e {
        Expr::SymEval { .. } => true,
        Expr::Real(_) | Expr::Str(_) | Expr::Id { .. } | Expr::Placeholder | Expr::Raw(_) => false,
        Expr::Matrix { items, .. } => items.iter().any(has_symbolic),
        Expr::Parens(a) => has_symbolic(a),
        Expr::Eval { expr, .. } => has_symbolic(expr),
        Expr::Apply { args, .. } | Expr::Sequence(args) | Expr::Stack(args) => {
            args.iter().any(has_symbolic)
        }
        Expr::Call { func, args } => has_symbolic(func) || args.iter().any(has_symbolic),
        Expr::Define { lhs, rhs, .. } => has_symbolic(lhs) || has_symbolic(rhs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cx;
    use hypatia_model::{Frame, Math, MathResult, Op, Region};

    fn sheet(exprs: Vec<Expr>) -> Worksheet {
        let regions = exprs
            .into_iter()
            .enumerate()
            .map(|(i, expr)| Region {
                id: i as u32,
                frame: Frame { top: i as f64 * 20.0, ..Frame::default() },
                content: Content::Math(Math {
                    expr,
                    result: MathResult::default(),
                    format: None,
                    kept: None,
                }),
            })
            .collect();
        Worksheet { regions, ..Worksheet::default() }
    }
    fn run_all(exprs: Vec<Expr>) -> Vec<Result<Option<Value>, Error>> {
        evaluate(&sheet(exprs)).unwrap().into_iter().map(|o| o.value).collect()
    }
    fn id(s: &str) -> Expr {
        Expr::id(s)
    }
    fn n(s: &str) -> Expr {
        Expr::real(s)
    }
    fn op(o: Op, a: Expr, b: Expr) -> Expr {
        Expr::apply(o, [a, b])
    }
    fn real(v: f64) -> Result<Option<Value>, Error> {
        Ok(Some(Value::Real(v)))
    }

    #[test]
    fn a_plot_knows_which_names_are_range_variables() {
        let range = |to: &str| op(Op::Range, n("0"), n(to));
        let column = Expr::Matrix { rows: 3, cols: 1, items: vec![n("4"), n("5"), n("6")] };
        let go = |last: Expr| {
            let mut ws = sheet(vec![
                Expr::define(id("r"), range("2")),
                Expr::define(id("q"), range("2")),
                last,
                n("1"),
            ]);
            let p = hypatia_model::Plot::of(id("r"), id("q"));
            ws.regions[3].content = Content::Plot(Box::new(p));
            let out = evaluate(&ws).unwrap().pop().unwrap();
            out.plot.unwrap().traces[0].clone().map(|d| d.y)
        };
        assert_eq!(go(n("7")), Err(Error::TooManyRanges));
        assert_eq!(go(Expr::define(id("q"), n("7"))), Ok(vec![7.0; 3]));
        // A vector is no range variable, also under a name that was one.
        assert_eq!(go(Expr::define(id("q"), column)), Err(Error::NotANumber));
    }

    #[test]
    fn definitions_are_used_below_and_can_be_redefined() {
        let r = run_all(vec![
            Expr::eval(id("a")),
            Expr::define(id("a"), n("2")),
            Expr::eval(op(Op::Pow, id("a"), n("3"))),
            Expr::define(id("a"), op(Op::Plus, id("a"), n("1"))),
            Expr::eval(id("a")),
        ]);
        assert_eq!(r[0], Err(Error::Undefined(Ident::new("a"))));
        assert_eq!(r[2], real(8.0));
        assert_eq!(r[4], real(3.0));
    }

    /// Recorded: recordings, set 36.
    #[test]
    fn global_definitions_come_first_and_win() {
        let global = |lhs: Expr, rhs: Expr| Expr::Define {
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
            global: true,
        };
        let r = run_all(vec![
            Expr::eval(id("g")),
            global(id("g"), n("7")),
            Expr::define(id("g"), n("3")),
            Expr::eval(id("g")),
            global(id("h"), op(Op::Mult, id("g"), n("2"))),
            Expr::eval(id("h")),
            global(Expr::call(id("f"), [id("x")]), op(Op::Plus, id("x"), n("1"))),
            Expr::eval(Expr::call(id("f"), [n("2")])),
            // Among themselves they go by their order.
            global(id("j"), op(Op::Mult, n("2"), id("k"))),
            global(id("k"), n("5")),
            Expr::eval(id("j")),
        ]);
        assert_eq!((&r[0], &r[3], &r[5], &r[7]), (&real(7.0), &real(7.0), &real(14.0), &real(3.0)));
        assert!(r[8].is_err() && r[10].is_err(), "{:?} {:?}", r[8], r[10]);
        // `:=` does not change them.
        assert_eq!(r[2], Err(Error::Global(Ident::new("g"))));
        // Of several for one name none holds.
        let r = run_all(vec![
            global(id("k"), n("1")),
            global(id("k"), n("2")),
            Expr::eval(id("k")),
            Expr::define(id("k"), n("3")),
            Expr::eval(id("k")),
        ]);
        let twice = Err(Error::GlobalTwice(Ident::new("k")));
        let none = Err(Error::Undefined(Ident::new("k")));
        assert_eq!(
            r,
            [twice.clone(), twice, none.clone(), Err(Error::Global(Ident::new("k"))), none]
        );
    }

    /// Recorded: recordings, set 36.
    #[test]
    fn inline_division_and_norm_have_the_usual_values() {
        let column = |v: [&str; 2]| Expr::Matrix { rows: 2, cols: 1, items: v.map(n).to_vec() };
        let square = Expr::Matrix { rows: 2, cols: 2, items: ["1", "3", "2", "4"].map(n).to_vec() };
        let norm = |e: Expr| Expr::apply(Op::Norm, [e]);
        let over = |a: &str, b: &str| op(Op::InlineDiv, n(a), n(b));
        let r = run_all(
            [
                norm(square),
                norm(column(["3", "4"])),
                norm(Expr::apply(Op::Neg, [n("5")])),
                op(Op::Mult, over("12", "4"), n("2")),
                op(Op::Pow, n("2"), over("3", "4")),
                op(Op::Div, n("12"), over("4", "3")),
            ]
            .map(Expr::eval)
            .to_vec(),
        );
        assert_eq!(r[..4], [real(-2.0), real(5.0), real(5.0), real(6.0)]);
        let value = |r: &Result<Option<Value>, Error>| match r {
            Ok(Some(Value::Real(v))) => *v,
            r => panic!("{r:?}"),
        };
        assert!((value(&r[4]) - 1.681792831).abs() < 1e-9 && (value(&r[5]) - 9.0).abs() < 1e-12);
    }

    #[test]
    fn ranges_are_columns() {
        let step = Expr::Sequence(vec![n("1"), n("3")]);
        let r = run_all(vec![
            Expr::define(id("i"), op(Op::Range, n("0"), n("3"))),
            Expr::eval(id("i")),
            Expr::eval(op(Op::Range, step, n("8"))),
            Expr::eval(op(Op::Range, n("2"), n("0"))),
        ]);
        let col =
            |v: &[f64]| Ok(Some(Value::Matrix(crate::matrix::Matrix::new(v.len(), 1, v.to_vec()))));
        assert_eq!(r[1], col(&[0.0, 1.0, 2.0, 3.0]));
        assert_eq!(r[2], col(&[1.0, 3.0, 5.0, 7.0]));
        assert_eq!(r[3], col(&[2.0, 1.0, 0.0]));
    }

    fn col(v: &[f64]) -> Result<Option<Value>, Error> {
        Ok(Some(Value::Matrix(crate::matrix::Matrix::new(v.len(), 1, v.to_vec()))))
    }
    fn range(name: &str, from: &str, to: &str) -> Expr {
        Expr::define(id(name), op(Op::Range, n(from), n(to)))
    }
    fn index(v: &str, args: Vec<Expr>) -> Expr {
        Expr::call(Expr::apply(Op::Index, [id(v)]), args)
    }

    // Recorded from Mathcad (range-formula*-num.txt).
    #[test]
    fn a_formula_is_worked_out_for_every_value_of_its_ranges() {
        let r = run_all(vec![
            range("i", "0", "1"),
            range("j", "0", "2"),
            Expr::eval(op(Op::Mult, id("i"), id("i"))),
            // The name that comes first is the outer loop.
            Expr::eval(op(Op::Plus, id("i"), op(Op::Mult, n("10"), id("j")))),
            Expr::eval(op(Op::Plus, id("j"), op(Op::Mult, n("10"), id("i")))),
            // One bad value and there is no result at all.
            Expr::eval(op(Op::Div, n("1"), id("i"))),
            // Another name for a range is one, a formula of it is not.
            Expr::define(id("z"), id("i")),
            Expr::eval(op(Op::Plus, id("i"), op(Op::Mult, n("10"), id("z")))),
            Expr::define(id("y"), op(Op::Mult, n("2"), id("i"))),
            Expr::eval(id("y")),
            // No range written out, no range as a vector.
            Expr::eval(op(Op::Mult, Expr::Parens(Box::new(op(Op::Range, n("0"), n("2")))), n("2"))),
            Expr::eval(Expr::call(id("length"), [id("i")])),
        ]);
        assert_eq!(r[2], col(&[0.0, 1.0]));
        assert_eq!(r[3], col(&[0.0, 10.0, 20.0, 1.0, 11.0, 21.0]));
        assert_eq!(r[4], col(&[0.0, 10.0, 1.0, 11.0, 2.0, 12.0]));
        assert_eq!(r[5], Err(Error::DivisionByZero));
        assert_eq!(r[7], col(&[0.0, 10.0, 1.0, 11.0]));
        assert!(r[8].is_err() && r[10].is_err() && r[11].is_err());
        assert_eq!(r[9], Err(Error::Undefined(Ident::new("y"))));
    }

    // Recorded from Mathcad (range-index*-num.txt, range-assign*-num.txt).
    #[test]
    fn a_range_as_index_fills_a_vector_entry_by_entry() {
        let next = op(Op::Plus, id("i"), n("1"));
        let r = run_all(vec![
            range("i", "0", "2"),
            Expr::define(index("v", vec![id("i")]), op(Op::Mult, id("i"), id("i"))),
            Expr::eval(id("v")),
            Expr::eval(index("v", vec![id("i")])),
            Expr::define(index("w", vec![n("0")]), n("1")),
            Expr::define(index("w", vec![next]), op(Op::Plus, index("w", vec![id("i")]), n("2"))),
            Expr::eval(id("w")),
            range("j", "0", "1"),
            Expr::define(
                index("A", vec![id("i"), id("j")]),
                op(Op::Plus, id("i"), op(Op::Mult, n("10"), id("j"))),
            ),
            Expr::eval(id("A")),
        ]);
        assert_eq!(r[2], col(&[0.0, 1.0, 4.0]));
        assert_eq!(r[3], col(&[0.0, 1.0, 4.0]));
        assert_eq!(r[6], col(&[1.0, 3.0, 5.0, 7.0]));
        let a = crate::matrix::Matrix::new(3, 2, vec![0.0, 1.0, 2.0, 10.0, 11.0, 12.0]);
        assert_eq!(r[9], Ok(Some(Value::Matrix(a))));
    }

    // Recorded from Mathcad (range-index3-num.txt, matrix-row*-num.txt).
    #[test]
    fn matrices_for_every_value_are_nested_and_rows_are_taken_and_set() {
        let v = Expr::Matrix { rows: 2, cols: 1, items: vec![n("5"), n("7")] };
        let a = Expr::Matrix { rows: 2, cols: 2, items: vec![n("1"), n("3"), n("2"), n("4")] };
        let row = |k: Expr| op(Op::Row, id("A"), k);
        let r = run_all(vec![
            range("i", "0", "1"),
            Expr::define(id("v"), v),
            Expr::eval(op(Op::Mult, id("v"), id("i"))),
            Expr::define(id("A"), a),
            Expr::eval(row(n("1"))),
            Expr::define(op(Op::Column, id("A"), n("2")), id("v")),
            Expr::define(row(n("0")), n("9")),
            Expr::eval(id("A")),
            Expr::eval(row(n("5"))),
        ]);
        let Ok(Some(Value::Nested(m))) = &r[2] else { panic!("{:?}", r[2]) };
        assert_eq!((m.rows, m.cols, m.items.len()), (2, 1, 2));
        let whole = |rows, cols, d: &[f64]| {
            Ok(Some(Value::Matrix(crate::matrix::Matrix::new(rows, cols, d.to_vec()))))
        };
        assert_eq!(r[4], whole(1, 2, &[3.0, 4.0]));
        // One number for a row sets its first entry.
        assert_eq!(r[7], whole(2, 3, &[9.0, 3.0, 2.0, 4.0, 5.0, 7.0]));
        assert!(r[8].is_err());
    }

    #[test]
    fn a_sum_over_a_range_variable_takes_its_values() {
        let sum = |upper: Expr| {
            Expr::eval(Expr::apply(Op::Summation, [id("i"), upper, op(Op::Mult, id("i"), n("2"))]))
        };
        let r = run_all(vec![range("i", "1", "3"), sum(Expr::Placeholder)]);
        assert_eq!(r[1], real(12.0));
    }

    #[test]
    fn subscripted_names_are_different_variables() {
        let x1 = Expr::Id { name: Ident::with_sub("x", "1"), label: None, contextual: false };
        let r =
            run_all(vec![Expr::define(x1.clone(), n("5")), Expr::eval(x1), Expr::eval(id("x"))]);
        assert_eq!(r[1], real(5.0));
        assert_eq!(r[2], Err(Error::Undefined(Ident::new("x"))));
    }

    /// A long one would need gigabytes, and nobody could open the file with it.
    #[test]
    fn a_column_before_the_arrow_has_an_end() {
        struct Echo;
        impl Symbolic for Echo {
            fn symbolic(&mut self, e: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
                Ok(e.clone())
            }
        }
        let rows = |last: &str| {
            let range = op(Op::Range, n("1"), n(last));
            let sum = op(Op::Plus, id("x"), n("1"));
            let arrow = Expr::SymEval { expr: Box::new(sum), command: None, result: None };
            let ws = sheet(vec![Expr::define(id("x"), range), arrow]);
            match evaluate_with(&ws, Some(&mut Echo)).unwrap().remove(1) {
                Outcome { filled: Some(Expr::SymEval { result: Some(r), .. }), .. } => match *r {
                    Expr::Matrix { rows, .. } => Ok(rows),
                    other => panic!("{other}"),
                },
                other => Err(other.value.unwrap_err().to_string()),
            }
        };
        assert_eq!(rows("50"), Ok(50));
        assert!(rows("362880").unwrap_err().starts_with("Zu viele Werte vor →: 362880"));
    }

    /// Recorded in `functions-sym2.txt` and `functions-undefined.txt`.
    #[test]
    fn a_function_of_an_undefined_name_is_known_before_the_arrow_only() {
        struct Echo;
        impl Symbolic for Echo {
            fn symbolic(&mut self, e: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
                Ok(e.clone())
            }
        }
        let call = |f: &str, x: &str| Expr::call(id(f), [id(x)]);
        let arrow = |e: Expr| Expr::SymEval { expr: Box::new(e), command: None, result: None };
        let ws = sheet(vec![
            Expr::define(call("f", "x"), op(Op::Plus, id("x"), id("a"))),
            Expr::eval(call("f", "b")),
            arrow(call("f", "b")),
            // Through another function, too.
            Expr::define(call("g", "x"), op(Op::Mult, n("2"), call("f", "x"))),
            arrow(call("g", "b")),
            Expr::call(id("clear"), [id("f")]),
            arrow(call("f", "b")),
            Expr::define(id("g"), n("5")),
            arrow(id("g")),
        ]);
        let out = evaluate_with(&ws, Some(&mut Echo)).unwrap();
        let shown = |i: usize| match &out[i].filled {
            Some(Expr::SymEval { result: Some(r), .. }) => r.to_string(),
            other => panic!("{other:?}"),
        };
        assert_eq!(out[0].value, Err(Error::Undefined(Ident::new("a"))));
        assert_eq!(out[1].value, Err(Error::Undefined(Ident::new("f"))));
        assert_eq!(shown(2), "b + a");
        assert_eq!(shown(4), "2*(b + a)");
        assert_eq!(shown(6), "f(b)");
        assert_eq!(shown(8), "5");
    }

    /// Recorded in `solutions-column-num.scene`.
    #[test]
    fn a_name_for_several_solutions_is_a_column() {
        struct Two;
        impl Symbolic for Two {
            fn symbolic(&mut self, _: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
                Ok(Expr::Sequence(vec![n("3"), n("2")]))
            }
        }
        let solve = Expr::SymEval {
            expr: Box::new(id("x")),
            command: Some(Box::new(Expr::Sequence(vec![id("solve"), id("x")]))),
            result: None,
        };
        let at = |i: &str| Expr::eval(Expr::call(Expr::apply(Op::Index, [id("c")]), [n(i)]));
        let ws = sheet(vec![
            Expr::define(id("c"), solve),
            Expr::eval(id("c")),
            at("0"),
            at("1"),
            Expr::eval(Expr::call(id("max"), [id("c")])),
        ]);
        let out = evaluate_with(&ws, Some(&mut Two)).unwrap();
        let Ok(Some(Value::Matrix(c))) = &out[1].value else { panic!("{:?}", out[1].value) };
        assert_eq!((c.rows, c.cols), (2, 1));
        assert_eq!((&out[2].value, &out[3].value), (&real(3.0), &real(2.0)));
        assert_eq!(out[4].value, real(3.0));
    }

    /// Knows the answer to everything but `slow`.
    struct Partly {
        missing: bool,
    }
    impl Symbolic for Partly {
        fn symbolic(&mut self, e: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
            self.missing |= e.to_string().contains("slow");
            if self.missing { Err("not yet".into()) } else { Ok(e.clone()) }
        }
        fn missing(&mut self) -> bool {
            std::mem::take(&mut self.missing)
        }
    }

    #[test]
    fn what_needs_a_missing_answer_waits_and_nothing_else() {
        use Waiting::{Answer, Name};
        let arrow = |e: Expr| Expr::SymEval { expr: Box::new(e), command: None, result: None };
        let call = |f: &str, x: &str| Expr::call(id(f), [id(x)]);
        let plus = |a: &str, b: &str| op(Op::Plus, id(a), id(b));
        let mut plot = Plot::empty();
        plot.set_slot(hypatia_model::PlotSlot::Y(0), id("b"));
        let mut ws = sheet(vec![
            Expr::define(id("a"), n("1")),
            Expr::define(id("a"), arrow(id("slow"))),
            Expr::define(id("b"), plus("a", "a")),
            Expr::eval(id("b")),
            arrow(plus("b", "x")),
            // The argument of a function is another `a`.
            Expr::define(call("f", "a"), op(Op::Mult, n("2"), id("a"))),
            Expr::eval(Expr::call(id("f"), [n("4")])),
            Expr::define(call("g", "x"), plus("a", "x")),
            Expr::eval(Expr::call(id("g"), [n("4")])),
            arrow(id("x")),
            // Known again below a new definition, or cleared.
            Expr::define(id("a"), n("5")),
            Expr::eval(id("a")),
            Expr::call(id("clear"), [id("b")]),
            Expr::eval(id("b")),
        ]);
        let frame = Frame { top: 45.0, ..Frame::default() };
        let content = Content::Plot(Box::new(plot));
        ws.regions.push(Region { id: 99, frame, content });
        let run = |ws: &Worksheet| evaluate_with(ws, Some(&mut Partly { missing: false })).unwrap();
        let out = run(&ws);
        let of = |i: u32| out.iter().find(|o| o.region == i).unwrap();
        for (i, want) in [(1, Answer), (2, Name), (3, Name), (4, Name), (7, Name), (8, Name)] {
            assert_eq!(of(i).waiting, Some(want), "{i}");
            assert_eq!((&of(i).value, &of(i).filled), (&Ok(None), &None), "{i}");
        }
        for i in [0, 5, 6, 9, 10, 11, 12, 13] {
            assert_eq!(of(i).waiting, None, "{i}");
        }
        assert_eq!((&of(6).value, &of(11).value), (&real(8.0), &real(5.0)));
        assert_eq!(of(13).value, Err(Error::Undefined(Ident::new("b"))));
        assert_eq!(of(99).waiting, Some(Name));
    }

    #[test]
    fn clear_and_failed_definitions_remove_the_name() {
        let r = run_all(vec![
            Expr::define(id("a"), n("2")),
            Expr::call(id("clear"), [id("a")]),
            Expr::eval(id("a")),
            Expr::define(id("b"), n("1")),
            Expr::define(id("b"), op(Op::Div, n("1"), n("0"))),
            Expr::eval(id("b")),
        ]);
        assert_eq!(r[2], Err(Error::Undefined(Ident::new("a"))));
        assert_eq!(r[4], Err(Error::DivisionByZero));
        assert_eq!(r[5], Err(Error::Undefined(Ident::new("b"))));
    }

    #[test]
    fn bare_statements_are_not_evaluated() {
        let r = run_all(vec![op(Op::Equal, id("μ"), id("?"))]);
        assert_eq!(r[0], Ok(None));
    }

    #[test]
    fn user_functions_and_runaway_recursion() {
        let f = Expr::call(id("f"), [id("x")]);
        let r = run_all(vec![
            Expr::define(f.clone(), op(Op::Mult, id("x"), id("x"))),
            Expr::eval(Expr::call(id("f"), [n("3")])),
            Expr::eval(Expr::call(id("f"), [n("3"), n("4")])),
            Expr::define(id("k"), n("1")),
            Expr::eval(Expr::call(id("k"), [n("3")])),
            Expr::define(Expr::call(id("g"), [id("x")]), Expr::call(id("g"), [id("x")])),
            Expr::eval(Expr::call(id("g"), [n("1")])),
        ]);
        assert_eq!(r[1], real(9.0));
        assert!(matches!(r[2], Err(Error::ArgCount { .. })));
        assert_eq!(r[4], Err(Error::NotAFunction(Ident::new("k"))));
        assert_eq!(r[6], Err(Error::TooDeep));
    }

    #[test]
    fn errors_instead_of_nan() {
        let r = run_all(vec![
            Expr::eval(Expr::apply(Op::Sqrt, [Expr::apply(Op::Neg, [n("1")])])),
            Expr::eval(Expr::call(id("ln"), [n("0")])),
            Expr::eval(op(Op::Pow, n("10"), n("400"))),
            Expr::eval(op(Op::Plus, n("1"), Expr::Placeholder)),
            Expr::eval(op(Op::Plus, n("1"), Expr::Str("a".into()))),
            Expr::eval(Expr::call(id("sin"), [])),
        ]);
        assert_eq!(r[0], Ok(Some(Value::Complex(Cx::new(0.0, 1.0)))));
        assert!(matches!(r[1], Err(Error::Domain { .. })));
        assert_eq!(r[2], Err(Error::Overflow));
        assert_eq!(r[3], Err(Error::Placeholder));
        assert_eq!(r[4], Err(Error::NotANumber));
        assert!(matches!(r[5], Err(Error::ArgCount { .. })));
    }

    #[test]
    fn percent_and_comparisons() {
        let r = run_all(vec![
            Expr::eval(Expr::apply(Op::Percent, [n("20")])),
            Expr::eval(op(Op::Minus, n("1"), Expr::apply(Op::Percent, [n("70")]))),
            Expr::eval(op(Op::Scale, n("3"), n("2"))),
            Expr::eval(op(Op::NthRoot, n("3"), n("-8"))),
            Expr::eval(op(Op::NthRoot, n("2"), n("-8"))),
            Expr::eval(op(Op::LessOrEqual, n("2"), n("2"))),
            Expr::eval(op(Op::NotEqual, n("2"), n("2"))),
        ]);
        assert_eq!(r[..4], [real(0.2), real(0.29999999999999993), real(6.0), real(-2.0)]);
        assert_eq!(r[4], Ok(Some(Value::Complex(Cx::new(0.0, 8f64.sqrt())))));
        assert_eq!(r[5..], [real(1.0), real(0.0)]);
    }

    fn im(v: &str) -> Expr {
        Expr::real(format!("{v}i"))
    }

    fn cx(re: f64, im: f64) -> Result<Option<Value>, Error> {
        Ok(Some(Value::Complex(Cx::new(re, im))))
    }

    fn close(r: &Result<Option<Value>, Error>, want: f64) {
        let Ok(Some(Value::Real(v))) = r else { panic!("{r:?}") };
        assert!((v - want).abs() <= 1e-12 * want.abs().max(1.0), "{v} vs {want}");
    }

    /// Values Mathcad stored (recordings, set 8): sums term by term, the rest to about 13 digits.
    #[test]
    fn calculus_templates() {
        let sum = |from: Expr, up: &str, body: Expr| {
            Expr::eval(Expr::apply(Op::Summation, [from, n(up), body]))
        };
        let k1 = op(Op::Equal, id("k"), n("1"));
        let int = |lo: &str, hi: &str, body: Expr| {
            Expr::eval(Expr::apply(Op::Integral, [n(lo), n(hi), body, id("x")]))
        };
        let der = |order: Expr, body: Expr| {
            Expr::eval(Expr::apply(Op::Derivative, [id("x"), order, body]))
        };
        let r = run_all(vec![
            sum(k1.clone(), "5", id("k")),
            sum(op(Op::Equal, id("k"), n("2")), "0", id("k")),
            sum(k1.clone(), "2.5", id("k")),
            sum(k1.clone(), "4", op(Op::Div, n("1"), id("k"))),
            sum(id("k"), "3", id("k")),
            Expr::eval(Expr::apply(Op::Product, [k1.clone(), n("10"), id("k")])),
            int("1", "2", op(Op::Pow, id("x"), n("3"))),
            int("2", "1", id("x")),
            int("0", "1", Expr::call(id("exp"), [id("x")])),
            Expr::define(id("x"), n("2")),
            der(Expr::Placeholder, op(Op::Pow, id("x"), n("3"))),
            der(n("2"), op(Op::Pow, id("x"), n("3"))),
            der(n("3"), op(Op::Pow, id("x"), n("5"))),
            der(Expr::Placeholder, Expr::call(id("ln"), [id("x")])),
            Expr::define(id("x"), n("0")),
            der(Expr::Placeholder, op(Op::Div, n("1"), id("x"))),
            der(Expr::Placeholder, Expr::apply(Op::Abs, [id("x")])),
        ]);
        assert_eq!(
            r[..6],
            [
                real(15.0),
                real(3.0),
                real(3.0),
                real(2.083333333333333),
                Err(Error::Placeholder),
                real(3628800.0)
            ]
        );
        close(&r[6], 3.75);
        close(&r[7], -1.5);
        close(&r[8], std::f64::consts::E - 1.0);
        close(&r[10], 12.0);
        close(&r[11], 12.0);
        close(&r[12], 240.0);
        close(&r[13], 0.5);
        assert!(r[15].is_err(), "{:?}", r[15]);
        close(&r[16], 0.0);
        // Not defined: an error, as in Mathcad.
        let r = run_all(vec![der(Expr::Placeholder, id("x"))]);
        assert!(matches!(r[0], Err(Error::Undefined(_))));
    }

    /// Values Mathcad stored (recordings, set 5).
    #[test]
    fn complex_numbers() {
        let z = op(Op::Plus, n("3"), im("4"));
        let r = run_all(vec![
            Expr::define(id("z"), z.clone()),
            Expr::eval(id("z")),
            Expr::eval(op(Op::Pow, Expr::Parens(Box::new(op(Op::Plus, n("1"), im("2")))), n("2"))),
            Expr::eval(Expr::call(id("ln"), [Expr::apply(Op::Neg, [n("2")])])),
            Expr::eval(op(Op::Plus, n("5"), im("0"))),
            Expr::eval(Expr::apply(Op::Sqrt, [Expr::apply(Op::Neg, [n("4")])])),
            Expr::eval(op(
                Op::Pow,
                Expr::Parens(Box::new(Expr::apply(Op::Neg, [n("4")]))),
                n("0.5"),
            )),
            Expr::eval(op(Op::Div, n("1"), im("0"))),
            Expr::eval(Expr::call(id("Re"), [z.clone()])),
            Expr::eval(Expr::apply(Op::Abs, [z])),
            Expr::eval(op(Op::Equal, im("2"), im("2"))),
        ]);
        assert_eq!(r[1], cx(3.0, 4.0));
        assert_eq!(r[2], cx(-3.0, 4.0));
        assert_eq!(r[3], cx(2f64.ln(), std::f64::consts::PI));
        assert_eq!(r[4], real(5.0));
        assert_eq!(r[5], cx(0.0, 2.0));
        assert_eq!(r[6], cx(0.0, -2.0));
        assert_eq!(r[7], Err(Error::DivisionByZero));
        assert_eq!(r[8], real(3.0));
        assert_eq!(r[9], real(5.0));
        assert_eq!(r[10], real(1.0));
    }
}
