//! Symbolic evaluation with FriCAS, run as a separate process.
//!
//! Expressions go in as FriCAS input, with every name replaced by `v1`, `v2`, … and every
//! decimal written as an exact fraction; answers come back in FriCAS's `InputForm` and are
//! parsed into expressions again. A decimal anywhere in the input makes the answer a decimal
//! with 20 significant digits, as Mathcad does.

mod angles;
mod assume;
mod background;
mod calculus;
mod complex;
mod ends;
mod factor;
mod field;
mod frac;
mod inequality;
mod input;
mod known;
mod logs;
mod output;
mod pairs;
mod plain;
mod poles;
mod poly;
mod powers;
mod process;
mod quotient;
mod radicals;
mod rooted;
mod roots;
mod rows;
mod series;
mod simplest;
mod spans;
mod system;
mod transcend;
mod transform;
mod waves;

pub use background::{Background, Stop, shut_down};
use hypatia_eval::Entry;
use hypatia_model::{Expr, Ident, Op};
pub use input::Names;
use process::Process;
pub use process::{missing, version};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;
pub use transform::Kind;

/// Digits of decimal answers, as in Mathcad.
const DIGITS: u32 = 20;
const TIMEOUT: Duration = Duration::from_secs(10);

/// What `→` was asked to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Task {
    Simplify,
    /// The word `simplify` over the arrow (as against no word): after a derivative or integral it
    /// also factors a polynomial, as Mathcad does.
    SimplifyWord,
    Solve(Option<Ident>),
    /// `solve, x, y`: the equations of a column, one row of values per solution.
    SolveAll(Vec<Ident>),
    /// `substitute, x = a, y = b`: all put in at once, then `simplify`.
    Substitute(Vec<(Expr, Expr)>),
    Float(Option<u32>),
    Expand,
    Factor,
    /// `collect, x`: the powers of `x` gathered.
    Collect(Ident),
    /// `collect, sin(x)` or `coeffs, sin(x)` (`true`).
    Function(Box<Expr>, bool),
    /// `collect, x, y`: by several names or functions.
    Several(Vec<Expr>),
    /// `coeffs, x`: the coefficients of the polynomial in `x`, constant one first.
    Coeffs(Ident),
    /// `series, x = 1, 4`: Taylor or Laurent series at a point (default 0), with the number of
    /// orders (default 6).
    Series(Ident, Option<Expr>, Option<u32>),
    /// `parfrac, x`: partial fractions.
    Parfrac(Ident),
    /// `laplace, t` and the like: from the one letter to the other.
    Transform(Kind, Ident, Ident),
    /// `assume, x > 0`: behind `solve` other solutions are dropped, else roots, absolute values and the
    /// like get simpler (see `assume.rs`).
    Assume(Vec<(Ident, Op, Expr)>),
    /// Keyword lines one above the other: each works on the result of the one before.
    Then(Vec<Task>),
}

impl Task {
    /// The keywords above the arrow; `None` or an empty placeholder means simplify.
    pub fn from_command(command: Option<&Expr>) -> Result<Self, String> {
        if let Some(Expr::Stack(lines)) = command {
            let tasks = lines.iter().map(|l| Task::from_command(Some(l))).collect::<Result<_, _>>();
            return tasks.map(Task::Then);
        }
        let words: Vec<&Expr> = match command {
            None | Some(Expr::Placeholder) => return Ok(Task::Simplify),
            Some(Expr::Sequence(items)) => items.iter().collect(),
            Some(e) => vec![e],
        };
        let name = |e: &Expr| match e {
            Expr::Id { name, .. } if name.sub.is_none() => Some(name.base.clone()),
            _ => None,
        };
        let Some(word) = words.first().and_then(|e| name(e)) else {
            return Err("Über dem Pfeil fehlt ein Schlüsselwort.".into());
        };
        let rest = &words[1..];
        Ok(match word.as_str() {
            "solve" => match rest {
                [] => Task::Solve(None),
                [Expr::Id { name, .. }] => Task::Solve(Some(name.clone())),
                many if many.iter().all(|e| matches!(e, Expr::Id { .. })) => Task::SolveAll(
                    many.iter()
                        .filter_map(|e| match e {
                            Expr::Id { name, .. } => Some(name.clone()),
                            _ => None,
                        })
                        .collect(),
                ),
                _ => return Err("solve: nach welcher Variablen?".into()),
            },
            "float" => match rest {
                [] => Task::Float(None),
                [Expr::Real(n)] => Task::Float(n.parse().ok()),
                _ => return Err("float: Anzahl der Stellen erwartet.".into()),
            },
            // Alone it puts nothing in.
            "substitute" if rest.is_empty() => Task::SimplifyWord,
            "substitute" => {
                let pairs = rest.iter().map(|e| match e {
                    Expr::Apply { op: Op::Equal, args } => match args.as_slice() {
                        [a, b] => Some((a.clone(), b.clone())),
                        _ => None,
                    },
                    _ => None,
                });
                match pairs.collect::<Option<Vec<_>>>() {
                    Some(p) if !p.is_empty() => Task::Substitute(p),
                    _ => {
                        return Err("substitute: x = 3 mit fettem = (Strg++)".into());
                    }
                }
            }
            "clear" => {
                return Err("clear: nur nach explicit, expand, factor.".into());
            }
            "simplify" => Task::SimplifyWord,
            "expand" => Task::Expand,
            "factor" => Task::Factor,
            "collect" | "coeffs" => match rest {
                [Expr::Id { name, .. }] if word == "collect" => Task::Collect(name.clone()),
                [Expr::Id { name, .. }] => Task::Coeffs(name.clone()),
                [e @ (Expr::Call { .. } | Expr::Apply { op: Op::Pow, .. })] => {
                    Task::Function(Box::new((*e).clone()), word == "coeffs")
                }
                [_, _, ..]
                    if word == "collect"
                        && rest.iter().all(|e| {
                            matches!(e, Expr::Id { .. } | Expr::Call { .. })
                                || field::is(e, Op::Pow)
                        }) =>
                {
                    Task::Several(rest.iter().map(|e| (*e).clone()).collect())
                }
                _ => return Err(format!("{word}: nach welcher Variablen?")),
            },
            "series" => {
                let (first, n) = match rest {
                    [e] => (e, None),
                    [e, Expr::Real(n)] => (e, n.parse().ok()),
                    _ => return Err("series: nach welcher Variablen?".into()),
                };
                match first {
                    Expr::Id { name, .. } => Task::Series(name.clone(), None, n),
                    Expr::Apply { op: Op::Equal, args } => match args.as_slice() {
                        [Expr::Id { name, .. }, at] => {
                            Task::Series(name.clone(), Some(at.clone()), n)
                        }
                        _ => {
                            return Err("series: x = 1 mit fettem = (Strg++)".into());
                        }
                    },
                    _ => return Err("series: nach welcher Variablen?".into()),
                }
            }
            "parfrac" => match rest {
                [Expr::Id { name, .. }] => Task::Parfrac(name.clone()),
                _ => return Err("parfrac: nach welcher Variablen?".into()),
            },
            word if Kind::from_word(word).is_some() => {
                let kind = Kind::from_word(word).unwrap_or(Kind::Laplace);
                let (from, to) = kind.letters();
                match rest {
                    [] => Task::Transform(kind, Ident::new(from), Ident::new(to)),
                    [Expr::Id { name, .. }] => Task::Transform(kind, name.clone(), Ident::new(to)),
                    [Expr::Id { name, .. }, Expr::Id { name: to, .. }] => {
                        Task::Transform(kind, name.clone(), to.clone())
                    }
                    _ => return Err(format!("{word}: nach welcher Variablen?")),
                }
            }
            "assume" => {
                let mut conds = Vec::new();
                for e in rest {
                    // As recorded: a number is no condition.
                    if matches!(e, Expr::Real(_)) {
                        return Err("assume: x > 0 erwartet.".into());
                    }
                    let Expr::Apply { op, args } = e else { continue };
                    let turned = match op {
                        Op::Less => Op::Greater,
                        Op::LessOrEqual => Op::GreaterOrEqual,
                        Op::Greater => Op::Less,
                        Op::GreaterOrEqual => Op::LessOrEqual,
                        Op::Equal => Op::Equal,
                        _ => continue,
                    };
                    match args.as_slice() {
                        // `|q| < 1`
                        [Expr::Apply { op: Op::Abs, args: inside }, limit]
                            if matches!(op, Op::Less | Op::LessOrEqual)
                                && let [Expr::Id { name, .. }] = inside.as_slice() =>
                        {
                            let other =
                                if *op == Op::Less { Op::Greater } else { Op::GreaterOrEqual };
                            let minus = Expr::apply(Op::Neg, [limit.clone()]);
                            conds.push((name.clone(), *op, limit.clone()));
                            conds.push((name.clone(), other, minus));
                        }
                        [Expr::Id { name, .. }, limit] => {
                            conds.push((name.clone(), *op, limit.clone()));
                        }
                        [limit, Expr::Id { name, .. }] => {
                            conds.push((name.clone(), turned, limit.clone()));
                        }
                        // `2 > 1`, once a name with a value is put in, says nothing about others.
                        [a, b] if !simplest::has_name(a) && !simplest::has_name(b) => {}
                        _ => {
                            return Err("assume: x muss allein stehen, wie x > 0.".into());
                        }
                    }
                }
                Task::Assume(conds)
            }
            other => return Err(format!("Schlüsselwort „{other}“ gibt es noch nicht.")),
        })
    }
}

/// The FriCAS connection, started on first use and restarted after a timeout.
#[derive(Default)]
pub struct Fricas {
    process: Option<Process>,
    cache: HashMap<String, Result<Expr, String>>,
    /// A decimal was in the formula, though perhaps not in the part being worked out.
    decimals: bool,
    /// `expand` only multiplies out: `sin(2·x)` stays, for `collect` and the like.
    whole_angles: bool,
    /// How `sin(x) + cos(x)` is shown.
    sines: waves::Sines,
    /// When to give up the calculation that is running, told by another thread.
    stop: Stop,
    /// FriCAS is not there or ended in the middle of a calculation: with this message. Kept here, as many
    /// ways to a result take an error as "not this way", and the integral would just stay.
    broken: Option<String>,
    /// Another program instead of FriCAS, for tests.
    program: Option<std::path::PathBuf>,
}

/// So many answers are kept. (The window keeps those of its sheet itself.)
const MOST_ANSWERS: usize = 5000;

/// Functions the engine works with, by number of arguments. All others stay in the result as they are.
fn worked_with(name: &str, args: usize) -> bool {
    match args {
        1 => matches!(
            name,
            "sin"
                | "cos"
                | "tan"
                | "asin"
                | "acos"
                | "atan"
                | "sinh"
                | "cosh"
                | "tanh"
                | "exp"
                | "sqrt"
                | "abs"
                | "ln"
                | "log"
                | "LambertW"
                | "asinh"
                | "acosh"
        ),
        2 => matches!(name, "log" | "combin" | "permut"),
        _ => false,
    }
}

impl Fricas {
    pub fn new() -> Self {
        Self::default()
    }

    /// Gives up, with an error, when `stop` says so. Not to be used any more afterwards: what it
    /// found out while being stopped may be wrong.
    pub fn stopped_by(stop: Stop) -> Self {
        Self { stop, ..Self::default() }
    }

    fn keep(&mut self, key: String, answer: Result<Expr, String>) {
        if self.cache.len() >= MOST_ANSWERS {
            self.cache.clear();
        }
        self.cache.insert(key, answer);
    }

