//! What kind of name each name of a formula is, which decides how it looks.
//!
//! Mathcad finds this out when it calculates a formula: `e` and `π` become constants (green), the
//! functions it has built in become functions (upright), everything else, also a name the sheet has
//! given another meaning, is a variable (italic). A formula that is not calculated (one without `=`, `:=` or
//! `→`, or with an error) has no labels, so `sin(3)` alone is italic. Labels of this kind are
//! `contextual`; one the user has given a name on purpose is not and stays.

use hypatia_model::{Expr, Ident, Label, Op};

use crate::is_builtin;

/// Whether a name is one of the constants Mathcad draws in green.
fn is_constant(name: &Ident) -> bool {
    name.sub.is_none() && matches!(name.base.as_str(), "e" | "π" | "∞")
}

/// Functions which only occur with `→`.
fn is_symbolic(name: &Ident) -> bool {
    matches!(name.base.as_str(), "Δ" | "Psi" | "Zeta")
}

/// Names with a meaning of their own, which a sheet may set: bold, also where it does.
fn is_system(name: &Ident) -> bool {
    let all = ["ORIGIN", "TOL", "CTOL", "CWD", "PRNPRECISION", "PRNCOLWIDTH"];
    name.sub.is_none() && all.contains(&name.base.as_str())
}

fn system() -> Label {
    Label::Other("SYSTEM".into())
}

/// Whether calculating gives this label.
fn is_given(l: &Label) -> bool {
    matches!(l, Label::Function | Label::Constant | Label::Variable) || *l == system()
}

/// The name a definition defines, with its place in the formula: `f` of `f(x) := …`, `v` of `v[1] := …`.
pub fn defined(e: &Expr) -> Option<(&Ident, Vec<usize>)> {
    let Expr::Define { lhs, .. } = e else { return None };
    let (mut e, mut path) = (&**lhs, vec![0]);
    loop {
        match e {
            Expr::Id { name, .. } => return Some((name, path)),
            Expr::Call { func, .. } => e = func,
            Expr::Apply { op: Op::Index | Op::Column | Op::Row, args } => e = args.first()?,
            _ => return None,
        }
        path.push(0);
    }
}

/// `e` with the labels its names have after calculating, where the sheet has defined the names
/// `taken` further up. Without them if it is not `calculated` or there is nothing to calculate.
pub fn labelled(e: &Expr, taken: &[Ident], calculated: bool) -> Expr {
    let asks = matches!(e, Expr::Define { .. } | Expr::Eval { .. } | Expr::SymEval { .. });
    if calculated && asks { label(e, &[taken]) } else { plain(e) }
}

/// The same for an expression of a plot, which is calculated without an `=`.
pub fn labelled_part(e: &Expr, taken: &[Ident]) -> Expr {
    label(e, &[taken])
}

fn plain(e: &Expr) -> Expr {
    map(e, &mut |e| match e {
        Expr::Id { name, label: Some(l), contextual: true } if is_given(l) => {
            Expr::Id { name: name.clone(), label: None, contextual: false }
        }
        e => plain(e),
    })
}

