//! Symbolic evaluation away from the window: a thread of its own works out a copy of the sheet and
//! keeps each answer. The sheet itself is worked out with the answers there are; a formula whose
//! answer is missing waits ([`hypatia_eval::Waiting`]). The same goes for numbers that take long: these
//! are worked out by the threads of [`Kept`].
use crate::{Fricas, plain, process};
use hypatia_eval::{Budget, Entry, Kept, Key, Outcome, Symbolic, evaluate_kept};
use hypatia_model::{Expr, Region, Settings, Worksheet};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// How long an answer that nobody needs any more may still take. FriCAS has to be started again
/// after a stop, and most answers come sooner.
const GRACE: Duration = Duration::from_millis(300);

/// What the window may spend on numbers each time: longer ones are worked out in the background.
const BUDGET: Budget =
    Budget { each: Some(Duration::from_millis(10)), all: Some(Duration::from_millis(30)) };
/// The same while keys come one after the other and the last one had to wait in vain.
const HASTE: Budget =
    Budget { each: Some(Duration::from_millis(3)), all: Some(Duration::from_millis(10)) };
/// Keys that come this close together must not have to queue. A key held down repeats 30 times a second.
const CLOSE: Duration = Duration::from_millis(250);
/// The same for the thread that asks the engine: what the window has not got yet, it does not need.
const QUICK: Budget = Budget { each: BUDGET.each, all: None };
/// So many answers that are not needed any more are kept, in case they are again.
const OLD_ANSWERS: usize = 2000;

/// When a calculation is to be given up.
#[derive(Clone, Default)]
pub struct Stop(Arc<Mutex<Option<Instant>>>);

impl Stop {
    pub fn set(&self, at: Option<Instant>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = at;
    }

    pub fn is_due(&self) -> bool {
        let at = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        at.is_some_and(|at| at <= Instant::now())
    }
}

type Engine = Box<dyn Symbolic + Send>;
/// Makes an engine that watches this `Stop`.
type Make = Box<dyn Fn(Stop) -> Engine + Send + Sync>;
type Wake = Arc<dyn Fn() + Send + Sync>;

struct Answer {
    result: Result<Expr, String>,
    /// The last pass that needed it.
    used: u64,
}

#[derive(Default)]
struct State {
    /// The sheet to work out next.
    job: Option<Worksheet>,
    /// Counts the jobs, also when one is only called off: older ones are given up.
    number: u64,
    busy: bool,
    quit: bool,
    /// The worker has ended.
    gone: bool,
    /// What the engine works on, and since when.
    running: Option<(String, Instant)>,
    stop: Stop,
    answers: HashMap<String, Answer>,
    /// Counts how often the sheet was worked out for the window.
    pass: u64,
    /// Whether there are answers since the sheet was worked out last.
    news: bool,
}

impl State {
    fn answer(&mut self, key: &str) -> Option<Result<Expr, String>> {
        let pass = self.pass;
        self.answers.get_mut(key).map(|a| {
            a.used = pass;
            a.result.clone()
        })
    }

    fn keep(&mut self, key: String, result: Result<Expr, String>) {
        self.answers.insert(key, Answer { result, used: self.pass });
    }