    /// Evaluate `expr` symbolically. Values of defined variables must already be in it.
    pub fn evaluate(&mut self, expr: &Expr, task: &Task) -> Result<Expr, String> {
        let key =
            format!("{}{}{:?}{task:?}|{expr:?}", self.decimals, self.whole_angles, self.sines);
        if let Some(r) = self.cache.get(&key) {
            return r.clone();
        }
        if let (Task::Transform(kind, from, to), false) =
            (task, matches!(expr, Expr::Matrix { .. }))
        {
            let r = self.transform(expr, *kind, from, to);
            if !matches!(&r, Err(e) if e.contains("Zeit")) {
                self.keep(key, r.clone());
            }
            return r;
        }
        // `2.5·sin(3·x)`, `0.5·(x + 1)·(y + 1)`
        if matches!(task, Task::Expand)
            && input::has_decimal(expr)
            && !self.whole_angles
            && let Some(e) = rows::with_fractions(expr).as_ref().and_then(angles::expanded)
            && let Some(e) = self.sum_floated(&e, DIGITS, true)
        {
            self.keep(key, Ok(e.clone()));
            return Ok(e);
        }
        if matches!(task, Task::Expand)
            && !self.decimals
            && !self.whole_angles
            && let Some(e) = angles::expanded(expr)
        {
            self.keep(key, Ok(e.clone()));
            return Ok(e);
        }
        if matches!(task, Task::SimplifyWord)
            && has_unknown_call(expr)
            && waves::only_cot(expr)
            && !input::has_template(expr)
            && let Ok(Some(e)) = self.simplest(expr)
        {
            self.keep(key, Ok(e.clone()));
            return Ok(e);
        }
        if !matches!(task, Task::Then(_) | Task::Substitute(_) | Task::Assume(_))
            && has_unknown_call(expr)
        {
            let r = self.around_calls(expr, task);
            if !matches!(&r, Err(e) if e.contains("Zeit")) {
                self.keep(key, r.clone());
            }
            return r;
        }
        if let Task::Solve(Some(v)) = task
            && let Some(all) = self.repeated(expr, v)
        {
            self.keep(key, Ok(just(all.clone())));
            return Ok(just(all));
        }
        // `x² − 1.2·x + 0.36`: 0.6 twice.
        if let Task::Solve(Some(v)) = task
            && input::has_decimal(expr)
            && let Some(all) = self.repeated(&transcend::exact(expr), v)
        {
            let (mut all, others): (Vec<Expr>, Vec<Expr>) =
                all.into_iter().partition(|e| plain::with_number(e).is_some());
            all.extend(roots::by_factors(others));
            let mut names = Names::default();
            let all: Result<Vec<_>, _> =
                all.iter().map(|e| self.decimal(e, &mut names, DIGITS)).collect();
            self.keep(key, all.clone().map(just));
            return all.map(just);
        }
        if let Task::Solve(v) = task
            && !self.has_decimal(expr)
            && let Some(v) = v.clone().or_else(|| {
                let mut names = Names::default();
                names.translate(expr).ok()?;
                names.single_unknown()
            })
            && let Some(r) = self.logs_and_products(expr, &v)
        {
            if !matches!(&r, Err(e) if e.contains("Zeit")) {
                self.keep(key, r.clone());
            }
            return r;
        }
        let mut hidden = vec![];
        if matches!(task, Task::Simplify | Task::Expand) && !input::has_template(expr) {
            let other = assume::hide_what_stays(expr, matches!(task, Task::Expand), &mut hidden);
            if !hidden.is_empty() {
                return self.evaluate(&other, task).map(|r| plain::unhide(r, &hidden));
            }
        }
        let r = if matches!(
            task,
            Task::Float(_) | Task::Then(_) | Task::Substitute(_) | Task::SolveAll(_)
        ) || matches!(expr, Expr::Matrix { .. })
            || self.has_decimal(expr)
        {
            self.run(expr, task)
        } else if matches!(task, Task::Simplify)
            && !input::has_template(expr)
            && let Some(e) = rows::plain(expr, false).or_else(|| plain::tidy(expr))
        {
            Ok(e)
        } else {
            let word = matches!(task, Task::SimplifyWord)
                && self.sines != waves::Sines::Apart
                && waves::has_waves_in(expr);
            let other = if word { expr.clone() } else { plain::hide(expr, &mut hidden) };
            let r = self.run(&other, task);
            if hidden.is_empty() { r } else { r.map(|r| plain::unhide(r, &hidden)) }
        };
        // Timeouts may be passing trouble: do not remember them.
        if !matches!(&r, Err(e) if e.contains("Zeit")) {
            self.keep(key, r.clone());
        }
        r
    }

    /// Whether the answer is to have decimals.
    fn has_decimal(&self, e: &Expr) -> bool {
        self.decimals || input::has_decimal(e)
    }

    /// `qnorm(0.9, 0, 1)·s = 5`, `o(b) + 1`: a call the engine does not know is a letter to it, whose
    /// arguments are worked out by themselves.
    fn around_calls(&mut self, expr: &Expr, task: &Task) -> Result<Expr, String> {
        let before = self.decimals;
        self.decimals |= input::has_decimal(expr) || matches!(task, Task::Float(_));
        let mut calls = vec![];
        let inner = if matches!(task, Task::Expand) { &Task::Expand } else { &Task::Simplify };
        let r = self.letters_for_calls(expr, &mut calls, inner).and_then(|e| {
            // `d/dm f(m)` and `∫ f(m) dm` stay: a letter would be a constant there.
            if over_a_call(expr) {
                return Ok(expr.clone());
            }
            let vars: &[Ident] = match task {
                Task::Solve(Some(v)) => std::slice::from_ref(v),
                Task::SolveAll(all) => all,
                _ => &[],
            };
            if calls.iter().any(|(_, c)| vars.iter().any(|v| system::mentions(c, v))) {
                return Err(
                    "solve: Funktion lässt sich nicht umkehren.\nIn ihr steht die Unbekannte."
                        .into(),
                );
            }
            let ready = matches!(task, Task::Expand)
                && !(self.decimals || self.whole_angles)
                && angles::is_for(&e);
            let r = self.evaluate(&e, task)?;
            Ok(if matches!(task, Task::Expand) && !ready { in_order(r) } else { r })
        });
        self.decimals = before;
        r.map(|r| plain::unhide(r, &calls))
    }

    /// `expand` that leaves the angles of functions as they are.
    fn multiplied_out(&mut self, e: &Expr) -> Result<Expr, String> {
        let before = std::mem::replace(&mut self.whole_angles, true);
        let r = self.evaluate(e, &Task::Expand);
        self.whole_angles = before;
        r
    }

    fn letters_for_calls(
        &mut self,
        e: &Expr,
        calls: &mut Vec<(String, Expr)>,
        inner: &Task,
    ) -> Result<Expr, String> {
        Ok(match e {
            Expr::Call { func, args } if is_unknown_call(e) => {
                // An index stays a whole number.
                let before = self.decimals;
                self.decimals &= matches!(func.as_ref(), Expr::Id { .. });
                let new: Result<_, String> = args.iter().map(|a| self.evaluate(a, inner)).collect();
                self.decimals = before;
                let new: Vec<Expr> = new?;
                let call = Expr::Call { func: func.clone(), args: new };
                // With letters in it a function comes before them in a sum, else behind them.
                let mark = if args.iter().any(simplest::has_name) { "\u{f900}" } else { "\u{1}" };
                let name = format!("{mark}{call}");
                if !calls.iter().any(|(n, _)| *n == name) {
                    calls.push((name.clone(), call));
                }
                Expr::id(name)
            }
            Expr::Call { func, args } => {
                Expr::Call { func: func.clone(), args: self.each_letter(args, calls, inner)? }
            }
            Expr::Apply { op, args } => {
                Expr::Apply { op: *op, args: self.each_letter(args, calls, inner)? }
            }
            Expr::Parens(a) => Expr::Parens(Box::new(self.letters_for_calls(a, calls, inner)?)),
            Expr::Sequence(v) => Expr::Sequence(self.each_letter(v, calls, inner)?),
            Expr::Matrix { rows, cols, items } => Expr::Matrix {
                rows: *rows,
                cols: *cols,
                items: self.each_letter(items, calls, inner)?,
            },
            e => e.clone(),
        })
    }

    fn each_letter(
        &mut self,
        v: &[Expr],
        calls: &mut Vec<(String, Expr)>,
        inner: &Task,
    ) -> Result<Vec<Expr>, String> {
        v.iter().map(|e| self.letters_for_calls(e, calls, inner)).collect()
    }

