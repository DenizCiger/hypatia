//! How much room Mathcad gives a formula inside a text, as recorded (recordings, set 24).
use crate::Block;
use hypatia_model::{Expr, Op};

/// The least a formula reaches over and under the baseline of a text, per font size.
const PLAIN: (f32, f32) = (0.8995, 0.3005);
/// Font size of the recorded numbers.
const RECORDED: f32 = 14.666_667;
/// How much smaller exponents and indices are.
const SMALL: f32 = 0.7;

/// A formula in a text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Inline {
    pub block: Block,
    /// How far it reaches over and under the baseline.
    pub above: f32,
    pub below: f32,
}

impl Inline {
    pub fn new(e: &Expr, block: Block, size: f32) -> Self {
        let (above, below) = room(e);
        let k = size / RECORDED;
        // A result is not in the tree. Brackets reach a little out of their room, as in Mathcad.
        let (over, under) =
            if has_result(e) { (block.ascent - 3.0, block.descent - 4.6) } else { (0.0, 0.0) };
        Self { above: (above * k).max(over), below: (below * k).max(under), block }
    }
}

fn has_result(e: &Expr) -> bool {
    match e {
        Expr::Eval { .. } => true,
        Expr::Define { rhs, .. } => has_result(rhs),
        _ => false,
    }
}

pub type Room = (f32, f32);

fn plain() -> Room {
    (PLAIN.0 * RECORDED, PLAIN.1 * RECORDED)
}

fn high(r: Room) -> f32 {
    r.0 + r.1
}

fn both(a: Room, b: Room) -> Room {
    (a.0.max(b.0), a.1.max(b.1))
}

/// The larger of all of them, at least that of a letter.
fn all<'a>(parts: impl IntoIterator<Item = &'a Expr>) -> Room {
    parts.into_iter().map(room).fold(plain(), both)
}

/// Above and below the line in the middle of a fraction.
fn around(above: f32, below: f32) -> Room {
    let axis = (plain().0 - plain().1) / 2.0;
    (above + axis, below - axis)
}

/// Something small that is as high as a letter takes `least`, more if it is higher.
fn small(e: Option<&Expr>, least: f32) -> f32 {
    least + e.map_or(0.0, |e| SMALL * (high(room(e)) - high(plain())))
}

/// How far a formula reaches over and under its baseline, at the font size the recordings were made with.
pub fn room(e: &Expr) -> Room {
    match e {
        Expr::Id { name, .. } if name.sub.is_some() => (plain().0, plain().1 + 2.2),
        Expr::Real(_) | Expr::Str(_) | Expr::Id { .. } | Expr::Placeholder | Expr::Raw(_) => {
            plain()
        }
        Expr::Parens(a) => room(a),
        Expr::Apply { op, args } => apply(*op, args),
        Expr::Call { func, args } => {
            let inside = all(args);
            if let Expr::Apply { op: Op::Index, args: of } = func.as_ref() {
                let base = all(of);
                // An index that is higher than a letter grows to both sides.
                let hangs = |a: &Expr| 11.2 + (high(room(a)) - high(plain())) / 2.0;
                let hangs = args.iter().map(hangs).fold(0.0, f32::max);
                return (base.0, base.1 + hangs);
            }
            both(room(func), inside)
        }
        Expr::Define { lhs, rhs, .. } => both(room(lhs), room(rhs)),
        Expr::Eval { expr, unit } => both(room(expr), all(unit.as_deref())),
        Expr::SymEval { expr, command, result } => {
            let found = match result.as_deref() {
                // Several solutions are drawn as a column.
                Some(Expr::Sequence(items)) if !items.is_empty() => column(items),
                r => all(r),
            };
            let line = both(room(expr), found);
            let Some(c) = command else { return line };
            let more = if let Expr::Stack(lines) = c.as_ref() { lines.len() } else { 1 };
            let over = small(None, SMALL * high(plain())) * more.saturating_sub(1) as f32;
            ((line.0 + 4.0).max(26.8) + over, line.1)
        }
        Expr::Sequence(items) => all(items),
        Expr::Stack(items) => {
            let sum: f32 = items.iter().map(|i| high(room(i))).sum();
            around(sum / 2.0, sum / 2.0)
        }
        Expr::Matrix { rows, items, .. } => {
            let row = |r: usize| high(all(items.iter().skip(r).step_by((*rows).max(1))));
            rows_of(&(0..*rows).map(row).collect::<Vec<_>>())
        }
    }
}

fn column(items: &[Expr]) -> Room {
    rows_of(&items.iter().map(|e| high(all([e]))).collect::<Vec<_>>())
}

/// A matrix with rows this high.
fn rows_of(high: &[f32]) -> Room {
    let sum = high.iter().map(|h| h + 1.0).sum::<f32>() - 1.0;
    both(plain(), around(sum / 2.0, sum / 2.0))
}

fn apply(op: Op, args: &[Expr]) -> Room {
    let nth = |i: usize| args.get(i).map_or(plain(), room);
    match op {
        Op::Div => around(high(nth(0)) + 2.0, high(nth(1)) + 2.0),
        Op::Pow => {
            let (above, below) = nth(0);
            (above + small(args.get(1), 2.2), below)
        }
        Op::Sqrt | Op::NthRoot => {
            // The sign comes in sizes: the higher what is under it, the less it adds.
            const SIZES: [(f32, f32); 4] =
                [(13.2, 19.55), (15.4, 20.75), (19.55, 23.2), (24.0, 26.35)];
            let (above, below) = args.last().map_or(plain(), room);
            let k = SIZES.windows(2).rposition(|w| above >= w[0].0).unwrap_or(0);
            let (from, to) = (SIZES[k], SIZES[k + 1]);
            let over = if above >= SIZES[3].0 {
                above + 2.35
            } else {
                from.1 + (above - from.0) * (to.1 - from.1) / (to.0 - from.0)
            };
            (over, below + 0.45)
        }
        Op::Derivative | Op::PartDerivative => {
            let line = high(plain()) + 2.0;
            both(around(line + 5.1, line), nth(2))
        }
        Op::Integral => {
            let half = |i: usize| 24.9 + SMALL * (high(nth(i)) - high(plain()));
            // The sign grows with what is behind it.
            let (above, below) = around(half(1), half(0));
            (above + nth(2).0 - plain().0, below + nth(2).1 - plain().1)
        }
        Op::Summation | Op::Product => {
            let more = |i: usize| SMALL * (high(nth(i)) - high(plain()));
            both(around(21.0 + more(1), 21.0 + more(0)), nth(2))
        }
        Op::Limit(_) => {
            // The word reaches higher than a letter, as long as the body does not hang down beside it.
            // What is under it counts in full.
            let (above, below) = nth(2);
            let more = (1.2 - 0.11 * (below - plain().1)).max(0.0);
            (above + more, below.max(plain().1 + 16.4 + high(nth(1)) - high(plain())))
        }
        _ => all(args),
    }
}