/// `taken` are the names of the sheet, of the parameters and of the variables of operators around `e`.
fn label(e: &Expr, taken: &[&[Ident]]) -> Expr {
    let own = |name: &Ident| taken.iter().any(|t| t.contains(name));
    let with = |e: &Expr, names: &[Ident]| {
        let mut all = taken.to_vec();
        all.push(names);
        label(e, &all)
    };
    let ids = |all: &[Expr]| -> Vec<Ident> {
        let names = all.iter().filter_map(|e| match e {
            Expr::Id { name, .. } => Some(name.clone()),
            _ => None,
        });
        names.collect()
    };
    match e {
        Expr::Id { name, label: old, contextual }
            if old.as_ref().is_none_or(|l| *contextual && is_given(l)) =>
        {
            let new = if is_system(name) {
                system()
            } else if own(name) {
                Label::Variable
            } else if is_constant(name) {
                Label::Constant
            } else if name.sub.is_none() && (is_builtin(&name.base) || is_symbolic(name)) {
                Label::Function
            } else if old.is_some() {
                Label::Variable
            } else {
                return e.clone();
            };
            Expr::Id { name: name.clone(), label: Some(new), contextual: true }
        }
        // What is defined is a variable, also where it was something else before.
        Expr::Define { lhs, rhs, global } => {
            let params = match &**lhs {
                Expr::Call { func, args } if !hypatia_model::is_index(func) => ids(args),
                _ => vec![],
            };
            // An index is worked out, so its names are like any others.
            let left = match &**lhs {
                Expr::Call { func, args } if hypatia_model::is_index(func) => Expr::call(
                    plain(func),
                    args.iter().map(|a| label(a, taken)).collect::<Vec<_>>(),
                ),
                lhs => plain(lhs),
            };
            let left = match defined(e) {
                Some((name, path)) => as_variable(left, name, &path[1..]),
                None => left,
            };
            let (lhs, rhs) = (Box::new(left), Box::new(with(rhs, &params)));
            Expr::Define { lhs, rhs, global: *global }
        }
        Expr::Apply { op, args } if hypatia_model::has_variable(*op) => {
            let place = if *op == Op::Integral { 3 } else { 0 };
            let var = match args.get(place) {
                Some(Expr::Apply { op: Op::Equal, args }) => &args[..1],
                Some(Expr::Define { lhs, .. }) => std::slice::from_ref(&**lhs),
                Some(e) => std::slice::from_ref(e),
                None => &[],
            };
            let var = ids(var);
            Expr::apply(*op, args.iter().map(|a| with(a, &var)).collect::<Vec<_>>())
        }
        Expr::Eval { expr, unit } => {
            Expr::Eval { expr: Box::new(label(expr, taken)), unit: unit.clone() }
        }
        Expr::SymEval { expr, command, result } => Expr::SymEval {
            expr: Box::new(label(expr, taken)),
            command: command.clone(),
            result: result.as_deref().map(|r| Box::new(label(r, taken))),
        },
        e => map(e, &mut |e| label(e, taken)),
    }
}

/// `e` with the name at `path` labelled as the variable it is there.
fn as_variable(e: Expr, name: &Ident, path: &[usize]) -> Expr {
    match (e, path) {
        (Expr::Id { .. }, _) => {
            let label = if is_system(name) { system() } else { Label::Variable };
            Expr::Id { name: name.clone(), label: Some(label), contextual: false }
        }
        (Expr::Call { func, args }, [_, rest @ ..]) => {
            Expr::call(as_variable(*func, name, rest), args)
        }
        (Expr::Apply { op, mut args }, [i, rest @ ..]) => {
            if let Some(a) = args.get_mut(*i) {
                *a = as_variable(std::mem::replace(a, Expr::Placeholder), name, rest);
            }
            Expr::apply(op, args)
        }
        (e, _) => e,
    }
}