    fn run(&mut self, expr: &Expr, task: &Task) -> Result<Expr, String> {
        if let Task::Then(tasks) = task {
            let mut value = expr.clone();
            let mut floated = false;
            // The names of the columns, after `solve`.
            let mut solved: Option<Vec<Ident>> = None;
            let mut pending: Vec<(Ident, Op, Expr)> = Vec::new();
            let mut skip = false;
            let mut equation: Option<Expr> = None;
            let mut relation: Option<Expr> = None;
            for (i, t) in tasks.iter().enumerate() {
                if std::mem::take(&mut skip) {
                    continue;
                }
                let twice = matches!(t, Task::Solve(Some(v)) if self.repeated(&value, v).is_some());
                if let (Task::Solve(var), Some(Task::Float(n)), false) =
                    (t, tasks.get(i + 1), twice)
                    && let Some(roots) = self.solve_and_float(
                        &value,
                        var.as_ref(),
                        n.unwrap_or(DIGITS).clamp(1, 25),
                    )?
                {
                    (value, floated, skip) = (roots, true, true);
                    solved = Some(var.iter().cloned().collect());
                    continue;
                }
                if let Task::Float(n) = t
                    && i > 0
                    && matches!(tasks[i - 1], Task::Transform(..))
                    && let Some(e) =
                        self.transform_decimals(&value, n.unwrap_or(DIGITS).clamp(1, 20))
                {
                    (value, floated) = (e, true);
                    continue;
                }
                if let Task::Assume(conds) = t {
                    pending.extend(conds.iter().cloned());
                    if let (Some([var]), Some(all)) = (solved.as_deref(), &relation)
                        && inequality::is_solution(&value)
                    {
                        // `x² > 4` for `x > 0`, the other way round.
                        let new = std::mem::take(&mut pending)
                            .into_iter()
                            .filter(|(n, op, _)| n == var && *op != Op::Equal)
                            .map(|(n, op, limit)| inequality::condition(n, op, limit));
                        let all: Vec<Expr> = std::iter::once(all.clone()).chain(new).collect();
                        value = self.inequalities(&all, var)?;
                        continue;
                    }
                    if let Some(vars) = &solved {
                        value = self.filter(value, vars, &mut pending, equation.as_ref())?;
                    } else if !tasks.iter().any(|t| matches!(t, Task::Solve(_) | Task::SolveAll(_)))
                    {
                        let known = self.assumed(&pending);
                        let words = tasks.iter().any(|t| matches!(t, Task::SimplifyWord));
                        let last = i + 1 == tasks.len();
                        value = self.with_assumed(&value, &known, words, last)?;
                    }
                    continue;
                }
                if floated
                    && matches!(
                        t,
                        Task::Expand
                            | Task::Simplify
                            | Task::SimplifyWord
                            | Task::Factor
                            | Task::Substitute(_)
                    )
                {
                    // After `float` the numbers stay decimals.
                    let one = |this: &mut Self, v: &Expr| -> Result<Expr, String> {
                        let r = if matches!(v, Expr::Real(_)) {
                            v.clone()
                        } else {
                            this.evaluate(v, t)?
                        };
                        this.floatify(&r, &mut Names::default(), DIGITS)
                    };
                    value = match &value {
                        Expr::Sequence(items) => Expr::Sequence(
                            items.iter().map(|v| one(self, v)).collect::<Result<_, _>>()?,
                        ),
                        Expr::Matrix { rows, cols, items } => Expr::Matrix {
                            rows: *rows,
                            cols: *cols,
                            items: items.iter().map(|v| one(self, v)).collect::<Result<_, _>>()?,
                        },
                        v => one(self, v)?,
                    };
                    continue;
                }
                // Every product by itself, as `expand` has left it.
                if let (Task::Expand, Some(Task::Float(n))) = (t, tasks.get(i + 1))
                    && !input::has_template(&value)
                    && let Ok(e) = self.shown_expanded(&value)
                    && let Some(e) = self.sum_floated(&e, n.unwrap_or(DIGITS).clamp(1, 250), true)
                {
                    (value, floated, skip) = (e, true, true);
                    continue;
                }
                floated |= matches!(t, Task::Float(_));
                // `x² > 4` for `x > 0`: both at once.
                if let Task::Solve(Some(var)) = t
                    && inequality::is_inequality(&value)
                    && !pending.is_empty()
                    && pending.iter().all(|(n, op, _)| n == var && *op != Op::Equal)
                {
                    let mut all = vec![value.clone()];
                    all.extend(
                        std::mem::take(&mut pending)
                            .into_iter()
                            .map(|(n, op, limit)| inequality::condition(n, op, limit)),
                    );
                    value = self.inequalities(&all, var)?;
                    solved = Some(vec![var.clone()]);
                    continue;
                }
                if matches!(t, Task::Solve(_)) {
                    if is_relation(&value) {
                        relation = Some(value.clone());
                    } else {
                        equation = Some(value.clone());
                    }
                }
                // Complex solutions have their form already.
                if solved.is_some()
                    && matches!(t, Task::Simplify | Task::SimplifyWord | Task::Expand)
                    && let Expr::Sequence(items) = &value
                    && items.iter().any(radicals::with_i)
                {
                    let mut new = vec![];
                    for v in items {
                        new.push(match t {
                            _ if !radicals::with_i(v) => self.evaluate(v, t)?,
                            Task::Expand => radicals::taken_apart(v),
                            _ => v.clone(),
                        });
                    }
                    value = Expr::Sequence(new);
                    continue;
                }
                value = match value {
                    // A list of solutions: the next keyword works on each one.
                    Expr::Sequence(items) if !matches!(t, Task::Solve(_)) => items
                        .iter()
                        .map(|v| self.evaluate(v, t))
                        .collect::<Result<_, _>>()
                        .map(Expr::Sequence)?,
                    v => self.evaluate(&v, t)?,
                };
                let vars = match t {
                    Task::Solve(v) => Some(v.iter().cloned().collect::<Vec<_>>()),
                    Task::SolveAll(v) => Some(v.clone()),
                    _ => None,
                };
                if let Some(vars) = vars {
                    value = self.filter(value, &vars, &mut pending, equation.as_ref())?;
                    solved = Some(vars);
                }
            }
            return Ok(value);
        }
        match (task, expr) {
            (Task::Assume(_), _) => return self.run(expr, &Task::Then(vec![task.clone()])),
            (Task::SolveAll(vars), _) => return self.solve_all(expr, vars),
            (Task::Solve(var), e) if inequality::is_inequality(e) => {
                let mut names = Names::default();
                if let Expr::Apply { args, .. } = e {
                    args.iter().try_for_each(|a| names.translate(a).map(drop))?;
                }
                let var = var.clone().or_else(|| names.single_unknown());
                let var = var.ok_or("solve: Nach welcher Unbekannten?\nZum Beispiel solve, x")?;
                return self.inequalities(std::slice::from_ref(e), &var);
            }
            (
                Task::Simplify | Task::SimplifyWord | Task::Expand | Task::Factor | Task::Float(_),
                e,
            ) if inequality::is_solution(e)
                && !(matches!(task, Task::SimplifyWord) && inequality::is_inequality(e)) =>
            {
                return self.each_side(e, task);
            }
            (Task::Solve(Some(v)), Expr::Matrix { .. }) => {
                return self.solve_all(expr, std::slice::from_ref(v));
            }
            // Any other keyword works on every entry.
            (t, Expr::Matrix { rows, cols, items }) if !matches!(t, Task::Solve(_)) => {
                let items = items.iter().map(|v| self.evaluate(v, t)).collect::<Result<_, _>>()?;
                return Ok(Expr::Matrix { rows: *rows, cols: *cols, items });
            }
            _ => {}
        }
        if let Task::Substitute(pairs) = task {
            // A name with a value stands for its number; the formula is worked out before that number
            // is looked for in it.
            let number = pairs.iter().any(|(old, _)| matches!(old, Expr::Real(_)));
            let body = if number || input::has_template(expr) {
                self.evaluate(expr, &Task::Simplify)?
            } else {
                expr.clone()
            };
            let new = series::numbers(&simplest::put_in(&body, pairs));
            // `√(a²)` stays here.
            let mut seen = vec![];
            let new = assume::hide_what_stays(&new, false, &mut seen);
            let before = std::mem::replace(&mut self.sines, waves::Sines::Apart);
            let got = self.evaluate(&new, &Task::SimplifyWord);
            self.sines = before;
            return got.map(|e| plain::unhide(e, &seen));
        }
        if matches!(task, Task::SimplifyWord) {
            if let Expr::Apply {
                op:
                    op @ (Op::Equal
                    | Op::NotEqual
                    | Op::Less
                    | Op::LessOrEqual
                    | Op::Greater
                    | Op::GreaterOrEqual),
                args,
            } = expr
                && let [a, b] = args.as_slice()
            {
                return self.simplest_relation(*op, a, b);
            }
            if !input::has_template(expr) {
                return match self.simplest(&rooted::taken(expr)) {
                    Ok(Some(e)) => Ok(e),
                    _ => self.evaluate(expr, &Task::Simplify),
                };
            }
            let worked = self.evaluate(expr, &Task::Simplify)?;
            if input::has_template(&worked) {
                return Ok(worked);
            }
            if let Ok(Some(e)) = self.integrals_in_short(expr, &worked, true) {
                return Ok(e);
            }
            return match self.simplest(&worked) {
                Ok(Some(e)) => Ok(e),
                _ => Ok(worked),
            };
        }
        // `expand` and `factor` work on the result of a derivative or integral.
        if matches!(task, Task::Expand | Task::Factor) && input::has_template(expr) {
            let worked = self.evaluate(expr, &Task::Simplify)?;
            return if input::has_template(&worked) {
                Ok(worked)
            } else if matches!(task, Task::Expand)
                && let Ok(Some(e)) = self.integrals_in_short(expr, &worked, true)
                && !frac::calls(&e, "atan")
                && let Some(e) = angles::expanded(&e)
            {
                Ok(e)
            } else {
                match self.expanded_sum(&worked).filter(|_| matches!(task, Task::Expand)) {
                    Some(e) => Ok(e),
                    None => self.evaluate(&worked, task).map(frac::tidy_sum),
                }
            };
        }
        if let Expr::Apply { op: hypatia_model::Op::Limit(side), args } = expr
            && matches!(task, Task::Simplify)
        {
            return self.limit(*side, args);
        }
        if let Some(args) = improper(expr)
            && matches!(task, Task::Simplify)
        {
            return self.improper(args);
        }
        if has_limit(expr) {
            // A limit inside a bigger formula (`(lim x→0 x) + 2`): worked out first.
            let inner = self.replace_limits(expr)?;
            return self.evaluate(&inner, task);
        }
        if matches!(task, Task::Simplify)
            && !self.decimals
            && !input::has_template(expr)
            && !rooted::has_higher(expr)
            && let Some(e) = rows::plain(expr, false).or_else(|| plain::tidy(expr))
        {
            return Ok(e);
        }
        let decimal = self.has_decimal(expr);
        if matches!(task, Task::Simplify | Task::Expand)
            && !decimal
            && !input::has_template(expr)
            && let Ok(Some(e)) = self.with_roots_as_letters(expr, task)
        {
            return Ok(e);
        }
        if matches!(task, Task::Simplify | Task::Expand)
            && !decimal
            && !input::has_template(expr)
            && powers::has_open_power(expr)
            && let Ok(Some(e)) = self.with_open_powers(expr, matches!(task, Task::Expand))
        {
            return Ok(e);
        }
        if matches!(task, Task::Factor)
            && !decimal
            && let Ok(Some(e)) = self.as_product(expr)
        {
            return Ok(e);
        }
        if matches!(task, Task::Simplify)
            && !decimal
            && let Some(e) = calculus::plain_sum(expr)
        {
            return Ok(e);
        }
        if decimal
            && matches!(task, Task::Simplify)
            && !input::has_template(expr)
            && let Ok(Some(e)) = self.plain_with_decimals(expr)
        {
            return Ok(e);
        }
        let mut names = Names::default();
        let text = names.translate(expr)?;
        let (value, decimal) = match task {
            Task::Solve(var) => {
                let var = match var {
                    Some(v) => v.clone(),
                    None => names
                        .single_unknown()
                        .ok_or("solve: Nach welcher Unbekannten?\nZum Beispiel solve, x")?,
                };
                if decimal
                    && names.several()
                    && let Some(both) = simplest::quadratic_with_decimals(expr, &var)
                {
                    return Ok(both);
                }
                let v = names.name(&var);
                if decimal
                    && !names.several()
                    && let Some(all) = radicals::fourth_roots_of_negative(expr, &var)
                {
                    let mut names = Names::default();
                    let shown = all.iter().map(|x| self.decimal(x, &mut names, DIGITS));
                    return shown.collect::<Result<_, _>>().map(just);
                }
                if (!decimal || radicals::two_terms(expr) && !names.several())
                    && let Ok(Some(all)) = self.exact_roots(expr, &var)
                {
                    let mut names = Names::default();
                    let shown = all.iter().map(|x| {
                        if decimal { self.decimal(x, &mut names, DIGITS) } else { Ok(x.clone()) }
                    });
                    return shown.collect::<Result<_, _>>().map(just);
                }
                if let Some(all) = self.with_functions(expr, &var, decimal)? {
                    return Ok(just(all));
                }
                if decimal
                    && !names.several()
                    && let Some(all) = self.all_roots(&text, &v, DIGITS as usize, 3..=4)?
                {
                    return Ok(just(all));
                }
                let (value, numeric) = match self.solve(&text, &v, &names) {
                    Err(e) if !names.several() && !e.contains("Zeit") => {
                        // No formula: a number.
                        return match self.number_that_solves(expr, &var, None)? {
                            Some(x) => Ok(x),
                            None => Err(e),
                        };
                    }
                    r => r?,
                };
                if numeric {
                    return Ok(value);
                }
                let value = match value {
                    Expr::Sequence(all) if !names.several() => {
                        just(self.that_solve(expr, &var, all))
                    }
                    v => v,
                };
                let value = self.arranged(value, expr, decimal);
                let value = match value {
                    Expr::Sequence(all) if names.several() => {
                        Expr::Sequence(all.into_iter().map(in_order).collect())
                    }
                    one if names.several() => in_order(one),
                    v => v,
                };
                (value, decimal || numeric)
            }
            // FriCAS's `normalize` turns `cos(x)` into half-angle tangents: derivatives and
            // integrals come out as they are, tidied as Mathcad writes them.
            Task::Simplify if input::has_template(expr) => {
                // `sqrt(x)` typed as a function is a name Mathcad does not know: it leaves the
                // derivative as it is.
                if frac::calls(expr, "sqrt") {
                    return Ok(expr.clone());
                }
                if let Ok(Some(e)) = self.derivatives_of_roots(expr) {
                    return Ok(e);
                }
                return match self.ask(&text, &names) {
                    // `−0.09·x + 0.9`
                    Ok(got) if decimal && !input::has_template(&got) => {
                        if let Expr::Apply { op: Op::Integral, args } = expr
                            && let [Expr::Placeholder, _, _, Expr::Id { name, .. }] = &args[..]
                            && let Some(e) = self.factored_integral(&got, name)
                        {
                            return Ok(e);
                        }
                        self.formula_with_decimals(&got, &mut names, DIGITS, true)
                    }
                    // `∫ x² − x dx` from 0 to `a` has two names, its value one.
                    Ok(got) if let Some(e) = calculus::like_typed(&got) => Ok(e),
                    Ok(got) if calculus::several_names(expr) => {
                        let integral = matches!(expr, Expr::Apply { op: Op::Integral, .. });
                        match self.calculus_form(&got, integral) {
                            Ok(Some(e)) => Ok(e),
                            _ => Ok(frac::tidy_sum(frac::calculus_tidy(got))),
                        }
                    }
                    Ok(got) => Ok(frac::tidy_sum(frac::calculus_tidy(got))),
                    // What FriCAS cannot integrate stays an integral, as in Mathcad.
                    Err(_)
                        if matches!(expr, Expr::Apply { op: hypatia_model::Op::Integral, .. }) =>
                    {
                        Ok(frac::exp_calls(expr))
                    }
                    Err(e) => Err(e),
                };
            }
            Task::Simplify | Task::SimplifyWord => {
                let got = powers::joined(self.ask(&format!("normalize({text})"), &names)?);
                (if names.several() { in_order(got) } else { got }, decimal)
            }
            // `sin(2.0·x)`
            Task::Expand
                if let Some(e) = decimal
                    .then(|| angles::expanded(&transcend::exact(expr)))
                    .flatten()
                    .filter(|_| !self.whole_angles) =>
            {
                (e, decimal)
            }
            Task::Expand => (self.ask(&format!("expand({text})"), &names)?, decimal),
            Task::Factor if decimal => {
                return match self.factor_with_decimals(expr)? {
                    Some(e) => Ok(e),
                    None => {
                        let e = self.ask(&text, &names)?;
                        self.formula_with_decimals(&e, &mut names, DIGITS, false)
                    }
                };
            }
            Task::Factor if self.factor_polynomial(&text, &names, false).is_ok() => {
                return self.factor_polynomial(&text, &names, false);
            }
            Task::Factor => {
                let f = format!("(factor({text})::Expression(Integer))");
                (self.ask(&f, &names)?, decimal)
            }
            Task::Float(n) if names.any() => {
                // Unknowns stay: only the numbers in the formula become decimals.
                let digits = n.unwrap_or(DIGITS).clamp(1, 250);
                if let Ok(Some(e)) = self.one_sine_floated(expr, digits) {
                    return Ok(e);
                }
                if let Some(e) = self.sum_floated(expr, digits, false) {
                    return Ok(e);
                }
                if let Some(e) = self.row_floated(expr, digits) {
                    return Ok(e);
                }
                // `2 + 1 + x` is `x + 3.0`.
                let tidied = plain::several_numbers(expr).then(|| plain::tidy(expr)).flatten();
                return self.floatify(tidied.as_ref().unwrap_or(expr), &mut names, digits);
            }
            Task::Float(_) => (self.ask(&format!("normalize({text})"), &names)?, true),
            Task::Several(all) => {
                let mut letters = vec![];
                let hidden = quotient::hidden_in_order(expr, &mut letters);
                let by: Vec<Ident> = all
                    .iter()
                    .filter_map(|v| match v {
                        Expr::Id { name, .. } => Some(name.clone()),
                        v => letters.iter().find(|(_, e)| e == v).map(|(l, _)| Ident::new(l)),
                    })
                    .collect();
                let first = by.first().or(names.single_unknown().as_ref()).cloned();
                let e = self.multiplied_out(&hidden)?;
                let shown = match (poly::Poly::parse(&e, decimal), first) {
                    (Ok(p), Some(_)) => p.collect_by(&by),
                    // No polynomial: only by the first one.
                    (Err(_), Some(v)) => return self.evaluate(expr, &Task::Collect(v)),
                    (_, None) => e,
                };
                return Ok(plain::unhide(shown, &letters));
            }
            Task::Function(f, coeffs) => {
                let mut letters = vec![];
                let hidden = quotient::hidden_in_order(expr, &mut letters);
                let letter = letters.iter().find(|(_, e)| e == f.as_ref());
                let v = match letter {
                    Some((l, _)) => Ident::new(l),
                    None => Ident::new("\u{f900}\u{ffff}"),
                };
                let task = if *coeffs { Task::Coeffs(v) } else { Task::Collect(v) };
                return self.evaluate(&hidden, &task).map(|e| plain::unhide(e, &letters));
            }
            Task::Collect(v) | Task::Coeffs(v) => {
                // What is inside of a function is not touched.
                if !decimal && has_wave(expr) {
                    let mut letters = vec![];
                    let hidden = quotient::hidden_in_order(expr, &mut letters);
                    let inside = letters.iter().all(|(l, _)| !l.starts_with('\u{f900}'));
                    if !inside
                        && !has_wave(&hidden)
                        && let Ok(e) = self.multiplied_out(&hidden)
                        && let Ok(p) = poly::Poly::parse(&e, false)
                    {
                        let e = if matches!(task, Task::Collect(_)) {
                            p.collect(v)
                        } else {
                            p.coeffs(v)
                        };
                        return Ok(plain::unhide(e, &letters));
                    }
                }
                let expanded = self.multiplied_out(expr)?;
                let poly = match poly::Poly::parse(&expanded, decimal) {
                    Ok(p) => p,
                    Err(e) if matches!(task, Task::Collect(_)) => {
                        let mut letters = vec![];
                        let hidden = quotient::hidden(&expanded, &mut letters);
                        if let Ok(p) = poly::Poly::parse(&hidden, decimal) {
                            return Ok(plain::unhide(p.collect(v), &letters));
                        }
                        return quotient::collected(expr, v).ok_or(e);
                    }
                    Err(e) => return quotient::coefficients(expr, v).ok_or(e),
                };
                return Ok(if matches!(task, Task::Collect(_)) {
                    poly.collect(v)
                } else {
                    poly.coeffs(v)
                });
            }
            Task::Series(v, at, n) => {
                let vn = names.name(v);
                let place = match at {
                    Some(at) => names.translate(at)?,
                    None => "0".into(),
                };
                let decimal = decimal || at.as_ref().is_some_and(input::has_decimal);
                let point = if decimal {
                    at.as_ref().map(|a| self.floatify(a, &mut names, DIGITS)).transpose()?
                } else {
                    at.clone()
                };
                let step = frac::Step::new(v, point.as_ref());
                let lowest = -8;
                // More of them only when the first ones are not enough.
                for max in [12, 40] {
                    // An assignment prints nothing in this mode.
                    match self.raw(&format!(
                        "SER := series(({text})::Expression(Integer), {vn} = {place})"
                    )) {
                        Err(e) if e.contains("keine Antwort") => {}
                        Err(e) => return Err(e),
                        Ok(_) => return Err("series: FriCAS konnte keine Reihe bilden.".into()),
                    }
                    let got = self.ask(
                        &format!(
                            "[coefficient(SER::UnivariatePuiseuxSeries(Expression(Integer), \
                                 {vn}, {place}), k) for k in ({lowest})..{max}]"
                        ),
                        &names,
                    )?;
                    let Expr::Sequence(coeffs) = got else {
                        return Err("series: FriCAS konnte keine Reihe bilden.".into());
                    };
                    let mut shown = vec![];
                    for c in coeffs {
                        shown.push(if decimal {
                            self.formula_with_decimals(&c, &mut names, DIGITS, false)?
                        } else {
                            frac::tidy_sum(frac::calculus_tidy(tidy_roots(in_order(c))))
                        });
                    }
                    match frac::series(&shown, lowest, &step, n.unwrap_or(6) as usize, decimal) {
                        Err(e) if e.contains("zu viele") && max < 40 => continue,
                        r => return r,
                    }
                }
                unreachable!()
            }
            Task::Parfrac(v) => {
                let vn = names.name(v);
                let s = self.raw(&format!(
                    "output(unparse(coerce(partialFraction(({text}),{vn}))@OutputForm::InputForm))"
                ))?;
                let s = s.trim_matches('"');
                let s = s.strip_prefix("QUOTE(").and_then(|t| t.strip_suffix(')')).unwrap_or(s);
                let parsed = output::parse(s, &names)?;
                if frac::fractions(&parsed) < 2
                    && !matches!(
                        parsed,
                        Expr::Apply { op: hypatia_model::Op::Plus | hypatia_model::Op::Minus, .. }
                    )
                {
                    // Nothing to split: Mathcad shows the denominator multiplied out.
                    return self.multiplied_out(expr).map(frac::tidy_sum);
                }
                return Ok(frac::parfrac(&parsed, v));
            }
            Task::Then(_)
            | Task::Assume(_)
            | Task::SolveAll(_)
            | Task::Substitute(_)
            | Task::Transform(..) => {
                unreachable!("handled above")
            }
        };
        let digits = match task {
            Task::Float(Some(n)) => (*n).clamp(1, 250),
            _ => DIGITS,
        };
        if !decimal {
            return Ok(value);
        }
        let expand = matches!(task, Task::Expand);
        let mut one = |v: &Expr| self.formula_with_decimals(v, &mut names, digits, expand);
        match value {
            Expr::Sequence(items) => {
                items.iter().map(one).collect::<Result<_, _>>().map(Expr::Sequence)
            }
            v => one(&v),
        }
    }