    /// The next pass begins. Answers that nobody needed for the longest time go.
    fn next_pass(&mut self) {
        let mut old: Vec<u64> =
            self.answers.values().map(|a| a.used).filter(|u| *u < self.pass).collect();
        if old.len() > OLD_ANSWERS {
            old.sort_unstable();
            let first = old[old.len() - OLD_ANSWERS / 2];
            self.answers.retain(|_, a| a.used >= first);
        }
        self.pass += 1;
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// The numbers.
    kept: Kept,
}

impl Shared {
    /// End the worker and its engine.
    fn close(&self) {
        let mut s = self.lock();
        (s.quit, s.job) = (true, None);
        s.number += 1;
        s.stop.set(Some(Instant::now()));
        self.changed.notify_all();
        self.kept.close();
        let end = Instant::now() + Duration::from_millis(200);
        while !s.gone && Instant::now() < end {
            let left = end.saturating_duration_since(Instant::now());
            let got = self.changed.wait_timeout(s, left);
            s = got.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn key(kind: &str, expr: &Expr, command: Option<&Expr>) -> String {
    format!("{kind}|{command:?}|{expr:?}")
}

fn is_timeout(r: &Result<Expr, String>) -> bool {
    matches!(r, Err(e) if e.contains("Zeit"))
}

pub struct Background {
    shared: Arc<Shared>,
    wake: Wake,
    /// How long the window may wait for new answers; `None` waits for all of them.
    patience: Option<Duration>,
    /// The questions without an answer, and the numbers that are not there yet.
    open: HashSet<String>,
    slow: HashSet<Key>,
    /// What the worker got last, without results.
    sent: Option<(Vec<Region>, Settings)>,
    waited: Duration,
    /// When something was last waited for that did not come in time.
    in_vain: Option<Instant>,
}

impl Background {
    /// Waits until everything is worked out: for files that are only converted, and for tests.
    pub fn patient() -> Self {
        Self::with(Box::new(|stop| Box::new(Fricas::stopped_by(stop))), None, || {})
    }

    /// Waits no longer than `patience`. `wake` is called, from another thread, when there are answers.
    pub fn new(patience: Duration, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let make: Make = Box::new(|stop| Box::new(Fricas::stopped_by(stop)));
        Self::with(make, Some(patience), wake)
    }

    /// With another engine.
    pub fn with(
        make: Make,
        patience: Option<Duration>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let wake: Wake = Arc::new(wake);
        let w = wake.clone();
        let kept = Kept::new(move || w());
        let shared = Arc::new(Shared { state: Mutex::default(), changed: Condvar::new(), kept });
        {
            let mut all = WORKERS.lock().unwrap_or_else(PoisonError::into_inner);
            all.retain(|w| w.strong_count() > 0);
            all.push(Arc::downgrade(&shared));
        }
        let (s, w) = (shared.clone(), wake.clone());
        std::thread::spawn(move || work(&s, &make, &w));
        let (open, slow) = Default::default();
        Self {
            shared,
            wake,
            patience,
            open,
            slow,
            sent: None,
            waited: Duration::ZERO,
            in_vain: None,
        }
    }

    /// Ask again what had no answer because FriCAS was missing or crashed: it may be there now.
    pub fn try_again(&self) {
        let failed = |a: &Answer| matches!(&a.result, Err(e) if process::is_failure(e));
        self.shared.lock().answers.retain(|_, a| !failed(a));
    }

    /// Whether some answers are missing.
    pub fn waiting(&self) -> bool {
        !(self.open.is_empty() && self.slow.is_empty())
    }

    /// Whether working out the sheet again would show more.
    pub fn news(&self) -> bool {
        let (busy, news) = self.at_work();
        self.waiting() && (news || !busy)
    }

    /// Whether something is being worked out, and whether something new is there.
    fn at_work(&self) -> (bool, bool) {
        let kept = &self.shared.kept;
        let (busy, news) = (kept.busy(), kept.news(false));
        let s = self.shared.lock();
        (busy || s.job.is_some() || s.busy, news || s.news)
    }

    /// How much of the last [`Background::evaluate`] was only waiting for answers.
    pub fn waited(&self) -> Duration {
        self.waited
    }

    /// Call `wake` later.
    pub fn wake_in(&self, time: Duration) {
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            std::thread::sleep(time);
            wake();
        });
    }

    /// Work out the sheet with the answers known, and have the others looked for.
    pub fn evaluate(&mut self, ws: &Worksheet) -> Vec<Outcome> {
        let started = Instant::now();
        self.waited = Duration::ZERO;
        self.shared.kept.next_pass();
        self.shared.lock().next_pass();
        let haste = self.in_vain.take().is_some_and(|at| at.elapsed() < CLOSE);
        let (patience, budget) = match self.patience {
            None => (None, Budget::default()),
            Some(p) if haste => (Some(p / 4), HASTE),
            p => (p, BUDGET),
        };
        let mut again = false;
        loop {
            let looked = Instant::now();
            self.shared.lock().news = false;
            self.shared.kept.news(true);
            let mut known = Known {
                shared: &self.shared,
                open: HashSet::new(),
                slow: HashSet::new(),
                missing: false,
            };
            let (outcomes, numbers) =
                evaluate_kept(ws, Some(&mut known), &self.shared.kept, budget).unwrap_or_default();
            let Known { open, slow, .. } = known;
            // A timeout may be passing trouble: it counts only as long as the formula stays.
            // One that came just now was still open.
            let keep = |k: &String| slow.contains(k) || open.contains(k);
            self.shared.lock().answers.retain(|k, a| !is_timeout(&a.result) || keep(k));
            let keys = numbers.keys();
            let new = open.iter().any(|k| !self.open.contains(k)) || !keys.is_subset(&self.slow);
            (self.open, self.slow) = (open, keys);
            self.shared.kept.want(numbers);
            self.ask(ws, looked);
            if !self.waiting() || patience.is_some() && (again || !new) {
                self.in_vain = (self.waiting() && (new || haste)).then(Instant::now);
                return outcomes;
            }
            again = true;
            let before = Instant::now();
            while self.at_work().0 {
                self.waited = before.elapsed();
                let left = patience.map(|p| p.saturating_sub(started.elapsed()));
                if left == Some(Duration::ZERO) {
                    self.in_vain = Some(Instant::now());
                    return outcomes;
                }
                self.rest(left.unwrap_or(Duration::from_secs(1)));
            }
        }
    }

    /// Wait until one of the threads has something, for so long at most.
    fn rest(&self, time: Duration) {
        // Only one of the two can be waited for.
        let time = match (self.open.is_empty(), self.slow.is_empty()) {
            (true, _) => return self.shared.kept.wait(time),
            (_, true) => time,
            _ => time.min(Duration::from_millis(5)),
        };
        let s = self.shared.lock();
        if s.job.is_some() || s.busy {
            drop(self.shared.changed.wait_timeout(s, time));
        } else {
            drop(s);
            self.shared.kept.wait(time);
        }
    }

    /// Give the worker the sheet, unless it has it, and stop what nobody needs any more.
    fn ask(&mut self, ws: &Worksheet, looked: Instant) {
        let mut s = self.shared.lock();
        if let Some((key, since)) = &s.running {
            if self.open.contains(key) {
                s.stop.set(None);
            } else if *since < looked {
                // Else it may be the next question of a formula whose last answer just came.
                s.stop.set(Some((*since + GRACE).max(looked)));
            }
        }
        if self.open.is_empty() {
            if self.sent.take().is_some() {
                s.number += 1;
                s.job = None;
            }
            return;
        }
        let mut regions = ws.regions.clone();
        // Nothing in the header or footer is worked out.
        regions.retain(|r| r.frame.zone == hypatia_model::Zone::Sheet);
        regions.iter_mut().for_each(Region::forget_results);
        let sheet = Some((regions, ws.settings.clone()));
        // The same sheet again: it is on its way, or was given up halfway.
        if sheet == self.sent && (s.job.is_some() || s.busy) {
            return;
        }
        self.sent = sheet;
        s.number += 1;
        s.job = Some(ws.clone());
        self.shared.changed.notify_all();
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.shared.close();
    }
}

/// Every worker, for [`shut_down`].
static WORKERS: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

/// End all calculations and FriCAS before the program ends: whatever is not dropped until then would
/// leave FriCAS behind, calculating.
pub fn shut_down() {
    let all = std::mem::take(&mut *WORKERS.lock().unwrap_or_else(PoisonError::into_inner));
    all.iter().filter_map(Weak::upgrade).for_each(|s| s.close());
}

/// The answers there are.
struct Known<'a> {
    shared: &'a Shared,
    open: HashSet<String>,
    /// Questions answered with a timeout.
    slow: HashSet<String>,
    missing: bool,
}

impl Known<'_> {
    fn look(&mut self, key: String) -> Result<Expr, String> {
        let answer = self.shared.lock().answer(&key);
        match answer {
            Some(r) => {
                if is_timeout(&r) {
                    self.slow.insert(key);
                }
                r
            }
            None => {
                self.open.insert(key);
                self.missing = true;
                Err("Wird noch berechnet.".into())
            }
        }
    }
}

