//! Slow answers, with an engine that is as slow as a test needs it.
use hypatia_cas::{Background, Stop};
use hypatia_eval::{Outcome, Symbolic, Value, Waiting};
use hypatia_model::{Content, Expr, Frame, Math, MathResult, Op, Region, Worksheet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SHORT: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Log {
    /// Lets the answers with `slow` in them come.
    go: AtomicBool,
    asked: Mutex<Vec<String>>,
    engines: AtomicUsize,
    stopped: AtomicUsize,
    woken: AtomicUsize,
}

/// `x →` is `x`; with `slow` in it only after `go`, `late` is a timeout, `bad` a crash, `absent` has no
/// FriCAS until `go`.
struct Slow(Arc<Log>, Stop);

impl Symbolic for Slow {
    fn symbolic(&mut self, e: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
        let text = e.to_string();
        self.0.asked.lock().unwrap().push(text.clone());
        assert!(!text.contains("bad"), "as wanted by the test");
        if text.contains("late") {
            return Err("Zeitüberschreitung".into());
        }
        if text.contains("absent") && !self.0.go.load(SeqCst) {
            return Err("FriCAS fehlt: bitte installieren".into());
        }
        while text.contains("slow") && !self.0.go.load(SeqCst) {
            if self.1.is_due() {
                self.0.stopped.fetch_add(1, SeqCst);
                // A wrong answer, as when one of several ways is given up.
                return Ok(Expr::real("0"));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(e.clone())
    }
}

fn background(patience: Option<Duration>) -> (Background, Arc<Log>) {
    let log = Arc::new(Log::default());
    let (a, b) = (log.clone(), log.clone());
    let make = move |stop| {
        a.engines.fetch_add(1, SeqCst);
        Box::new(Slow(a.clone(), stop)) as Box<dyn Symbolic + Send>
    };
    let wake = move || {
        b.woken.fetch_add(1, SeqCst);
    };
    (Background::with(Box::new(make), patience, wake), log)
}

fn arrow(name: &str) -> Expr {
    Expr::SymEval { expr: Box::new(Expr::id(name)), command: None, result: None }
}

fn sheet(exprs: impl IntoIterator<Item = Expr>) -> Worksheet {
    let region = |(i, expr)| Region {
        id: i as u32,
        frame: Frame { top: i as f64 * 20.0, ..Frame::default() },
        content: Content::Math(Math {
            expr,
            result: MathResult::default(),
            format: None,
            kept: None,
        }),
    };
    let regions = exprs.into_iter().enumerate().map(region).collect();
    Worksheet { regions, ..Worksheet::default() }
}

fn waiting(out: &[Outcome]) -> Vec<Option<Waiting>> {
    out.iter().map(|o| o.waiting).collect()
}

fn until(what: &str, f: impl Fn() -> bool) {
    let start = Instant::now();
    while !f() {
        // (long, as other tests can keep the computer busy)
        assert!(start.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_slow_answer_comes_when_it_is_there() {
    let (mut b, log) = background(Some(SHORT));
    let ws = sheet([Expr::define(Expr::id("a"), arrow("slow")), arrow("x"), arrow("a")]);
    let start = Instant::now();
    let out = b.evaluate(&ws);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(waiting(&out)[0], Some(Waiting::Answer));
    assert_eq!(waiting(&out)[2], Some(Waiting::Name));
    assert!(b.waiting());
    log.go.store(true, SeqCst);
    until("news", || b.news() && log.woken.load(SeqCst) > 0);
    let start = Instant::now();
    let out = loop {
        let out = b.evaluate(&ws);
        if !b.waiting() {
            break out;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
    };
    assert!(out.iter().all(|o| o.waiting.is_none() && o.filled.is_some()));
    assert!(!b.news());
    // Nothing was worked out twice; `a →` is the same question.
    assert_eq!(*log.asked.lock().unwrap(), ["slow", "x"]);
}

#[test]
fn quick_answers_are_there_at_once() {
    let (mut b, _) = background(Some(Duration::from_secs(10)));
    let out = b.evaluate(&sheet([arrow("x"), arrow("y")]));
    assert_eq!(waiting(&out), [None, None]);
    assert!(!b.waiting() && !b.news());
}

#[test]
fn changing_something_else_does_not_begin_again() {
    let (mut b, log) = background(Some(SHORT));
    b.evaluate(&sheet([arrow("slow")]));
    for i in 0..5 {
        let more = Expr::eval(Expr::real(i.to_string()));
        let out = b.evaluate(&sheet([arrow("slow"), more]));
        assert_eq!(waiting(&out), [Some(Waiting::Answer), None]);
        // Longer than an unneeded answer would have.
        std::thread::sleep(Duration::from_millis(100));
    }
    log.go.store(true, SeqCst);
    until("answer", || b.news());
    assert_eq!((log.stopped.load(SeqCst), log.asked.lock().unwrap().len()), (0, 1));
}

#[test]
fn what_nobody_needs_any_more_is_stopped_and_not_believed() {
    let (mut b, log) = background(Some(SHORT));
    b.evaluate(&sheet([arrow("slow")]));
    let out = b.evaluate(&sheet([arrow("x")]));
    until("stop", || log.stopped.load(SeqCst) == 1);
    drop(out);
    until("the next one", || b.news());
    assert_eq!(waiting(&b.evaluate(&sheet([arrow("x")]))), [None]);
    // Deleted altogether.
    b.evaluate(&sheet([arrow("slow")]));
    assert!(b.evaluate(&sheet([])).is_empty() && !b.waiting());
    until("stop", || log.stopped.load(SeqCst) == 2);
    // The answer given while stopping is not kept.
    let out = b.evaluate(&sheet([arrow("slow")]));
    assert_eq!(waiting(&out), [Some(Waiting::Answer)]);
    assert!(log.engines.load(SeqCst) >= 3);
}

#[test]
fn a_timeout_counts_until_the_formula_is_changed() {
    let (mut b, log) = background(None);
    let late = || log.asked.lock().unwrap().iter().filter(|s| s.contains("late")).count();
    let asks = |b: &mut Background| {
        let out = b.evaluate(&sheet([arrow("late")]));
        assert!(out[0].value.is_err() && out[0].waiting.is_none());
    };
    asks(&mut b);
    asks(&mut b);
    b.evaluate(&sheet([arrow("late"), Expr::eval(Expr::real("1"))]));
    let before = late();
    asks(&mut b);
    assert_eq!(late(), before);
    b.evaluate(&sheet([arrow("x")]));
    asks(&mut b);
    assert!(late() > before);
}

#[test]
fn a_crash_is_an_error_and_the_next_answers_come() {
    let (mut b, _) = background(None);
    let out = b.evaluate(&sheet([arrow("bad"), arrow("x")]));
    assert!(out[0].value.is_err());
    assert_eq!(waiting(&out), [None, None]);
    assert!(out[1].filled.is_some());
}

#[test]
fn closing_stops_the_engine() {
    let (mut b, log) = background(Some(SHORT));
    b.evaluate(&sheet([arrow("slow")]));
    let start = Instant::now();
    drop(b);
    assert!(start.elapsed() < Duration::from_millis(190));
    assert_eq!(log.stopped.load(SeqCst), 1);
}

/// FriCAS was installed while the program runs: the answer is asked for again, but not before F5.
#[test]
fn what_failed_without_fricas_is_tried_again() {
    let (mut b, log) = background(None);
    let ws = sheet([arrow("absent"), arrow("x")]);
    let shown = |b: &mut Background| -> Vec<_> {
        b.evaluate(&ws).iter().map(|o| o.filled.is_some()).collect()
    };
    assert_eq!(shown(&mut b), [false, true]);
    log.go.store(true, SeqCst);
    assert_eq!(shown(&mut b), [false, true]);
    b.try_again();
    assert_eq!(shown(&mut b), [true, true]);
    // What had an answer was not asked for again.
    assert_eq!(*log.asked.lock().unwrap(), ["absent", "x", "absent"]);
}

/// With FriCAS itself: a calculation it cannot finish in time is given up when the formula goes.
#[test]
fn fricas_is_stopped() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let mut b = Background::new(SHORT, || {});
    let power = Expr::apply(
        Op::Pow,
        [
            Expr::Parens(Box::new(["y", "z", "u", "v", "1"].iter().fold(Expr::id("x"), |a, n| {
                Expr::apply(Op::Plus, [a, if *n == "1" { Expr::real(*n) } else { Expr::id(*n) }])
            }))),
            Expr::real("60"),
        ],
    );
    let slow = Expr::SymEval {
        expr: Box::new(power),
        command: Some(Box::new(Expr::id("expand"))),
        result: None,
    };
    assert_eq!(waiting(&b.evaluate(&sheet([slow]))), [Some(Waiting::Answer)]);
    let one = Expr::SymEval {
        expr: Box::new(Expr::apply(Op::Plus, [Expr::id("x"), Expr::id("x")])),
        command: Some(Box::new(Expr::id("factor"))),
        result: None,
    };
    let start = Instant::now();
    let ws = sheet([one]);
    b.evaluate(&ws);
    until("answer", || b.news() || !b.waiting());
    let out = b.evaluate(&ws);
    assert!(out[0].filled.is_some(), "{out:?}");
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
}

/// `Σ_{i=1..n} i·k`: takes long for a large `n`.
fn sum(n: &str, k: &str) -> Expr {
    let from = Expr::apply(Op::Equal, [Expr::id("i"), Expr::real("1")]);
    let body = Expr::apply(Op::Mult, [Expr::id("i"), Expr::id(k)]);
    Expr::apply(Op::Summation, [from, Expr::real(n), body])
}

fn value(o: &Outcome) -> f64 {
    match &o.value {
        Ok(Some(Value::Real(v))) => *v,
        other => panic!("{other:?}"),
    }
}

/// Work out `ws` until nothing is missing.
fn finish(b: &mut Background, ws: &Worksheet) -> Vec<Outcome> {
    let start = Instant::now();
    loop {
        let out = b.evaluate(ws);
        if !b.waiting() {
            return out;
        }
        until("news", || b.news());
        assert!(start.elapsed() < Duration::from_secs(60));
    }
}

const LONG: &str = "3000000";

#[test]
fn a_slow_number_does_not_hold_up_the_others() {
    let (mut b, log) = background(Some(SHORT));
    let two = Expr::define(Expr::id("k"), Expr::real("2"));
    let ws = |more: &str| {
        sheet([
            two.clone(),
            Expr::define(Expr::id("s"), sum(LONG, "k")),
            Expr::eval(Expr::apply(Op::Plus, [Expr::id("s"), Expr::real("1")])),
            Expr::eval(Expr::apply(Op::Plus, [Expr::id("k"), Expr::real(more)])),
        ])
    };
    // On a busy computer the quick one may need longer than the budget, too. Then it comes a moment later.
    let mut at_once = 0;
    let mut quick = |o: &Outcome, want: f64| match o.waiting {
        None => {
            assert_eq!(value(o), want);
            at_once += 1;
        }
        late => assert_eq!(late, Some(Waiting::Answer)),
    };
    let out = b.evaluate(&ws("5"));
    assert_eq!(waiting(&out)[..3], [None, Some(Waiting::Answer), Some(Waiting::Name)]);
    quick(&out[3], 7.0);
    // It goes on while something else is typed: the time it takes is needed once.
    let mut last = 5;
    while b.waiting() {
        last += 1;
        let start = Instant::now();
        let out = b.evaluate(&ws(&last.to_string()));
        quick(&out[3], 2.0 + f64::from(last));
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(5));
        assert!(last < 10_000, "it began again and again");
    }
    assert!(at_once > 0, "the slow one held it up");
    assert!(log.woken.load(SeqCst) > 0);
    let out = finish(&mut b, &ws("1"));
    assert_eq!(waiting(&out), [None; 4]);
    assert_eq!(value(&out[2]), 3_000_000.0 * 3_000_001.0 + 1.0);
    // The same as without a limit of time.
    assert_eq!(out, background(None).0.evaluate(&ws("1")));
}

#[test]
fn a_slow_number_that_nobody_needs_is_given_up() {
    let (mut b, _) = background(Some(SHORT));
    // This would take a quarter of an hour, twice as many as there are threads for.
    let long = |k: usize| Expr::eval(sum("99999999", &format!("{k}")));
    let two = |name: usize| Expr::define(Expr::id(format!("{name}")), Expr::real("2"));
    let slow: Vec<Expr> = (0..8).map(two).chain((0..8).map(long)).collect();
    let out = b.evaluate(&sheet(slow));
    assert_eq!(waiting(&out)[8..], [Some(Waiting::Answer); 8]);
    // Now all threads are free for this one.
    let ws = sheet([two(0), Expr::eval(sum(LONG, "0"))]);
    let start = Instant::now();
    assert_eq!(value(&finish(&mut b, &ws)[1]), 3_000_000.0 * 3_000_001.0);
    assert!(start.elapsed() < Duration::from_secs(30));
}

#[test]
fn many_middling_numbers_are_there_after_a_while() {
    let (mut b, _) = background(Some(SHORT));
    // Each needs the one before.
    let ws = |first: &str| {
        let next = |i: usize| {
            let e = Expr::apply(Op::Div, [sum("20000", &format!("a{i}")), Expr::real("200010000")]);
            Expr::define(Expr::id(format!("a{}", i + 1)), e)
        };
        let start = Expr::define(Expr::id("a0"), Expr::real(first));
        sheet(std::iter::once(start).chain((0..40).map(next)))
    };
    for first in ["1", "3"] {
        let start = Instant::now();
        let out = b.evaluate(&ws(first));
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(out.len() == 41);
        let out = finish(&mut b, &ws(first));
        assert!(out.iter().all(|o| (value(o) - first.parse::<f64>().unwrap()).abs() < 1e-9));
    }
}