    /// `solve` for an unknown inside sines and the like or in an exponent.
    fn with_functions(
        &mut self,
        e: &Expr,
        v: &Ident,
        decimal: bool,
    ) -> Result<Option<Vec<Expr>>, String> {
        let mut all = self.solve_angles(e, v)?.and_then(|f| transcend::shown(&f));
        if all.is_none() {
            all = self.solve_exponents(e, v)?;
        }
        if all.is_none() {
            all = self.solve_inside(e, v)?;
        }
        let Some(all) = all else { return Ok(None) };
        if !decimal {
            return Ok(Some(all));
        }
        // `LambertW` of a decimal is looked for as a number.
        if all.iter().any(|e| frac::calls(e, "LambertW")) {
            return Ok(None);
        }
        let mut names = Names::default();
        all.iter().map(|x| self.decimal(x, &mut names, DIGITS)).collect::<Result<_, _>>().map(Some)
    }

    /// `x` with 20 digits.
    fn as_decimal(&mut self, x: &Expr) -> Result<Expr, String> {
        self.decimal(x, &mut Names::default(), DIGITS)
    }

    /// The solutions in `value` that satisfy the `assume` conditions (which are used up); in a matrix
    /// of solutions a condition is for the column of its name. None left is an error, as in Mathcad.
    fn filter(
        &mut self,
        value: Expr,
        vars: &[Ident],
        conds: &mut Vec<(Ident, Op, Expr)>,
        equation: Option<&Expr>,
    ) -> Result<Expr, String> {
        if conds.is_empty() {
            return Ok(value);
        }
        // The column a condition is for (one about another name filters nothing), and its limit.
        let mut tests = Vec::new();
        let mut decimal = false;
        for (name, op, limit) in std::mem::take(conds) {
            let column = |n: &Ident| {
                if vars.is_empty() { Some(0) } else { vars.iter().position(|v| v == n) }
            };
            let Some(c) = column(&name) else { continue };
            let test = match &limit {
                Expr::Id { name, .. } if op == Op::Equal && name.base == "integer" => Test::Whole,
                Expr::Id { name, .. } if op == Op::Equal && name.base == "real" => Test::Real,
                limit => match self.value(limit)? {
                    Some(l) => Test::Limit(op, l),
                    None => return Err(format!("assume: „{limit}“ hat keinen Wert.")),
                },
            };
            decimal |= input::has_decimal(&limit);
            tests.push((c, test));
        }
        // Sines repeat: every solution moves to the nearest place that fits.
        if let (Some(e), [var]) = (equation, vars) {
            let floats = decimal || self.has_decimal(e);
            if let Some(mut families) = self.solve_angles(e, var)? {
                if transcend::of_a_sine(&families) {
                    families.reverse();
                }
                let kept = transcend::fitting(&families, |e| {
                    Ok(self.value(e)?.is_some_and(|x| tests.iter().all(|(_, t)| t.fits(x))))
                })?;
                if kept.is_empty() {
                    return Err("Keine Lösung gefunden.".into());
                }
                let mut names = Names::default();
                let shown = kept.iter().map(|e| {
                    if floats { self.decimal(e, &mut names, DIGITS) } else { Ok(e.clone()) }
                });
                return shown.collect::<Result<_, _>>().map(just);
            }
        }
        let (items, cols) = match value {
            Expr::Sequence(items) => (items, 1),
            Expr::Matrix { cols, items, .. } => (items, cols.max(1)),
            v => (vec![v], 1),
        };
        let rows = items.len() / cols;
        // A decimal in a limit makes the solutions decimals, as in Mathcad.
        let items = if decimal {
            let mut one = |v: &Expr| self.floatify(v, &mut Names::default(), DIGITS);
            items.iter().map(&mut one).collect::<Result<Vec<_>, _>>()?
        } else {
            items
        };
        let mut kept = Vec::new();
        for r in 0..rows {
            let mut ok = true;
            for (c, test) in &tests {
                let Some(v) = items.get(c * rows + r) else { continue };
                // Not a real number (complex, or still with unknowns): not what was assumed.
                ok &= self.value(v)?.is_some_and(|x| test.fits(x));
            }
            if ok {
                kept.push(r);
            }
        }
        if kept.is_empty() {
            // Another solution than the one `LambertW` gives.
            if let (Some(e), [var]) = (equation, vars)
                && items.iter().any(|e| frac::calls(e, "LambertW"))
            {
                for k in 0..60 {
                    let start = f64::from(k) * 0.5;
                    let side = if k % 2 == 0 { start } else { -start };
                    let Some(x) = self.number_that_solves(e, var, Some(side))? else { continue };
                    if self.value(&x)?.is_some_and(|x| tests.iter().all(|(_, t)| t.fits(x))) {
                        return Ok(x);
                    }
                }
            }
            return Err("Keine Lösung gefunden.".into());
        }
        if cols == 1 {
            return Ok(just(kept.into_iter().map(|r| items[r].clone()).collect()));
        }
        let left = (0..cols).flat_map(|c| kept.iter().map(move |r| c * rows + r));
        let left = left.map(|i| items[i].clone()).collect();
        Ok(Expr::Matrix { rows: kept.len(), cols, items: left })
    }

    /// `v` as a number, if it is a real one.
    fn value(&mut self, v: &Expr) -> Result<Option<f64>, String> {
        if let Expr::Real(s) = v {
            return Ok(s.parse().ok());
        }
        Ok(match self.decimal(v, &mut Names::default(), 17)? {
            Expr::Real(s) => s.parse().ok(),
            _ => None,
        })
    }

    /// `e` with its whole numbers written as decimals (`x² − 4` becomes `x² − 4.0`); exponents,
    /// decimals and everything else stay, a quotient of numbers becomes a decimal.
    /// `e` as `expand` shows it.
    fn shown_expanded(&mut self, e: &Expr) -> Result<Expr, String> {
        self.symbolic_once(
            e,
            Some(&Expr::Id { name: Ident::new("expand"), label: None, contextual: false }),
        )
    }