impl Symbolic for Known<'_> {
    fn symbolic(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        self.look(key("", expr, command))
    }

    fn entry(&mut self, expr: &Expr, how: Entry) -> Result<Expr, String> {
        self.look(key(&format!("{how:?}"), expr, None))
    }

    fn fraction(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        self.look(key("fraction", expr, command))
    }

    fn exact(&self, expr: &Expr) -> Option<Expr> {
        plain::exact(expr)
    }

    fn missing(&mut self) -> bool {
        std::mem::take(&mut self.missing)
    }
}

/// The engine, whose answers are kept for the window.
struct Asked<'a> {
    shared: &'a Shared,
    engine: &'a mut Engine,
    make: &'a Make,
    wake: &'a Wake,
    /// The job this is for.
    number: u64,
    missing: bool,
}

impl Asked<'_> {
    fn ask(
        &mut self,
        key: String,
        f: impl FnOnce(&mut Engine) -> Result<Expr, String>,
    ) -> Result<Expr, String> {
        {
            let mut s = self.shared.lock();
            if let Some(r) = s.answer(&key) {
                return r;
            }
            if s.number != self.number {
                self.missing = true;
                return Err(String::new());
            }
            s.running = Some((key.clone(), Instant::now()));
        }
        let r = f(self.engine);
        let mut s = self.shared.lock();
        s.running = None;
        if s.stop.is_due() {
            // What was found out until then may be wrong: the engine starts anew.
            if !s.quit {
                s.stop = Stop::default();
            }
            *self.engine = (self.make)(s.stop.clone());
            self.missing = true;
            return Err(String::new());
        }
        s.stop.set(None);
        s.keep(key, r.clone());
        s.news = true;
        drop(s);
        self.shared.changed.notify_all();
        (self.wake)();
        r
    }
}