/// `f` of a name, or of all the parts of anything else.
fn map(e: &Expr, f: &mut dyn FnMut(&Expr) -> Expr) -> Expr {
    let mut all = |items: &[Expr]| items.iter().map(&mut *f).collect::<Vec<_>>();
    match e {
        Expr::Apply { op, args } => Expr::apply(*op, all(args)),
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items) }
        }
        Expr::Sequence(items) => Expr::Sequence(all(items)),
        Expr::Stack(lines) => Expr::Stack(all(lines)),
        Expr::Call { func, args } => {
            let args = all(args);
            Expr::call(f(func), args)
        }
        Expr::Parens(a) => Expr::Parens(Box::new(f(a))),
        Expr::Define { lhs, rhs, global } => {
            Expr::Define { lhs: Box::new(f(lhs)), rhs: Box::new(f(rhs)), global: *global }
        }
        Expr::Eval { expr, unit } => Expr::Eval { expr: Box::new(f(expr)), unit: unit.clone() },
        Expr::SymEval { expr, command, result } => Expr::SymEval {
            expr: Box::new(f(expr)),
            command: command.clone(),
            result: result.as_deref().map(|r| Box::new(f(r))),
        },
        e => e.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(f: &str, x: Expr) -> Expr {
        let label = Some(Label::Function);
        Expr::call(Expr::Id { name: Ident::new(f), label, contextual: true }, [x])
    }

    /// The names of `e` in order with the first letter of their labels.
    fn of(e: &Expr) -> String {
        let mut out = vec![];
        fn go(e: &Expr, out: &mut Vec<String>) {
            map(e, &mut |e| {
                if let Expr::Id { name, label, .. } = e {
                    let l = label.as_ref().map_or("-".into(), |l| format!("{l:?}")[..1].to_owned());
                    out.push(format!("{}:{l}", name.base));
                } else {
                    go(e, out);
                }
                e.clone()
            });
        }
        go(&Expr::Parens(Box::new(e.clone())), &mut out);
        out.sort();
        out.join(" ")
    }

    // Recorded from Mathcad (recordings, set 31).
    #[test]
    fn names_have_labels_only_where_something_is_calculated() {
        let e = || Expr::id("e");
        let sum = |a, b| Expr::apply(Op::Plus, [a, b]);
        let bare = sum(call("sin", Expr::id("x")), e());
        assert_eq!(of(&labelled(&bare, &[], true)), "e:- sin:- x:-");
        let asked = Expr::eval(bare.clone());
        assert_eq!(of(&labelled(&asked, &[], true)), "e:C sin:F x:-");
        assert_eq!(of(&labelled(&asked, &[], false)), "e:- sin:- x:-");
        // Already labelled, it can lose them again.
        let done = labelled(&asked, &[], true);
        assert_eq!(of(&labelled(&done, &[], false)), "e:- sin:- x:-");
        let taken = [Ident::new("e"), Ident::new("sin")];
        assert_eq!(of(&labelled(&done, &taken, true)), "e:V sin:V x:-");
        assert_eq!(of(&labelled_part(&bare, &[])), "e:C sin:F x:-");
    }

    #[test]
    fn what_is_defined_is_a_variable() {
        let two = Expr::apply(Op::Mult, [Expr::id("e"), call("sin", Expr::id("e"))]);
        let f = Expr::define(call("sin", Expr::id("e")), two.clone());
        assert_eq!(of(&labelled(&f, &[], true)), "e:- e:V e:V sin:F sin:V");
        let a = Expr::define(Expr::id("e"), two);
        assert_eq!(of(&labelled(&a, &[], true)), "e:C e:C e:V sin:F");
        assert_eq!(defined(&a).unwrap().1, [0]);
        assert_eq!(defined(&f).unwrap().1, [0, 0]);
    }

    #[test]
    fn names_of_the_program_stay_what_they_are() {
        let of_system = |e: &Expr| matches!(e, Expr::Id { label: Some(l), .. } if *l == system());
        let set = labelled(&Expr::define(Expr::id("ORIGIN"), Expr::real("1")), &[], true);
        assert!(matches!(&set, Expr::Define { lhs, .. } if of_system(lhs)));
        let asked = labelled(&Expr::eval(Expr::id("ORIGIN")), &[Ident::new("ORIGIN")], true);
        assert!(matches!(&asked, Expr::Eval { expr, .. } if of_system(expr)));
    }

    #[test]
    fn a_label_given_on_purpose_stays() {
        let unit = Expr::Id { name: Ident::new("e"), label: Some(Label::Unit), contextual: false };
        let e = Expr::eval(unit);
        assert_eq!(labelled(&e, &[], true), e);
        assert_eq!(labelled(&e, &[], false), e);
    }
}