    fn floatify(&mut self, e: &Expr, names: &mut Names, digits: u32) -> Result<Expr, String> {
        let mut go = |this: &mut Self, x: &Expr| this.floatify(x, names, digits);
        Ok(match e {
            Expr::Real(s) if s.chars().all(|c| c.is_ascii_digit()) => Expr::Real(format!("{s}.0")),
            Expr::Id { name, .. } if *name == Ident::new("π") => self.decimal(e, names, digits)?,
            e if let Some(e) = rows::root_as_power(e) => go(self, &e)?,
            // `x·(−1.0·x + 1.0)`
            Expr::Parens(a) if let Some(e) = self.sum_floated(a, digits, false) => {
                Expr::Parens(Box::new(e))
            }
            Expr::Parens(a) => Expr::Parens(Box::new(go(self, a)?)),
            Expr::Apply { op: hypatia_model::Op::Pow, args } if args.len() == 2 => {
                // `x^0.3333`, `e^(−1.0·x)`
                let power = match &args[1] {
                    Expr::Apply { op: Op::Div, .. } | Expr::Parens(_) => {
                        match go(self, &args[1])? {
                            Expr::Parens(a) if matches!(*a, Expr::Real(_)) => *a,
                            e => e,
                        }
                    }
                    e @ Expr::Apply { .. } => {
                        let short = self.sum_floated(e, digits, false);
                        short.map_or_else(|| go(self, e), Ok)?
                    }
                    e => e.clone(),
                };
                Expr::apply(hypatia_model::Op::Pow, [go(self, &args[0])?, power])
            }
            Expr::Apply { op: hypatia_model::Op::Div, args }
                if args.iter().all(|a| matches!(a, Expr::Real(_))) =>
            {
                self.decimal(e, names, digits)?
            }
            Expr::Apply { op: Op::Plus | Op::Minus, .. }
                if let Some(e) = self.sum_floated(e, digits, false) =>
            {
                e
            }
            // `−a + 1` is `−1.0·a + 1.0`.
            Expr::Apply { op: Op::Neg, args } if matches!(args.as_slice(), [Expr::Id { .. }]) => {
                Expr::apply(Op::Mult, [Expr::apply(Op::Neg, [Expr::real("1.0")]), args[0].clone()])
            }
            // `(b + a)/2` is `0.5·b + 0.5·a`.
            Expr::Apply { op: hypatia_model::Op::Div, args }
                if let [a, b] = args.as_slice()
                    && let Some(e) = simplest::over_number(a, b, digits) =>
            {
                e
            }
            Expr::Apply { op, args } => Expr::Apply {
                op: *op,
                args: args.iter().map(|a| go(self, a)).collect::<Result<_, _>>()?,
            },
            Expr::Call { func, args } => Expr::Call {
                func: func.clone(),
                args: args.iter().map(|a| go(self, a)).collect::<Result<_, _>>()?,
            },
            other => other.clone(),
        })
    }

    fn process(&mut self) -> Result<&mut Process, String> {
        if self.process.as_mut().is_none_or(|p| !p.alive()) {
            self.process = Some(Process::start(self.stop.clone(), self.program.as_deref())?);
        }
        self.process.as_mut().ok_or_else(|| "FriCAS läuft nicht.".into())
    }

    fn replace_limits(&mut self, e: &Expr) -> Result<Expr, String> {
        Ok(match e {
            Expr::Apply { op: hypatia_model::Op::Limit(side), args } => self.limit(*side, args)?,
            e if improper(e).is_some() => self.improper(improper(e).unwrap_or_default())?,
            Expr::Apply { op, args } => Expr::apply(
                *op,
                args.iter().map(|a| self.replace_limits(a)).collect::<Result<Vec<_>, _>>()?,
            ),
            Expr::Parens(a) => Expr::Parens(Box::new(self.replace_limits(a)?)),
            other => other.clone(),
        })
    }