impl Symbolic for Asked<'_> {
    fn symbolic(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        self.ask(key("", expr, command), |e| e.symbolic(expr, command))
    }

    fn entry(&mut self, expr: &Expr, how: Entry) -> Result<Expr, String> {
        self.ask(key(&format!("{how:?}"), expr, None), |e| e.entry(expr, how))
    }

    fn fraction(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        self.ask(key("fraction", expr, command), |e| e.fraction(expr, command))
    }

    fn exact(&self, expr: &Expr) -> Option<Expr> {
        self.engine.exact(expr)
    }

    fn missing(&mut self) -> bool {
        std::mem::take(&mut self.missing)
    }
}

/// The worker: one sheet after the other.
fn work(shared: &Shared, make: &Make, wake: &Wake) {
    let mut engine = make(shared.lock().stop.clone());
    loop {
        let (ws, number) = {
            let mut s = shared.lock();
            loop {
                if s.quit {
                    // Ends FriCAS.
                    drop(engine);
                    s.gone = true;
                    shared.changed.notify_all();
                    return;
                }
                if let Some(ws) = s.job.take() {
                    s.busy = true;
                    break (ws, s.number);
                }
                s = shared.changed.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let mut asked = Asked { shared, engine: &mut engine, make, wake, number, missing: false };
        let done = evaluate_kept(&ws, Some(&mut asked), &shared.kept, QUICK);
        let mut s = shared.lock();
        if done.is_err() {
            // Not again and again.
            if let Some((key, _)) = s.running.take() {
                s.keep(key, Err("Fehler beim symbolischen Rechnen.".into()));
            }
            s.stop = Stop::default();
            engine = make(s.stop.clone());
        }
        s.busy = false;
        drop(s);
        shared.changed.notify_all();
        wake();
    }
}
