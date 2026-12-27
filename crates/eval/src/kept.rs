//! Results kept from one calculation of a sheet to the next, by what they depend on: the formula and
//! the values of the names in it. What takes longer than the window can wait is worked out by threads
//! of its own and is there the next time.
use crate::expr::{Func, Scope, UserFn, eval};
use crate::locate::Place;
use crate::sheet::{STACK_BYTES, run_located};
use crate::{Error, PlotOutcome, Value};
use hypatia_model::{AxisName, Expr, Ident, Plot};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// So many slow formulas are worked out at the same time.
const THREADS: usize = 4;
/// More than this is not kept for formulas that are not in the sheet any more, in bytes and in number.
const MOST_BYTES: usize = 64 << 20;
const MOST: usize = 5000;

/// How long working out a sheet may take where somebody waits for it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Budget {
    /// For one formula; what takes longer is left open.
    pub each: Option<Duration>,
    /// For all formulas together that were not known yet.
    pub all: Option<Duration>,
}

/// What a result depends on, as a number of 128 bits.
pub type Key = u128;

/// Two multiplications for each word: quick also for large matrices, and long enough that different
/// formulas never get the same key by chance.
#[derive(Clone, Copy)]
struct Mixer(u64, u64);

impl Mixer {
    fn new() -> Self {
        Self(0x9e37_79b9_7f4a_7c15, 0xc2b2_ae3d_27d4_eb4f)
    }

    fn key(self) -> Key {
        let mut m = self;
        m.write_u64(0x1656_67b1_9e37_79f9);
        u128::from(m.0) << 64 | u128::from(m.1)
    }
}

impl Hasher for Mixer {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..c.len()].copy_from_slice(c);
            self.write_u64(u64::from_le_bytes(word));
        }
        self.write_u64(bytes.len() as u64);
    }

    fn write_u64(&mut self, v: u64) {
        let fold = |a: u64, b: u64| {
            let p = u128::from(a) * u128::from(b);
            (p >> 64) as u64 ^ p as u64
        };
        self.0 = fold(self.0 ^ v, 0xa076_1d64_78bd_642f).wrapping_add(self.1);
        self.1 = fold(self.1 ^ v.rotate_left(32), 0xe703_7ed1_a0b4_28db) ^ self.0.rotate_left(17);
    }

    fn write_u8(&mut self, v: u8) {
        self.write_u64(v.into());
    }

    fn write_u32(&mut self, v: u32) {
        self.write_u64(v.into());
    }

    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }

    fn finish(&self) -> u64 {
        self.0 ^ self.1
    }
}

/// The key of a function, worked out when it is first needed. It says nothing new about the function.
#[derive(Debug, Default)]
pub struct Stamp(std::sync::OnceLock<Key>);

impl PartialEq for Stamp {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

fn hash_value(v: &Value, h: &mut Mixer) {
    std::mem::discriminant(v).hash(h);
    let all = |v: &[f64], h: &mut Mixer| {
        h.write_usize(v.len());
        v.iter().for_each(|x| h.write_u64(x.to_bits()));
    };
    match v {
        Value::Real(x) => h.write_u64(x.to_bits()),
        Value::Complex(z) => all(&[z.re, z.im], h),
        Value::Str(s) => s.hash(h),
        Value::Func(Func::Builtin(b)) => b.name.hash(h),
        Value::Func(Func::User(f)) => {
            let key = *f.stamp.0.get_or_init(|| {
                let mut h = Mixer::new();
                (&f.name, &f.params).hash(&mut h);
                hash_with_values(&[&f.body], &f.scope, &mut h);
                h.key()
            });
            (key as u64, (key >> 64) as u64).hash(h);
        }
        Value::Matrix(m) => {
            (m.rows, m.cols).hash(h);
            all(&m.data, h);
        }
        Value::Nested(m) => {
            (m.rows, m.cols).hash(h);
            m.items.iter().for_each(|v| hash_value(v, h));
        }
        Value::Range(v) => all(v, h),
    }
}

/// `all`, and what the names in it stand for.
fn hash_with_values(all: &[&Expr], scope: &Scope, h: &mut Mixer) {
    let mut names = vec![];
    for e in all {
        e.hash(h);
        idents(e, &mut names);
    }
    for v in names.into_iter().map(|n| scope.get(n)).chain([scope.get(&origin_name())]) {
        match v {
            Some(v) => hash_value(v, h),
            None => h.write_u64(0),
        }
    }
}

/// A key for something made from a value and `more`.
pub fn key(v: Option<&Value>, more: impl Hash) -> Key {
    let mut h = Mixer::new();
    more.hash(&mut h);
    v.iter().for_each(|v| hash_value(v, &mut h));
    h.key()
}

fn origin_name() -> Ident {
    Ident { base: "ORIGIN".into(), sub: None }
}

/// Every name in `e`, wherever it is.
fn idents<'a>(e: &'a Expr, out: &mut Vec<&'a Ident>) {
    match e {
        Expr::Id { name, .. } => {
            if !out.contains(&name) {
                out.push(name);
            }
        }
        Expr::Parens(a) => idents(a, out),
        Expr::Define { lhs, rhs, .. } => {
            idents(lhs, out);
            idents(rhs, out);
        }
        Expr::Eval { expr, unit } => {
            idents(expr, out);
            unit.iter().for_each(|u| idents(u, out));
        }
        Expr::SymEval { expr, command, result } => {
            idents(expr, out);
            command.iter().chain(result).for_each(|e| idents(e, out));
        }
        Expr::Call { func, args } => {
            idents(func, out);
            args.iter().for_each(|a| idents(a, out));
        }
        Expr::Apply { args: all, .. }
        | Expr::Sequence(all)
        | Expr::Stack(all)
        | Expr::Matrix { items: all, .. } => all.iter().for_each(|a| idents(a, out)),
        Expr::Real(_) | Expr::Str(_) | Expr::Placeholder | Expr::Raw(_) => {}
    }
}