    /// `e` with every `Σ` and `Π` worked out; what has no form stays. `whole` are the variables of those
    /// around it.
    fn without_series(
        &mut self,
        e: &Expr,
        known: &assume::Assumed,
        whole: &mut Vec<Ident>,
    ) -> Result<Expr, String> {
        let mut all = |this: &mut Self, v: &[Expr]| -> Result<Vec<Expr>, String> {
            v.iter().map(|a| this.without_series(a, known, whole)).collect()
        };
        Ok(match e {
            e if !series::has(e) => e.clone(),
            Expr::Apply { op: op @ (Op::Summation | Op::Product), args } if args.len() == 3 => {
                let from = match &args[0] {
                    Expr::Apply { op: Op::Equal, args } => Expr::apply(Op::Equal, all(self, args)?),
                    e => e.clone(),
                };
                let to = self.without_series(&args[1], known, whole)?;
                let mark = whole.len();
                if let Expr::Apply { args, .. } = &from
                    && let [Expr::Id { name, .. }, first] = args.as_slice()
                    && let Expr::Real(s) = first
                    && !s.contains('.')
                {
                    whole.push(name.clone());
                }
                let body = self.without_series(&args[2], known, whole);
                whole.truncate(mark);
                let mut body = body?;
                if input::has_template(&body) {
                    body = self.evaluate(&body, &Task::Simplify)?;
                }
                let one = Expr::apply(*op, [from.clone(), to.clone(), body.clone()]);
                if let Some(e) = series::written_out(&one) {
                    return Ok(e);
                }
                let e = series::worked_out(&one, known, whole)?;
                if !series::is(&e) {
                    return Ok(e);
                }
                let body = match rows::plain(&body, false) {
                    Some(b) => b,
                    None => body,
                };
                Expr::apply(*op, [from, to, body])
            }
            Expr::Apply { op, args } => {
                let bare = matches!(
                    op,
                    Op::Equal | Op::Derivative | Op::PartDerivative | Op::Integral | Op::Limit(_)
                );
                // What took the place of a `Σ` is one thing.
                let new = all(self, args)?.into_iter().zip(args).map(|(new, old)| match new {
                    e @ (Expr::Id { .. } | Expr::Parens(_) | Expr::Call { .. }) => e,
                    e if bare || e == *old || !series::is(old) => e,
                    Expr::Real(s) if !s.starts_with('-') => Expr::Real(s),
                    e => field::paren(e),
                });
                Expr::Apply { op: *op, args: new.collect() }
            }
            Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(self, args)? },
            Expr::Parens(a) => Expr::Parens(Box::new(self.without_series(a, known, whole)?)),
            Expr::Sequence(v) => Expr::Sequence(all(self, v)?),
            Expr::Matrix { rows, cols, items } => {
                Expr::Matrix { rows: *rows, cols: *cols, items: all(self, items)? }
            }
            e => e.clone(),
        })
    }

    /// What `task` assumes.
    fn assumed_in(&mut self, task: &Task) -> assume::Assumed {
        let all: Vec<_> = match task {
            Task::Assume(c) => c.clone(),
            Task::Then(tasks) => tasks
                .iter()
                .filter_map(|t| if let Task::Assume(c) = t { Some(c.clone()) } else { None })
                .flatten()
                .collect(),
            _ => vec![],
        };
        self.assumed(&all)
    }

    /// A formula with `Σ` or `Π` to a name or to `∞`: those first, then the rest with `go`. One without a
    /// form is a letter there.
    fn around_series(
        &mut self,
        expr: &Expr,
        task: &Task,
        go: &mut dyn FnMut(&mut Self, &Expr) -> Result<Expr, String>,
    ) -> Result<Expr, String> {
        fn letters(e: &Expr, hidden: &mut Vec<(String, Expr)>) -> Expr {
            let mut all = |v: &[Expr]| v.iter().map(|a| letters(a, hidden)).collect::<Vec<_>>();
            match e {
                e if series::is(e) => {
                    let name = format!("\u{f900}{e}");
                    if !hidden.iter().any(|(n, _)| *n == name) {
                        hidden.push((name.clone(), e.clone()));
                    }
                    Expr::id(name)
                }
                Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
                Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
                Expr::Sequence(v) => Expr::Sequence(all(v)),
                Expr::Matrix { rows, cols, items } => {
                    Expr::Matrix { rows: *rows, cols: *cols, items: all(items) }
                }
                Expr::Parens(a) => field::paren(letters(a, hidden)),
                e => e.clone(),
            }
        }
        let known = self.assumed_in(task);
        if let Some(r) = self.solved_series(expr, task) {
            return r;
        }
        let e = self.without_series(expr, &known, &mut vec![])?;
        if series::has(&e) {
            // What is put in, is put in first: afterwards the `Σ` is a letter.
            let tasks = match task {
                Task::Then(all) => all.as_slice(),
                one => std::slice::from_ref(one),
            };
            if let Some(Task::Substitute(pairs)) = tasks.first() {
                let own = series::variables(expr);
                let free = |e: &Expr| !own.iter().any(|v| system::mentions(e, v));
                if pairs.iter().all(|(a, b)| free(a) && free(b)) {
                    let new = simplest::put_in(expr, pairs);
                    let rest = match tasks {
                        [_] => Task::Simplify,
                        [_, rest] => rest.clone(),
                        [_, rest @ ..] => Task::Then(rest.to_vec()),
                        [] => Task::Simplify,
                    };
                    return self.around_series(&new, &rest, &mut |this, e| this.evaluate(e, &rest));
                }
            }
            // A derivative by a name in it stays, and there is no solving for one.
            let stays = |t: &Task| matches!(t, Task::Simplify | Task::SimplifyWord | Task::Expand);
            if input::has_template(&e) && tasks.iter().all(stays) {
                return Ok(e);
            }
            let sums = series::unsolved(&e);
            let inside = |v: &Ident| sums.iter().any(|s| system::mentions(s, v));
            for t in tasks {
                let hit = match t {
                    Task::Solve(Some(v)) | Task::Series(v, ..) | Task::Transform(_, v, _) => {
                        inside(v)
                    }
                    Task::Solve(None) => true,
                    Task::SolveAll(all) => all.iter().any(inside),
                    Task::Substitute(_) => true,
                    _ => input::has_template(&e),
                };
                if hit {
                    return Err(
                        "→: Für diese Summe oder dieses Produkt gibt es keine Formel, mit der man \
                                weiterrechnen kann."
                            .into(),
                    );
                }
            }
        }
        if series::is(&e) {
            return Ok(e);
        }
        let alone = input::infinity(&e).is_some()
            || matches!(&e, Expr::Id { name, .. } if name.base == "undefined");
        let written = series::is(expr) && series::written_out(expr).is_some();
        if alone || series::is(expr) && !written && matches!(task, Task::Simplify | Task::Assume(_))
        {
            return Ok(e);
        }
        if !series::has(&e) {
            let sum = matches!(expr, Expr::Apply { op: Op::Plus | Op::Minus, args }
                if args.len() == 2 && args.iter().all(series::has));
            let done = match task {
                Task::Simplify if sum => series::together(&e),
                Task::Simplify => rows::plain(&e, false),
                Task::Expand => series::expanded(&e),
                _ => None,
            };
            if let Some(e) = done {
                return Ok(e);
            }
            // `(m·(m + 1))/2`
            if matches!(task, Task::Factor)
                && let Some((above, below)) = series::over_number(&e)
            {
                if let Ok(Some(e)) = self.simplest(&e)
                    && let Expr::Apply { op: Op::Div, args } = &e
                    && field::is(&args[0], Op::Mult)
                {
                    return Ok(e);
                }
                return go(self, &above).map(|e| Expr::apply(Op::Div, [e, below]));
            }
            if matches!(task, Task::Float(_)) {
                let e = self.with_numbers(&e);
                return go(self, &e);
            }
            return go(self, &e);
        }
        let mut hidden = vec![];
        let e = letters(&e, &mut hidden);
        go(self, &e).map(|r| plain::unhide(r, &hidden))
    }

    /// `Σ n = 55` solved for the upper limit: a whole number, written as a decimal like in Mathcad.
    fn solved_series(&mut self, expr: &Expr, task: &Task) -> Option<Result<Expr, String>> {
        let Task::Solve(v) = task else { return None };
        let v = match v {
            Some(v) => v.clone(),
            None => series::name_in_limit(expr)?,
        };
        let known = Default::default();
        let e = self.without_series(expr, &known, &mut vec![v.clone()]).ok()?;
        // Not in a limit: as any other equation.
        let floors = self.without_series(expr, &known, &mut vec![]).ok()?;
        if series::has(&e) || e == floors {
            return None;
        }
        let all = match self.evaluate(&e, &Task::Solve(Some(v))).ok()? {
            Expr::Sequence(all) => all,
            Expr::Matrix { items, .. } => items,
            one => vec![one],
        };
        let low = series::lowest(expr) as f64;
        let mut found = vec![];
        for x in all {
            let x = self.value(&x).ok().flatten()?;
            let whole = x.round();
            if (x - whole).abs() < 1e-9 && whole >= low - 1.0 {
                found.push(Expr::Real(format!("{whole:.1}")));
            }
        }
        if found.is_empty() {
            return Some(Err("solve: Keine Lösung gefunden.".into()));
        }
        Some(Ok(just(found)))
    }

    /// `Zeta(3)`, `Psi(1/3)` and `Γ(1/3)` as numbers.
    fn with_numbers(&mut self, e: &Expr) -> Expr {
        let mut all = |v: &[Expr]| v.iter().map(|a| self.with_numbers(a)).collect::<Vec<_>>();
        match e {
            Expr::Call { func, args } => {
                let args = all(args);
                let f = match func.as_ref() {
                    Expr::Id { name, .. } if name.sub.is_none() => match name.base.as_str() {
                        "Zeta" => "riemannZeta",
                        "Psi" => "digamma",
                        "Γ" => "Gamma",
                        _ => "",
                    },
                    _ => "",
                };
                if let ([a], false) = (args.as_slice(), f.is_empty())
                    && !simplest::has_name(a)
                    && let Ok(a) = Names::default().translate(a)
                {
                    let there = format!("{f}(numeric({a}))$FloatSpecialFunctions");
                    // FriCAS 1.3.10 has no zeta function: Euler and Maclaurin's formula, for numbers above 1.
                    let zeta = format!(
                        "(s: Float := numeric({a}); n: Float := 20; if s <= 1 then error \"no\"; \
                         reduce(+, [(k::Float)^(-s) for k in 1..19]) + n^(1-s)/(s-1) + n^(-s)/2 + \
                         reduce(+, [numeric(bernoulli(2*j)/factorial(2*j)) * \
                         reduce(*, [s+i::Float for i in 0..2*j-2]) * n^(1-s-2*j) for j in 1..12]))"
                    );
                    for (digits, way) in [(32, there), (42, zeta)] {
                        let ask = format!("(digits({digits}); output(convert({way})@String))");
                        if let Ok(s) = self.raw(&ask)
                            && output::is_decimal(&s)
                        {
                            return Expr::Real(output::rounded(&output::decimal(&s), 28));
                        }
                        if f != "riemannZeta" {
                            break;
                        }
                    }
                }
                Expr::Call { func: func.clone(), args }
            }
            Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
            Expr::Parens(a) => field::paren(self.with_numbers(a)),
            e => e.clone(),
        }
    }

    /// `∫ ln(x)` from 0 to `a`: the antiderivative at the ends, where it has only a limit.
    fn value_at_the_ends(&mut self, e: &Expr) -> Option<Expr> {
        let Expr::Apply { op: Op::Integral, args } = e else { return None };
        let [lo, hi, f, Expr::Id { name, .. }] = args.as_slice() else { return None };
        if [lo, hi].iter().any(|e| **e == Expr::Placeholder || input::infinity(e).is_some()) {
            return None;
        }
        let open = [Expr::Placeholder, Expr::Placeholder, f.clone(), args[3].clone()];
        let whole = self.evaluate(&Expr::apply(Op::Integral, open), &Task::Simplify).ok()?;
        // With a root and names the value would be longer than the integral.
        let named = |e: &Expr| simplest::has_name(e);
        if input::has_template(&whole) || has_root(&whole) && (named(lo) || named(hi)) {
            return None;
        }
        let a = self.limit_from(&["right"], name, lo, &whole).ok()?;
        let b = self.limit_from(&["left"], name, hi, &whole).ok()?;
        if [&a, &b].iter().any(|e| e.to_string().contains('∞')) {
            return None;
        }
        let all = Expr::apply(Op::Minus, [b, Expr::Parens(Box::new(a))]);
        let got = self.evaluate(&all, &Task::SimplifyWord).ok()?;
        Some(got).filter(|e| !input::has_template(e))
    }

    /// `lim x→a body`: from the left and from the right. Both the same is the limit, `±∞` included;
    /// two different ones are `undefined`, as in Mathcad.
    fn limit(&mut self, side: hypatia_model::Side, args: &[Expr]) -> Result<Expr, String> {
        let [Expr::Id { name, .. }, point, body] = args else {
            return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
        };
        let from: &[&str] = match side {
            hypatia_model::Side::Both => &["left", "right"],
            hypatia_model::Side::Left => &["left"],
            hypatia_model::Side::Right => &["right"],
        };
        let limit = self.limit_from(from, name, point, body)?;
        // `ln(x)` of negative numbers has the part `π·1i`.
        let minus = |e: &Expr| {
            matches!(e, Expr::Apply { op: Op::Neg, args }
                if matches!(&args[0], Expr::Id { name, .. } if name.is_infinity()))
        };
        if let ([side], Expr::Call { func, args }) = (from, body)
            && matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "ln")
            && minus(&limit)
        {
            let over = Expr::apply(Op::Div, [Expr::real("1"), simplest::paren(args[0].clone())]);
            if self.limit_from(&[side], name, point, &over).is_ok_and(|l| minus(&l)) {
                let turn = Expr::apply(Op::Mult, [Expr::id("π"), Expr::real("1i")]);
                return Ok(Expr::apply(Op::Minus, [turn, Expr::id("∞")]));
            }
        }
        Ok(limit)
    }

    /// The limit from these sides; `undefined` if they differ.
    fn limit_from(
        &mut self,
        from: &[&str],
        name: &Ident,
        point: &Expr,
        body: &Expr,
    ) -> Result<Expr, String> {
        let mut names = Names::default();
        let v = names.name(name);
        let body = names.translate(body)?;
        // At ±∞ there is only one side to come from.
        let places = match input::infinity(point) {
            Some(end) => vec![format!("{v} = {end}")],
            None => {
                let point = names.translate(point)?;
                from.iter()
                    .map(|side| format!("{v} = ({point})::Expression(Integer), \"{side}\""))
                    .collect()
            }
        };
        let mut sides = Vec::new();
        for place in &places {
            let s = self.raw(&format!(
                "(r := limit(({body})::Expression(Integer), {place}); \
                 if r case \"failed\" then output(\"failed\") else \
                 (r2 := r :: OrderedCompletion Expression Integer; \
                 if whatInfinity(r2) = 1 then output(\"inf\") else \
                 if whatInfinity(r2) = -1 then output(\"-inf\") else \
                 output(unparse((retract(r2)@Expression Integer)::InputForm))))"
            ))?;
            sides.push(s.trim().trim_matches('"').to_owned());
        }
        let (left, right) = (&sides[0], &sides[sides.len() - 1]);
        if left == "failed" || right == "failed" {
            return Err("FriCAS findet den Grenzwert nicht.".into());
        }
        if left != right {
            return Ok(Expr::id("undefined"));
        }
        match left.as_str() {
            "inf" => Ok(Expr::id("∞")),
            "-inf" => Ok(Expr::apply(hypatia_model::Op::Neg, [Expr::id("∞")])),
            text => {
                let got = output::parse(text, &names)?;
                Ok(frac::tidy_sum(frac::calculus_tidy(frac::e_below(got))))
            }
        }
    }

    /// An integral up to `∞` or from `−∞`. Mathcad shows `∞` where it grows without end.
    fn improper(&mut self, args: &[Expr]) -> Result<Expr, String> {
        let [lower, upper, body, Expr::Id { name, .. }] = args else {
            return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
        };
        let mut names = Names::default();
        let v = names.name(name);
        let body = names.translate(body)?;
        // FriCAS wants the limits in order.
        let turned = input::infinity(lower) == Some(input::PLUS_INFINITY)
            || input::infinity(upper) == Some(input::MINUS_INFINITY);
        let (lower, upper) = if turned { (upper, lower) } else { (lower, upper) };
        if input::infinity(lower) == input::infinity(upper) {
            return Err("Die Grenzen des Integrals sind gleich.".into());
        }
        let mut bound = |e: &Expr| match input::infinity(e) {
            Some(end) => Ok(end.to_owned()),
            None => names.translate(e).map(|t| {
                format!("(({t})::Expression(Integer))::OrderedCompletion(Expression(Integer))")
            }),
        };
        let (a, b) = (bound(lower)?, bound(upper)?);
        let sign = if turned { "-" } else { "" };
        let s = self.raw(&format!(
            "(r := integrate(({body})::Expression(Integer), {v} = ({a})..({b})); \
             if not (r case f1) then output(\"failed\") else \
             (r2 := {sign}(r.f1); \
             if whatInfinity(r2) = 1 then output(\"inf\") else \
             if whatInfinity(r2) = -1 then output(\"-inf\") else \
             output(unparse((retract(r2)@Expression Integer)::InputForm))))"
        ))?;
        match s.trim().trim_matches('"') {
            "failed" => Err("FriCAS findet das Integral nicht.".into()),
            "inf" => Ok(Expr::id("∞")),
            "-inf" => Ok(Expr::apply(hypatia_model::Op::Neg, [Expr::id("∞")])),
            text => {
                let got = output::parse(text, &names)?;
                Ok(frac::tidy_sum(frac::calculus_tidy(frac::e_below(got))))
            }
        }
    }

    /// One statement, its value as text in FriCAS's input form.
    fn raw(&mut self, statement: &str) -> Result<String, String> {
        if let Some(e) = &self.broken {
            return Err(e.clone());
        }
        let started = match self.process() {
            Ok(p) => Ok(p.ask(statement, TIMEOUT)),
            Err(e) => Err(e),
        };
        let broken = matches!(&started, Ok(Err(e)) if process::crashed(e))
            || matches!(&started, Err(e) if !e.contains("Zeit"));
        let r = started.and_then(|r| r);
        if let Err(e) = &r {
            if broken {
                self.broken = Some(e.clone());
            }
            if broken || e.contains("Zeit") {
                self.process = None;
            }
        }
        r
    }

    /// A polynomial with whole coefficients as its product of factors: `3·(x − 1)·x`. With
    /// `simplify` the factors that are no sums come first: `3·x·(x − 1)`.
    fn factor_polynomial(
        &mut self,
        text: &str,
        names: &Names,
        simplify: bool,
    ) -> Result<Expr, String> {
        // Separate statements: names assigned inside brackets are not known afterwards.
        // Assignments print nothing (so "no answer" is fine here), and only separate lines keep
        // the names for the next statement.
        for (name, f) in [("L", "factors"), ("U", "unit")] {
            match self.raw(&format!("{name} := {f}(factor(({text})::Polynomial(Integer)))")) {
                Err(e) if e.contains("keine Antwort") => {}
                Err(e) => return Err(e),
                // Something was printed: FriCAS complained, so no polynomial.
                Ok(_) => return Err("factor: kein Polynom mit ganzen Koeffizienten.".into()),
            }
        }
        let got = self.raw(
            "output(unparse(convert(concat([[U::Expression(Integer), 0::Expression(Integer)]], \
             [[(L.i).factor::Expression(Integer), (L.i).exponent::Expression(Integer)] \
             for i in 1..#L]))@InputForm))",
        )?;
        let got = output::parse(&got, names)?;
        let Expr::Sequence(items) = got else { return Err("factor: keine Liste".into()) };
        let mut pairs = items.into_iter().map(|p| match p {
            Expr::Sequence(mut pair) if pair.len() == 2 => {
                let e = pair.remove(1);
                Ok((pair.remove(0), e))
            }
            _ => Err("factor: keine Paare".to_owned()),
        });
        let (unit, _) = pairs.next().ok_or("factor: leer")??;
        let mut factors: Vec<(Expr, Expr)> = Vec::new();
        for p in pairs {
            let (f, e) = p?;
            factors.push((frac::tidy_sum(f), e));
        }
        if simplify {
            factors.sort_by_key(|(f, _)| matches!(f, Expr::Apply { op: Op::Plus | Op::Minus, .. }));
        }
        let one = |e: &Expr| matches!(e, Expr::Real(r) if r == "1");
        let mut product: Option<Expr> = None;
        let mut push = |e: Expr| {
            product = Some(match product.take() {
                Some(p) => Expr::apply(Op::Mult, [p, e]),
                None => e,
            });
        };
        let negative = matches!(&unit, Expr::Apply { op: Op::Neg, args } if matches!(args.as_slice(), [Expr::Real(r)] if r == "1"));
        let unit = if negative { Expr::real("1") } else { unit };
        if !one(&unit) {
            push(unit);
        }
        for (f, e) in factors {
            let base = if matches!(f, Expr::Apply { op: Op::Plus | Op::Minus, .. }) {
                Expr::Parens(Box::new(f))
            } else {
                f
            };
            push(if one(&e) { base } else { Expr::apply(Op::Pow, [base, e]) });
        }
        let product = product.unwrap_or_else(|| Expr::real("1"));
        Ok(if negative { Expr::apply(Op::Neg, [Expr::Parens(Box::new(product))]) } else { product })
    }

    fn ask(&mut self, fricas: &str, names: &Names) -> Result<Expr, String> {
        let s = self.raw(&format!("output(unparse(({fricas})::InputForm))"))?;
        let s = s.replace("::AlgebraicNumber()", "");
        output::parse(&s, names)
    }

    /// Solutions for `v`: exactly, then with radicals, then numerically (real roots; then the
    /// second value is true).
    fn solve(&mut self, text: &str, v: &str, names: &Names) -> Result<(Expr, bool), String> {
        let equation = if text.contains('=') { text.to_owned() } else { format!("{text} = 0") };
        // An empty answer from `solve` can also mean "cannot": only after every way failed is
        // it "no solution".
        let mut empty = false;
        let mut last = "FriCAS konnte die Gleichung nicht auflösen.".to_owned();
        for how in ["solve", "radicalSolve"] {
            match self
                .ask(&format!("{how}({equation}, {v})"), names)
                .and_then(|got| solutions(&got, v, names))
            {
                Ok(s) if s.is_empty() => empty = true,
                Ok(s) => return Ok((one_or_list(s), false)),
                Err(e) => last = e,
            }
        }
        // A polynomial in v: its roots as decimals.
        match self.all_roots(&equation, v, DIGITS as usize, 1..=usize::MAX) {
            Ok(Some(all)) if !names.several() && !all.is_empty() => Ok((just(all), true)),
            _ if empty => Err("Keine Lösung gefunden.".into()),
            _ => Err(last),
        }
    }

    /// Solutions in Mathcad's order where that depends on how the equation is written, and complex
    /// ones as Mathcad writes them.
    fn arranged(&mut self, value: Expr, equation: &Expr, decimal: bool) -> Expr {
        let mut all = match value {
            Expr::Sequence(all) => all,
            one => vec![one],
        };
        for e in &mut all {
            if output::solution_order(e) != 0
                && !simplest::has_name(e)
                && let Ok(Some(x)) = self.simplest(e)
            {
                *e = x;
            }
        }
        if decimal {
            // 0, then the other numbers by their size alone, the largest first.
            let zero_or_size = |e: &Expr| plain::with_number(e).map(|r| (r.0 == 0, size(r)));
            if all.iter().all(|e| zero_or_size(e).is_some()) {
                all.sort_by_cached_key(|e| Reverse(zero_or_size(e)));
            } else {
                // The others factor by factor behind them.
                let (mut plain, others): (Vec<Expr>, Vec<Expr>) =
                    all.into_iter().partition(|e| zero_or_size(e).is_some());
                plain.sort_by_cached_key(|e| Reverse(zero_or_size(e)));
                plain.extend(roots::by_factors(others));
                all = plain;
            }
            return just(all);
        }
        let first = roots::written_first(equation);
        let is_first = |e: &Expr| plain::with_number(e).is_some_and(|r| first.contains(&r));
        if first.is_empty() || !all.iter().any(is_first) {
            return just(all);
        }
        let zero = |e: &Expr| plain::with_number(e) == Some((0, 1));
        let mut out: Vec<Expr> = all.iter().filter(|e| zero(e)).cloned().collect();
        for r in &first {
            out.extend(all.iter().find(|e| plain::with_number(e) == Some(*r)).cloned());
        }
        out.extend(all.iter().filter(|e| !zero(e) && !is_first(e)).cloned());
        just(out)
    }

    /// `v` as a decimal with `digits` significant digits, if it is a number.
    fn decimal(&mut self, v: &Expr, names: &mut Names, digits: u32) -> Result<Expr, String> {
        if frac::calls(v, "LambertW") {
            let inner = self.without_lambert(v)?;
            if !frac::calls(&inner, "LambertW") {
                return self.decimal(&inner, names, digits);
            }
        }
        let text = names.translate(v)?;
        // A few more digits than wanted: FriCAS's last one is not always rounded right.
        let s =
            self.raw(&format!("(digits({}); output(convert(numeric({text}))@String))", digits + 8));
        match s {
            Ok(s) if output::is_decimal(&s) => {
                Ok(Expr::Real(output::rounded(&output::decimal(&s), digits as usize)))
            }
            _ if !simplest::has_name(v)
                && (radicals::with_i(v) || roots::number(v).is_some_and(|z| z.im != 0.0)) =>
            {
                Ok(self.complex_decimal(&text, digits)?.unwrap_or_else(|| v.clone()))
            }
            // Not a plain number (it still contains unknowns): keep it exact.
            _ => Ok(v.clone()),
        }
    }
}

/// What `assume` says about a value.
enum Test {
    Whole,
    Real,
    Limit(Op, f64),
}

impl Test {
    fn fits(&self, x: f64) -> bool {
        match self {
            Test::Real => true,
            Test::Whole => (x - x.round()).abs() <= 1e-12 * x.abs().max(1.0),
            Test::Limit(op, limit) => match op {
                Op::Less => x < *limit,
                Op::LessOrEqual => x <= *limit,
                Op::Greater => x > *limit,
                Op::GreaterOrEqual => x >= *limit,
                _ => (x - limit).abs() <= 1e-14 * limit.abs().max(1.0),
            },
        }
    }
}

/// A call the engine does not know.
/// A derivative or an integral by a name that is inside of a call the engine does not know.
fn over_a_call(e: &Expr) -> bool {
    fn known_by(e: &Expr, v: &Ident) -> bool {
        match e {
            Expr::Call { args, .. } => {
                !(is_unknown_call(e) && args.iter().any(|a| system::mentions(a, v)))
                    && args.iter().all(|a| known_by(a, v))
            }
            Expr::Apply { args, .. } => args.iter().all(|a| known_by(a, v)),
            Expr::Parens(a) => known_by(a, v),
            _ => true,
        }
    }
    let args = match e {
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args,
        Expr::Parens(a) => return over_a_call(a),
        _ => return false,
    };
    let own = match e {
        Expr::Apply { op: Op::Derivative | Op::PartDerivative, .. } => {
            args.first().zip(args.get(2))
        }
        Expr::Apply { op: Op::Integral, .. } => args.get(3).zip(args.get(2)),
        _ => None,
    };
    let over = matches!(own, Some((Expr::Id { name, .. }, body)) if !known_by(body, name));
    over || args.iter().any(over_a_call)
}

fn is_unknown_call(e: &Expr) -> bool {
    matches!(e, Expr::Call { func, args } if match func.as_ref() {
        Expr::Id { name, .. } => name.sub.is_some() || !worked_with(&name.base, args.len()),
        // A place of a matrix nobody knows.
        Expr::Apply { op: Op::Index, args } => matches!(args.as_slice(), [Expr::Id { .. }]),
        _ => false,
    })
}

/// Whether there is a function in it.
fn has_wave(e: &Expr) -> bool {
    match e {
        Expr::Call { .. } => true,
        Expr::Parens(a) => has_wave(a),
        Expr::Apply { args, .. } => args.iter().any(has_wave),
        _ => false,
    }
}

fn has_unknown_call(e: &Expr) -> bool {
    is_unknown_call(e)
        || match e {
            Expr::Parens(a) => has_unknown_call(a),
            Expr::Call { args: v, .. }
            | Expr::Apply { args: v, .. }
            | Expr::Sequence(v)
            | Expr::Matrix { items: v, .. } => v.iter().any(has_unknown_call),
            _ => false,
        }
}

fn is_relation(e: &Expr) -> bool {
    inequality::is_inequality(e) || matches!(e, Expr::Apply { op: Op::NotEqual, .. })
}

fn one_or_list(mut items: Vec<Expr>) -> Expr {
    items =
        items.into_iter().map(|e| minus_in_front(output::minus_outside(tidy_roots(e)))).collect();
    items.sort_by_cached_key(|e| {
        (kind_of_solution(e), output::solution_order(e), output::root_taken_off(e))
    });
    just(items)
}

/// Mathcad's order of solutions: 0, names (`b` before `a`), numbers (whole ones, then
/// fractions, the larger first), everything else.
fn kind_of_solution(e: &Expr) -> (u8, Reverse<(String, i64)>) {
    let (kind, name, number) = match e {
        Expr::Id { name, .. } => (1, name.to_string(), 0),
        e => match plain::with_number(e) {
            Some((0, _)) => (0, String::new(), 0),
            // Whole numbers before fractions.
            Some(r) => (if r.1 == 1 { 2 } else { 3 }, String::new(), size(r)),
            None => (4, String::new(), 0),
        },
    };
    (kind, Reverse((name, number)))
}

/// A key that orders fractions by their value, however long they are.
fn size((n, d): plain::Rat) -> i64 {
    let bits = (n as f64 / d as f64).to_bits() as i64;
    bits ^ (((bits >> 63) as u64) >> 1) as i64
}

/// One solution stands alone, several are a list.
fn just(mut items: Vec<Expr>) -> Expr {
    if items.len() == 1 { items.remove(0) } else { Expr::Sequence(items) }
}

/// `(−1)/3` is written `−(1/3)`.
fn minus_in_front(e: Expr) -> Expr {
    if let Expr::Apply { op: Op::Div, args } = &e
        && let [a, b @ Expr::Real(_)] = args.as_slice()
    {
        let above = match a {
            Expr::Real(s) => s.strip_prefix('-').map(Expr::real),
            Expr::Apply { op: Op::Neg, args } if matches!(args[0], Expr::Real(_)) => {
                Some(args[0].clone())
            }
            _ => None,
        };
        if let Some(above) = above {
            return Expr::apply(Op::Neg, [Expr::apply(Op::Div, [above, b.clone()])]);
        }
    }
    e
}

/// The values in FriCAS's `[v = a, v = b]`. An equation not solved for `v` is an error.
fn solutions(got: &Expr, v: &str, names: &Names) -> Result<Vec<Expr>, String> {
    let target = names.ident_of(v);
    let items = match got {
        Expr::Sequence(items) => items.clone(),
        other => vec![other.clone()],
    };
    items
        .into_iter()
        .map(|e| match e {
            Expr::Apply { op: hypatia_model::Op::Equal, args } if args.len() == 2 => {
                match (&args[0], &target) {
                    (Expr::Id { name, .. }, Some(t)) if name == t => Ok(args[1].clone()),
                    _ => Err("FriCAS konnte die Gleichung nicht auflösen.".to_owned()),
                }
            }
            _ => Err("FriCAS konnte die Gleichung nicht auflösen.".to_owned()),
        })
        .collect()
}

impl Fricas {
    /// An integral behind `assume`: its value as without it, if the conditions change nothing there.
    fn after_assume(&mut self, expr: &Expr, task: &Task) -> Option<Expr> {
        let all = match task {
            Task::Assume(_) => std::slice::from_ref(task),
            Task::Then(all) => all.as_slice(),
            _ => return None,
        };
        let (known, rest): (Vec<Task>, Vec<Task>) =
            all.iter().cloned().partition(|t| matches!(t, Task::Assume(_)));
        if known.is_empty() || poles::has_solve(task) {
            return None;
        }
        let conditions: Vec<_> = known.iter().flat_map(poles::conditions).collect();
        let known = self.assumed(&conditions);
        let changes = |e: &Expr| known.applied(e, true) != *e;
        let value = self.worked_out(expr, None, &Task::Simplify).ok()?;
        if changes(&value) || changes(expr) {
            return None;
        }
        match rest.as_slice() {
            [] => Some(value),
            [one] => self.worked_out(expr, None, one).ok(),
            _ => self.worked_out(expr, None, &Task::Then(rest)).ok(),
        }
    }

    /// The integrals of [`ends`], held against adding up.
    fn at_the_ends(&mut self, expr: &Expr, task: &Task) -> Result<Option<Expr>, String> {
        let all = match task {
            Task::Then(all) => all.as_slice(),
            one => std::slice::from_ref(one),
        };
        let (known, rest): (Vec<Task>, Vec<Task>) =
            all.iter().cloned().partition(|t| matches!(t, Task::Assume(_)));
        let conditions = poles::conditions(task);
        let (way, float) = match rest.as_slice() {
            [] | [Task::Simplify] => (ends::Way::Plain, None),
            [Task::SimplifyWord] => (ends::Way::Simplify, None),
            [Task::Expand] => (ends::Way::Expand, None),
            [one @ Task::Float(_)] => (ends::Way::Plain, Some(one)),
            _ => return Ok(None),
        };
        let known = (!known.is_empty()).then_some(conditions.as_slice());
        let Some(found) = ends::integral(expr, known, way) else { return Ok(None) };
        if !poles::holds_up_to(&found.integral, &conditions, &found.edges, &found.alone)? {
            return Ok(None);
        }
        Ok(match float {
            Some(task) => self.floated_at_the_ends(&found, task),
            None => Some(found.value),
        })
    }

    /// The answer to `→`, without a look at the places where an integral has no value.
    fn worked_out(
        &mut self,
        expr: &Expr,
        command: Option<&Expr>,
        task: &Task,
    ) -> Result<Expr, String> {
        if let Some(e) = self.with_i(expr, task) {
            return Ok(e);
        }
        if series::has(expr) {
            return self.around_series(expr, task, &mut |this, e| this.symbolic_once(e, command));
        }
        if rows::has_marks(expr) {
            if matches!(task, Task::Simplify)
                && let Some(e) = rows::plain(expr, false)
            {
                return Ok(e);
            }
            let e = known::without_brackets(rows::without_marks(expr));
            return self.symbolic_once(&e, command);
        }
        if matches!(task, Task::Expand)
            && let Some(e) = quotient::expanded(expr)
        {
            return Ok(e);
        }
        if let Some(r) = self.relation(expr, task) {
            return r;
        }
        let word = matches!(task, Task::SimplifyWord);
        let waves = waves::has_waves_in(expr);
        if matches!(task, Task::Simplify | Task::Expand | Task::SimplifyWord)
            && !(word && waves)
            && let Some(e) = known::rooted(expr, word)
        {
            return Ok(e);
        }
        let keyword = match task {
            Task::Expand => Some(true),
            Task::SimplifyWord => Some(false),
            _ => None,
        };
        if let Expr::Apply { op: Op::Integral, args } = expr
            && matches!(task, Task::Simplify | Task::SimplifyWord | Task::Expand)
            && let Some(e) = spans::of_powers(args, keyword)
                .or_else(|| spans::of_integral(args, keyword.is_none()))
        {
            return Ok(e);
        }
        if word
            && waves
            && let Some(e) = spans::simplified(expr)
        {
            return Ok(e);
        }
        match task {
            Task::Float(_) => {
                // `∫ (sin(x) + cos(x)) dx` up to a name.
                if let Some(e) = waves::value_of_integral(expr)
                    && let Ok(Some(e)) = self.integrals_in_short(expr, &e, false)
                {
                    return self.evaluate(&e, task);
                }
                if poles::up_to_a_name(expr)
                    && let Ok(e) = self.worked_out(expr, None, &Task::Simplify)
                    && !input::has_template(&e)
                {
                    return self.evaluate(&e, task);
                }
                self.evaluate(&known::without_ones(expr), task)
            }
            Task::Simplify if input::has_template(expr) => {
                let shorter = matches!(expr, Expr::Apply { op: Op::Integral, .. })
                    && waves::has_waves_in(expr);
                if !shorter
                    && let Expr::Apply { op: Op::Integral, args } = expr
                    && let [Expr::Placeholder, Expr::Placeholder, f, Expr::Id { name, .. }] =
                        args.as_slice()
                    && let Some(e) = rows::integral_of_waves(f, name)
                {
                    return Ok(e);
                }
                let got = self.evaluate(expr, task)?;
                if let Ok(Some(e)) = self.integrals_in_short(expr, &got, false) {
                    return Ok(e);
                }
                Ok(rows::ordered(known::finished(got)))
            }
            Task::SimplifyWord if waves => self.evaluate(expr, task),
            Task::Simplify | Task::Expand => self.evaluate(expr, task).map(known::finished),
            Task::SimplifyWord | Task::Factor | Task::Substitute(_) => {
                self.evaluate(expr, task).map(rows::ordered)
            }
            _ => self.evaluate(expr, task),
        }
    }
}