/// Of `scope` what the names in `all` stand for. Working out a formula copies its scope often.
pub(crate) fn needed(all: &[&Expr], scope: &Scope) -> Scope {
    let mut names = vec![];
    all.iter().for_each(|e| idents(e, &mut names));
    let origin = origin_name();
    names.push(&origin);
    names.into_iter().filter_map(|n| Some((n.clone(), scope.get(n)?.clone()))).collect()
}

/// All formulas of a plot.
fn formulas(p: &Plot) -> Vec<&Expr> {
    let mut all = vec![];
    for a in [&p.x, &p.y] {
        all.extend(a.names.iter().flat_map(|AxisName { expr, unit }| [expr, unit]));
        all.extend([&a.start, &a.second, &a.end].into_iter().flatten());
        all.extend(a.markers.iter().filter_map(|m| m.expr.as_ref()));
    }
    all
}

enum What {
    /// A whole formula, with what it defines.
    Statement(Expr),
    /// Without the points it had before.
    Plot(Box<Plot>),
    /// A part of a formula with `→`.
    Value(Expr),
}

struct Task {
    what: What,
    scope: Scope,
}

type Located = Result<Option<Value>, (Error, Place)>;

enum Done {
    Statement {
        value: Located,
        /// What the formula defines, and its value below the formula.
        defines: Option<(Ident, Option<Value>)>,
    },
    Plot(PlotOutcome),
    Value(Option<Value>),
}

impl Task {
    fn run(&self) -> Done {
        match &self.what {
            What::Statement(e) => {
                let mut scope = self.scope.clone();
                let value = run_located(e, &mut scope);
                let name = crate::sheet::changed_name(e);
                Done::Statement { value, defines: name.map(|n| (n.clone(), scope.remove(n))) }
            }
            What::Plot(p) => Done::Plot(crate::eval_plot(p, &self.scope)),
            What::Value(e) => Done::Value(eval(e, &self.scope, 0).ok()),
        }
    }
}

fn bytes_of(v: &Value) -> usize {
    16 + match v {
        Value::Matrix(m) => 8 * m.data.len(),
        Value::Range(v) => 8 * v.len(),
        Value::Nested(m) => m.items.iter().map(bytes_of).sum(),
        Value::Str(s) => s.len(),
        _ => 16,
    }
}

impl Done {
    fn bytes(&self) -> usize {
        200 + match self {
            Done::Statement { value, defines } => {
                value.iter().flatten().map(bytes_of).sum::<usize>()
                    + defines.iter().filter_map(|d| d.1.as_ref()).map(bytes_of).sum::<usize>()
            }
            Done::Plot(p) => p.traces.iter().flatten().map(|t| 8 * (t.x.len() + t.y.len())).sum(),
            Done::Value(v) => v.iter().map(bytes_of).sum(),
        }
    }
}