impl hypatia_eval::Symbolic for Fricas {
    fn symbolic(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        self.again_after_a_crash(|this| this.symbolic_once(expr, command))
    }

    fn fraction(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        self.again_after_a_crash(|this| this.fraction_once(expr, command))
    }

    fn entry(&mut self, expr: &Expr, how: Entry) -> Result<Expr, String> {
        self.again_after_a_crash(|this| this.entry_once(expr, how))
    }

    fn exact(&self, expr: &Expr) -> Option<Expr> {
        if rows::has_marks(expr) {
            return plain::exact(&rows::without_marks(expr));
        }
        plain::exact(expr)
    }
}

/// How many terms a result can have, or parts inside each other: everything that shows it needs a stack for
/// that, and nobody reads more.
pub const LONGEST: usize = 1000;

/// These call each other, so only the ones above look for a crash.
impl Fricas {
    /// When FriCAS ends in the middle (somebody or something stopped it, or there was no memory), the
    /// formula is worked out once more with a new one. If that ends, too, it is because of the formula.
    fn again_after_a_crash(
        &mut self,
        go: impl Fn(&mut Self) -> Result<Expr, String>,
    ) -> Result<Expr, String> {
        let mut last = String::new();
        for _ in 0..2 {
            let r = go(self);
            let Some(e) = self.broken.take() else {
                return match r {
                    Ok(e) if e.deeper_than(LONGEST) => Err("Das Ergebnis ist zu lang.".into()),
                    r => r,
                };
            };
            // What was made of the answers until then may be wrong.
            self.cache.clear();
            if !process::crashed(&e) {
                return Err(e);
            }
            last = e;
        }
        Err(last)
    }

    fn symbolic_once(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        let task = Task::from_command(command)?;
        if let Some(new) = self.before_integrals(expr, &task)? {
            return if poles::is_answer(&new) {
                Ok(new)
            } else {
                self.symbolic_once(&new, command)
            };
        }
        if !poles::has_integral(expr) {
            return self.worked_out(expr, command, &task);
        }
        if let Some(e) = self.at_the_ends(expr, &task)? {
            return Ok(e);
        }
        let typed = expr;
        let expr = &poles::without_cot(typed, false);
        let found = match self.after_assume(expr, &task) {
            Some(found) => found,
            None => self.worked_out(expr, command, &task)?,
        };
        let mut found = self.before_a_pole(expr, &task, found)?;
        if found == *expr
            && matches!(task, Task::Simplify | Task::SimplifyWord | Task::Expand | Task::Float(_))
            && let Some(e) = self.value_at_the_ends(expr)
            && let Some(e) = poles::settled(expr, &[], &e)
        {
            found = e;
            if matches!(task, Task::Float(_)) {
                found = self.evaluate(&found, &task)?;
            }
        }
        // A rounded value would not stand the comparison.
        if poles::has_solve(&task) || matches!(task, Task::Float(_)) || input::has_decimal(expr) {
            return Ok(found);
        }
        // What is wrong is not shown: the integral stays.
        let value = poles::settled(expr, &poles::conditions(&task), &found);
        if expr != typed && value.as_ref().is_none_or(poles::has_integral) {
            // `1/tan(x)` has no value at π/2.
            let other = poles::without_cot(typed, true);
            let other = self.symbolic_once(&other, command)?;
            return Ok(if poles::has_integral(&other) { typed.clone() } else { other });
        }
        let value = value.unwrap_or_else(|| expr.clone());
        let plain = match &task {
            Task::Simplify | Task::Assume(_) => true,
            Task::Then(all) => all.iter().all(|t| matches!(t, Task::Assume(_))),
            _ => false,
        };
        Ok(ends::with_logarithms(expr, &value).filter(|_| plain).unwrap_or(value))
    }

    fn fraction_once(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        if series::has(expr) {
            let task = Task::from_command(command)?;
            return self.around_series(expr, &task, &mut |this, e| this.fraction_once(e, command));
        }
        if rows::has_marks(expr) {
            return self.fraction_once(&rows::without_marks(expr), command);
        }
        if let Task::Collect(v) = Task::from_command(command)?
            && let Some(e) = quotient::collected(expr, &v)
        {
            return Ok(e);
        }
        let expand = matches!(Task::from_command(command)?, Task::Expand);
        let r = self.symbolic_once(expr, command)?;
        Ok(if expand { r } else { quotient::arranged(r) })
    }

    fn entry_once(&mut self, expr: &Expr, how: Entry) -> Result<Expr, String> {
        if let Some(new) = self.before_integrals(expr, &Task::Simplify)? {
            return if poles::is_answer(&new) { Ok(new) } else { self.entry_once(&new, how) };
        }
        if series::has(expr) {
            return self
                .around_series(expr, &Task::Simplify, &mut |this, e| this.entry_once(e, how));
        }
        if rows::has_marks(expr) {
            if let Some(e) = rows::plain(expr, how != Entry::Alone) {
                return Ok(e);
            }
            return self.entry_once(&rows::without_marks(expr), how);
        }
        if matches!(how, Entry::Plain | Entry::Alone)
            && let Some(e) = self.with_i(expr, &Task::Simplify)
        {
            return Ok(e);
        }
        let done = match how {
            Entry::Plain => known::rooted(expr, false)
                .or_else(|| rows::with_brackets(expr))
                .or_else(|| quotient::entry(expr, true)),
            Entry::Alone => known::rooted(expr, false).or_else(|| quotient::entry(expr, false)),
            Entry::Expanded => plain::expand(expr),
            Entry::Joined => quotient::joined(expr, false).or_else(|| plain::expand(expr)),
            Entry::Nested => quotient::spread(expr).or_else(|| plain::expand(expr)),
            Entry::Power => quotient::spread(expr)
                .or_else(|| known::rooted(expr, false))
                .or_else(|| quotient::entry(expr, true)),
            Entry::Product => quotient::products(expr)
                .or_else(|| known::rooted(expr, false))
                .or_else(|| quotient::entry(expr, true)),
            Entry::Apart => quotient::parts(expr, None),
            Entry::Decimal(n) => quotient::parts(expr, Some(n.clamp(1, DIGITS))),
        };
        if let Some(e) = done {
            return Ok(e);
        }
        if let Entry::Decimal(n) = how {
            return self.evaluate(expr, &Task::Float(Some(n)));
        }
        if !input::has_template(expr)
            && let Some(e) = rows::plain(expr, how != Entry::Alone).or_else(|| plain::tidy(expr))
        {
            return Ok(e);
        }
        self.evaluate(expr, &Task::Simplify).map(in_order)
    }
}

/// The polynomials in an answer of FriCAS in Mathcad's order.
fn in_order(e: Expr) -> Expr {
    if let Some(p) = plain::expand(&e) {
        return p;
    }
    match e {
        Expr::Apply { op: Op::Div, args } => match args.as_slice() {
            [n, d] => plain::fraction(n, d).unwrap_or_else(|| Expr::Apply {
                op: Op::Div,
                args: args.into_iter().map(in_order).collect(),
            }),
            _ => Expr::Apply { op: Op::Div, args },
        },
        Expr::Apply { op: Op::Sqrt, args } => {
            let args = args.into_iter().map(|a| plain::under_root(&a).unwrap_or(a)).collect();
            Expr::Apply { op: Op::Sqrt, args }
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(in_order).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(in_order(*a))),
        e => e,
    }
}

/// Roots in a solution as Mathcad writes them: `√6/2` for `√(3/2)`, `(3·√2)/2` for `3/√2`,
/// `−(3·√5) + 10` for `−3·√5 + 10`.
fn tidy_roots(e: Expr) -> Expr {
    let e = match e {
        Expr::Apply { op: op @ (Op::Plus | Op::Minus | Op::Neg | Op::Div), args } => {
            Expr::Apply { op, args: args.into_iter().map(tidy_roots).collect() }
        }
        e => e,
    };
    let whole = |e: &Expr| -> Option<i64> {
        match e {
            Expr::Real(s) => s.parse().ok(),
            Expr::Apply { op: Op::Neg, args } => match args.as_slice() {
                [Expr::Real(s)] => s.parse::<i64>().ok().map(|v| -v),
                _ => None,
            },
            _ => None,
        }
    };
    // `k·√r / d`, with `k` not zero.
    let build = |k: i64, r: i64, d: i64| {
        let root = Expr::apply(Op::Sqrt, [Expr::real(r.to_string())]);
        let n = match k.unsigned_abs() {
            1 => root,
            k => Expr::apply(Op::Mult, [Expr::real(k.to_string()), root]),
        };
        let n = match (k < 0, &n) {
            (false, _) => n,
            (true, Expr::Apply { op: Op::Mult, .. }) => {
                Expr::apply(Op::Neg, [Expr::Parens(Box::new(n))])
            }
            (true, _) => Expr::apply(Op::Neg, [n]),
        };
        if d == 1 { n } else { Expr::apply(Op::Div, [n, Expr::real(d.to_string())]) }
    };
    let radicand = |e: &Expr| match e {
        Expr::Apply { op: Op::Sqrt, args } => args.first().cloned(),
        _ => None,
    };
    let simple = |e: &Expr| -> Option<Expr> {
        match e {
            Expr::Apply { op: Op::Sqrt, .. } => {
                let Expr::Apply { op: Op::Div, args } = radicand(e)? else { return None };
                let (a, b) = (whole(args.first()?)?, whole(args.get(1)?)?);
                let n = a.checked_mul(b).filter(|n| *n > 0)?;
                let square = (2..1000).take_while(|k| k * k <= n).any(|k| n % (k * k) == 0);
                (!square).then(|| build(1, n, b))
            }
            Expr::Apply { op: Op::Div, args } => {
                let (k, r) = (whole(args.first()?)?, whole(&radicand(args.get(1)?)?)?);
                if k == 0 || r <= 0 {
                    return None;
                }
                let g = (1..=r).rev().find(|g| k % g == 0 && r % g == 0)?;
                Some(build(k / g, r, r / g))
            }
            Expr::Apply { op: Op::Mult, args } => {
                let (k, r) = (whole(args.first()?)?, whole(&radicand(args.get(1)?)?)?);
                (k < 0).then(|| build(k, r, 1))
            }
            // The minus goes over the fraction line.
            Expr::Apply { op: Op::Neg, args } => match args.first()? {
                Expr::Apply { op: Op::Div, args }
                    if radicand(&args[0]).is_some() || matches!(args[0], Expr::Call { .. }) =>
                {
                    Some(Expr::apply(
                        Op::Div,
                        [Expr::apply(Op::Neg, [args[0].clone()]), args[1].clone()],
                    ))
                }
                _ => None,
            },
            _ => None,
        }
    };
    simple(&e).unwrap_or(e)
}

/// The places of an integral with a limit at `±∞`.
fn improper(e: &Expr) -> Option<&[Expr]> {
    match e {
        Expr::Apply { op: Op::Integral, args }
            if args.iter().take(2).any(|a| input::infinity(a).is_some()) =>
        {
            Some(args)
        }
        _ => None,
    }
}

fn has_root(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::NthRoot | Op::Sqrt, .. } => true,
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_root),
        Expr::Parens(a) => has_root(a),
        _ => false,
    }
}

fn has_limit(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: hypatia_model::Op::Limit(_), .. } => true,
        e if improper(e).is_some() => true,
        Expr::Apply { args, .. } => args.iter().any(has_limit),
        Expr::Parens(a) => has_limit(a),
        _ => false,
    }
}