struct Entry {
    done: Arc<Done>,
    bytes: usize,
    /// When it was needed last, see [`State::pass`].
    used: u64,
}

#[derive(Default)]
struct State {
    done: HashMap<Key, Entry>,
    bytes: usize,
    /// Counts how often the sheet was worked out.
    pass: u64,
    queue: VecDeque<(Key, Arc<Task>)>,
    /// What the threads are at, and how each is told to give up.
    running: HashMap<Key, Arc<AtomicBool>>,
    threads: usize,
    news: bool,
    quit: bool,
}

impl State {
    fn keep(&mut self, key: Key, done: Arc<Done>) {
        let bytes = done.bytes();
        self.bytes += bytes;
        if let Some(old) = self.done.insert(key, Entry { done, bytes, used: self.pass }) {
            self.bytes -= old.bytes;
        }
    }

    /// Forget what was not needed for the longest time, if it is too much.
    fn tidy(&mut self) {
        let now = self.pass;
        let mut old: Vec<(u64, Key)> =
            self.done.iter().filter(|(_, e)| e.used < now).map(|(k, e)| (e.used, *k)).collect();
        let spare: usize = old.iter().map(|(_, k)| self.done[k].bytes).sum();
        if old.len() <= MOST && spare <= MOST_BYTES {
            return;
        }
        old.sort_unstable();
        let (mut count, mut spare) = (old.len(), spare);
        for (_, k) in old {
            if count <= MOST / 2 && spare <= MOST_BYTES / 2 {
                break;
            }
            if let Some(e) = self.done.remove(&k) {
                self.bytes -= e.bytes;
                spare -= e.bytes;
            }
            count -= 1;
        }
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The results of a sheet and the threads that work out slow ones.
pub struct Kept(Arc<Shared>);

/// What was left open, see [`Budget`].
#[derive(Default)]
pub struct Open(Vec<(Key, Arc<Task>)>);

impl Open {
    pub fn keys(&self) -> HashSet<Key> {
        self.0.iter().map(|(k, _)| *k).collect()
    }
}

impl Kept {
    /// `wake` is called from another thread when something slow is there.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (state, changed) = (Mutex::default(), Condvar::new());
        Self(Arc::new(Shared { state, changed, wake: Box::new(wake) }))
    }

    /// The sheet is worked out once more: results that nobody has needed for long can go.
    pub fn next_pass(&self) {
        let mut s = self.0.lock();
        s.tidy();
        s.pass += 1;
    }

    /// Have `open` worked out by the threads, and nothing else any more.
    pub fn want(&self, open: Open) {
        let mut s = self.0.lock();
        for (k, stop) in &s.running {
            if !open.0.iter().any(|(o, _)| o == k) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        let missing =
            |(k, _): &(Key, Arc<Task>)| !s.done.contains_key(k) && !s.running.contains_key(k);
        s.queue = open.0.into_iter().filter(missing).collect();
        while s.threads < s.queue.len().min(THREADS) && !s.quit {
            let shared = self.0.clone();
            let thread = std::thread::Builder::new().stack_size(STACK_BYTES);
            if thread.spawn(move || work(&shared)).is_err() {
                break;
            }
            s.threads += 1;
        }
        self.0.changed.notify_all();
    }

    pub fn busy(&self) -> bool {
        let s = self.0.lock();
        !s.queue.is_empty() || s.running.values().any(|stop| !stop.load(Ordering::Relaxed))
    }

    /// Whether there are results since this was last asked with `forget`.
    pub fn news(&self, forget: bool) -> bool {
        let mut s = self.0.lock();
        let news = s.news;
        s.news &= !forget;
        news
    }

    /// Wait until there is a new result, for so long at most.
    pub fn wait(&self, time: Duration) {
        let s = self.0.lock();
        if !s.news && (!s.queue.is_empty() || !s.running.is_empty()) {
            drop(self.0.changed.wait_timeout(s, time));
        }
    }

    /// End the threads.
    pub fn close(&self) {
        let mut s = self.0.lock();
        s.quit = true;
        s.queue.clear();
        s.running.values().for_each(|stop| stop.store(true, Ordering::Relaxed));
        self.0.changed.notify_all();
    }
}

/// A thread for slow formulas: one after the other, then a while for more.
fn work(shared: &Shared) {
    loop {
        let (key, task, stop) = {
            let mut s = shared.lock();
            let mut waited = false;
            loop {
                if let Some((key, task)) = s.queue.pop_front().filter(|_| !s.quit) {
                    let stop = Arc::new(AtomicBool::new(false));
                    s.running.insert(key, stop.clone());
                    break (key, task, stop);
                }
                if s.quit || waited {
                    s.threads -= 1;
                    return;
                }
                let got = shared.changed.wait_timeout(s, Duration::from_secs(5));
                let (again, time) = got.unwrap_or_else(PoisonError::into_inner);
                (s, waited) = (again, time.timed_out());
            }
        };
        let done = limited(None, Some(stop), || task.run_safely());
        let mut s = shared.lock();
        s.running.remove(&key);
        // One that was stopped and is wanted again meanwhile is asked for again.
        if let Some(done) = done {
            s.keep(key, Arc::new(done));
        }
        s.news = true;
        drop(s);
        shared.changed.notify_all();
        (shared.wake)();
    }
}

impl Task {
    /// A fault of the program in one formula is an error there, and does not end the whole sheet.
    fn run_safely(&self) -> Done {
        let work = std::panic::AssertUnwindSafe(|| self.run());
        std::panic::catch_unwind(work).unwrap_or_else(|_| self.failed())
    }

    fn failed(&self) -> Done {
        let error = Error::Unsupported("Fehler beim Rechnen");
        match &self.what {
            What::Statement(e) => Done::Statement {
                value: Err((error, vec![vec![]])),
                defines: crate::sheet::changed_name(e).map(|n| (n.clone(), None)),
            },
            What::Plot(p) => {
                let empty = crate::eval_plot(&Plot::empty(), &Scope::new());
                let traces = p.traces.iter().map(|_| Err(error.clone())).collect();
                Done::Plot(PlotOutcome { traces, failed: true, ..empty })
            }
            What::Value(_) => Done::Value(None),
        }
    }
}

/// Between two looks at the clock.
const STEPS: u32 = 64;
/// The calculation was given up: nothing it still says is right.
const OVER: u32 = u32::MAX;

struct Limit {
    until: Option<Instant>,
    stop: Option<Arc<AtomicBool>>,
}

thread_local! {
    static LEFT: Cell<u32> = const { Cell::new(0) };
    static LIMIT: RefCell<Option<Limit>> = const { RefCell::new(None) };
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

/// Whether the calculation of this thread is to end, because it takes too long or nobody needs it.
/// Asked with every step. What comes out then is thrown away, so that it may be anything.
#[inline]
pub(crate) fn given_up() -> bool {
    match LEFT.get() {
        OVER => true,
        0 => look_at_the_clock(),
        n => {
            LEFT.set(n - 1);
            false
        }
    }
}

/// The same before a longer step, like a row of a large matrix.
pub(crate) fn given_up_now() -> bool {
    LEFT.get() == OVER || look_at_the_clock()
}

#[cold]
fn look_at_the_clock() -> bool {
    let over = LIMIT.with_borrow(|l| {
        l.as_ref().is_some_and(|l| {
            l.until.is_some_and(|at| at <= Instant::now())
                || l.stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed))
        })
    });
    LEFT.set(if over { OVER } else { STEPS });
    over
}

/// `f` with a limit; `None` if it was reached.
fn limited<T>(
    until: Option<Instant>,
    stop: Option<Arc<AtomicBool>>,
    f: impl FnOnce() -> T,
) -> Option<T> {
    LIMIT.set(Some(Limit { until, stop }));
    LEFT.set(0);
    let done = f();
    let over = LEFT.replace(0) == OVER;
    LIMIT.set(None);
    (!over).then_some(done)
}

/// Working out a sheet, on this thread.
struct Session {
    shared: Arc<Shared>,
    budget: Budget,
    open: Vec<(Key, Arc<Task>)>,
    missing: bool,
}

/// Work out a sheet with `f` on this thread, with the results in `kept`.
pub(crate) fn with<T>(kept: &Kept, budget: Budget, f: impl FnOnce() -> T) -> (T, Open) {
    let session = Session { shared: kept.0.clone(), budget, open: vec![], missing: false };
    SESSION.set(Some(session));
    let done = f();
    (done, Open(SESSION.take().map_or(vec![], |s| s.open)))
}

/// Whether something was left open since this was last asked.
pub(crate) fn missing() -> bool {
    SESSION.with_borrow_mut(|s| s.as_mut().is_some_and(|s| std::mem::take(&mut s.missing)))
}

/// The result of a task, kept or worked out now; `None` if it takes too long.
fn result(
    kind: u8,
    all: &[&Expr],
    more: impl Hash,
    scope: &Scope,
    what: impl FnOnce() -> What,
) -> Option<Arc<Done>> {
    let task = |what: What| Task { what, scope: needed(all, scope) };
    let session = SESSION.with_borrow(|s| s.as_ref().map(|s| (s.shared.clone(), s.budget)));
    let Some((shared, budget)) = session else { return Some(Arc::new(task(what()).run())) };
    let mut h = Mixer::new();
    h.write_u8(kind);
    more.hash(&mut h);
    hash_with_values(all, scope, &mut h);
    let key = h.key();
    let mut slow = {
        let mut s = shared.lock();
        let pass = s.pass;
        if let Some(e) = s.done.get_mut(&key) {
            e.used = pass;
            return Some(e.done.clone());
        }
        s.running.contains_key(&key) || s.queue.iter().any(|(k, _)| *k == key)
    };
    let task = Arc::new(task(what()));
    let most = [budget.each, budget.all].into_iter().flatten().min();
    slow |= most.is_some_and(|d| d.is_zero());
    if !slow {
        let start = Instant::now();
        let done = match most {
            Some(most) => limited(Some(start + most), None, || task.run_safely()),
            None => Some(task.run_safely()),
        };
        if let Some(all) = budget.all {
            let left = Some(all.saturating_sub(start.elapsed()));
            SESSION.with_borrow_mut(|s| s.iter_mut().for_each(|s| s.budget.all = left));
        }
        if let Some(done) = done {
            let done = Arc::new(done);
            shared.lock().keep(key, done.clone());
            return Some(done);
        }
    }
    SESSION.with_borrow_mut(|s| {
        if let Some(s) = s {
            s.missing = true;
            s.open.push((key, task));
        }
    });
    None
}

/// [`run_located`]; `None` if it is not known yet, `scope` is then as it was.
pub(crate) fn statement(e: &Expr, scope: &mut Scope) -> Option<Located> {
    // Written down only, or `clear`.
    if !matches!(e, Expr::Define { .. } | Expr::Eval { .. } | Expr::SymEval { .. }) {
        return Some(run_located(e, scope));
    }
    match &*result(0, &[e], (), scope, || What::Statement(e.clone()))? {
        Done::Statement { value, defines } => {
            match defines {
                Some((name, Some(v))) => scope.insert(name.clone(), v.clone()),
                Some((name, None)) => scope.remove(name),
                None => None,
            };
            Some(value.clone())
        }
        _ => None,
    }
}

/// [`crate::eval_plot`]; `None` if it is not known yet.
pub(crate) fn plot(p: &Plot, scope: &Scope) -> Option<PlotOutcome> {
    let shape = |log: bool, a: &hypatia_model::Axis| {
        let markers: Vec<_> = a
            .markers
            .iter()
            .map(|m| m.value.filter(|_| m.expr.is_none()).map(f64::to_bits))
            .collect();
        let limits = [&a.start, &a.second, &a.end].map(Option::is_some);
        (log, a.names.len(), markers, limits)
    };
    let points: Vec<u32> = p.traces.iter().map(|t| t.points).collect();
    let more = (points, shape(p.x.log, &p.x), shape(p.y.log, &p.y));
    let bare = || {
        let mut p = p.clone();
        p.traces.iter_mut().for_each(|t| t.data = None);
        What::Plot(Box::new(p))
    };
    match &*result(1, &formulas(p), more, scope, bare)? {
        Done::Plot(o) => Some(o.clone()),
        _ => None,
    }
}

/// The value of a part of a formula, `None` also if it is not known yet ([`missing`] says so).
pub(crate) fn value(e: &Expr, scope: &Scope) -> Option<Value> {
    match &*result(2, &[e], (), scope, || What::Value(e.clone()))? {
        Done::Value(v) => v.clone(),
        _ => None,
    }
}

impl UserFn {
    /// A function that knows the names in its body as they are now.
    pub(crate) fn new(name: Ident, params: Vec<Ident>, body: Expr, scope: &Scope) -> Self {
        let scope = needed(&[&body], scope);
        Self { name, params, body, scope, stamp: Stamp::default() }
    }
}
