//! Math XML (`math50` namespace) to [`Expr`].
//!
//! Operator tags understood (the ones seen in a real file are marked with `*`; the rest are
//! assumptions about the format):
//!
//! | tag | [`Op`] | tag | [`Op`] |
//! |---|---|---|---|
//! | `plus`* | Plus | `lessOrEqual`* | LessOrEqual |
//! | `minus`* | Minus | `greaterThan`* | Greater |
//! | `neg` | Neg | `greaterOrEqual` | GreaterOrEqual |
//! | `mult` | Mult | `and` | And |
//! | `div`* | Div | `or` | Or |
//! | `pow` | Pow | `not` | Not |
//! | `equal`* | Equal | `xor` | Xor |
//! | `notEqual` | NotEqual | `sqrt` | Sqrt |
//! | `lessThan` | Less | `factorial` | Factorial |
//! | `abs`, `absval` | Abs | `scale`* | Scale |
//! | `percent`* | Percent | `nthRoot`* | NthRoot, or Sqrt with an empty index |
//!
//! Anything else (unknown element, unknown operator, wrong number of children) becomes
//! [`Expr::Raw`] holding the element exactly as written in the file.
use crate::Error;
use crate::package::written;
use hypatia_model::{Expr, Ident, Label, Op, RawXml, Side};
use roxmltree::Node;

pub const MATH_NS: &str = "http://schemas.mathsoft.com/math50";

/// Deepest expression nesting accepted: a little more than [`hypatia_model::MAX_DEPTH`].
pub const MAX_DEPTH: usize = 256;

fn is_math(n: Node) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(MATH_NS)
}

fn local<'a>(n: Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn kids<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children().filter(|c| c.is_element()).collect()
}

fn raw(n: Node, src: &str) -> Expr {
    Expr::Raw(RawXml(written(n, src)))
}

fn op_of(tag: &str) -> Option<Op> {
    Some(match tag {
        "plus" => Op::Plus,
        "minus" => Op::Minus,
        "neg" => Op::Neg,
        "mult" => Op::Mult,
        "scale" => Op::Scale,
        "div" => Op::Div,
        "pow" => Op::Pow,
        "equal" => Op::Equal,
        "notEqual" => Op::NotEqual,
        "lessThan" => Op::Less,
        "lessOrEqual" => Op::LessOrEqual,
        "greaterThan" => Op::Greater,
        "greaterOrEqual" => Op::GreaterOrEqual,
        "and" => Op::And,
        "elementOf" => Op::ElementOf,
        "or" => Op::Or,
        "not" => Op::Not,
        "xor" => Op::Xor,
        "range" => Op::Range,
        "sqrt" => Op::Sqrt,
        "nthRoot" => Op::NthRoot,
        "factorial" => Op::Factorial,
        "percent" => Op::Percent,
        "abs" | "absval" => Op::Abs,
        "determinant" => Op::Norm,
        "functionDerivative" => Op::FunctionDerivative,
        "transpose" => Op::Transpose,
        "vectorize" => Op::Vectorize,
        "conjugate" => Op::Conjugate,
        "matcol" => Op::Column,
        "matrow" => Op::Row,
        _ => return None,
    })
}

fn is_expr_tag(tag: &str) -> bool {
    matches!(
        tag,
        "real"
            | "str"
            | "imag"
            | "complex"
            | "id"
            | "placeholder"
            | "parens"
            | "define"
            | "globalDefine"
            | "eval"
            | "symEval"
            | "sequence"
            | "apply"
            | "matrix"
            | "range"
    )
}

/// Parse one expression element. `src` is the text `node` came from (for raw slices).
pub fn parse_expr(node: Node, src: &str, depth: usize) -> Result<Expr, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::TooDeep { limit: MAX_DEPTH });
    }
    if !is_math(node) {
        return Ok(raw(node, src));
    }
    let parsed = match local(node) {
        "real" => real(node, ""),
        "imag" => real(node, node.attribute("symbol").unwrap_or("i")),
        "complex" => complex(node, src, depth)?,
        "str" => Some(Expr::Str(text_of(node))),
        "id" => id(node),
        "placeholder" if node.has_children() => None,
        "placeholder" => Some(Expr::Placeholder),
        "parens" => one_child(node, src, depth)?.map(|e| Expr::Parens(Box::new(e))),
        "define" => define(node, src, depth, false)?,
        "globalDefine" => define(node, src, depth, true)?,
        "function" => function(node, src, depth)?,
        "eval" => eval(node, src, depth)?,
        "symEval" => sym_eval(node, src, depth)?,
        "sequence" => Some(Expr::Sequence(list(&kids(node), src, depth)?)),
        "apply" => apply(node, src, depth)?,
        "matrix" => matrix(node, src, depth)?,
        "range" => {
            let items = list(&kids(node), src, depth)?;
            (items.len() == 2).then_some(Expr::Apply { op: Op::Range, args: items })
        }
        _ => None,
    };
    Ok(parsed.unwrap_or_else(|| raw(node, src)))
}

fn matrix(node: Node, src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    let dim = |a| node.attribute(a).and_then(|v| v.parse::<usize>().ok());
    let (Some(rows), Some(cols)) = (dim("rows"), dim("cols")) else { return Ok(None) };
    let k = kids(node);
    if rows == 0 || cols == 0 || rows.checked_mul(cols) != Some(k.len()) {
        return Ok(None);
    }
    Ok(Some(Expr::Matrix { rows, cols, items: list(&k, src, depth)? }))
}

fn list(nodes: &[Node], src: &str, depth: usize) -> Result<Vec<Expr>, Error> {
    nodes.iter().map(|n| parse_expr(*n, src, depth + 1)).collect()
}

fn text_of(n: Node) -> String {
    n.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect()
}

/// `suffix` is the imaginary symbol (`i`, `j`) or empty. A number may be too large to calculate with
/// (then that is an error in the sheet); what is no number at all is kept as it is.
fn real(node: Node, suffix: &str) -> Option<Expr> {
    if node.children().any(|c| c.is_element()) || !matches!(suffix, "" | "i" | "j") {
        return None;
    }
    let text = text_of(node);
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(t) => (true, t),
        None => (false, text),
    };
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || digits.parse::<f64>().is_err()
    {
        return None;
    }
    let number = Expr::Real(format!("{digits}{suffix}"));
    // A negative number is edited like a typed one: minus sign and digits.
    Some(if negative { Expr::apply(Op::Neg, [number]) } else { number })
}

/// `<complex><real/><imag/></complex>`, as stored in results: `re + im·i`, or `re − im·i`.
fn complex(node: Node, src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    let kids = kids(node);
    let [re, im] = kids.as_slice() else { return Ok(None) };
    let (re, im) = (parse_expr(*re, src, depth + 1)?, parse_expr(*im, src, depth + 1)?);
    Ok(Some(match im {
        Expr::Apply { op: Op::Neg, args } if matches!(args.as_slice(), [Expr::Real(_)]) => {
            Expr::apply(Op::Minus, [re, args.into_iter().next().unwrap_or(Expr::Placeholder)])
        }
        im => Expr::apply(Op::Plus, [re, im]),
    }))
}

fn label(s: &str) -> Option<Label> {
    Some(match s {
        "" => return None,
        "VARIABLE" => Label::Variable,
        "FUNCTION" => Label::Function,
        "KEYWORD" => Label::Keyword,
        "CONSTANT" => Label::Constant,
        "UNIT" => Label::Unit,
        other => Label::Other(other.to_owned()),
    })
}

fn id(node: Node) -> Option<Expr> {
    let name = id_name(node)?;
    let contextual = node.attribute("label-is-contextual").is_some_and(|v| v == "true");
    Some(Expr::Id { name, label: node.attribute("labels").and_then(label), contextual })
}

/// Plain text, or a single `Span` with text and at most one trailing `Subscript`.
fn id_name(node: Node) -> Option<Ident> {
    let mut span = None;
    let mut plain = String::new();
    for c in node.children() {
        if c.is_text() {
            plain.push_str(c.text()?);
        } else if c.is_element() && local(c) == "Span" && span.is_none() {
            span = Some(c);
        } else if c.is_element() || c.is_pi() {
            return None;
        }
    }
    let Some(span) = span else {
        return Some(Ident::new(plain.trim()));
    };
    if !plain.trim().is_empty() {
        return None;
    }
    let mut base = String::new();
    let mut sub: Option<String> = None;
    for c in span.children() {
        if c.is_text() {
            if sub.is_some() {
                if c.text()?.trim().is_empty() {
                    continue;
                }
                return None;
            }
            base.push_str(c.text()?);
        } else if c.is_element() && local(c) == "Subscript" && sub.is_none() {
            if c.children().any(|g| !g.is_text()) {
                return None;
            }
            let s = text_of(c).trim().to_owned();
            // Nothing in it is none.
            sub = Some(s).filter(|s| !s.is_empty());
        } else if !c.is_comment() {
            return None;
        }
    }
    Some(Ident { base: base.trim().to_owned(), sub })
}

fn one_child(node: Node, src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    match kids(node).as_slice() {
        [c] => Ok(Some(parse_expr(*c, src, depth + 1)?)),
        _ => Ok(None),
    }
}

fn define(node: Node, src: &str, depth: usize, global: bool) -> Result<Option<Expr>, Error> {
    match kids(node).as_slice() {
        [l, r] => {
            let side = |n| parse_expr(n, src, depth + 1).map(Box::new);
            Ok(Some(Expr::Define { lhs: side(*l)?, rhs: side(*r)?, global }))
        }
        _ => Ok(None),
    }
}

/// `function(f boundVars(x y))`, the left side of a function definition, as the call `f(x, y)`.
fn function(node: Node, src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    let k = kids(node);
    let [name, vars] = k.as_slice() else { return Ok(None) };
    if !is_math(*vars)
        || local(*vars) != "boundVars"
        || !is_math(*name)
        || !matches!(local(*name), "id" | "placeholder")
    {
        return Ok(None);
    }
    let params = list(&kids(*vars), src, depth)?;
    if !params.iter().all(|p| matches!(p, Expr::Id { .. })) {
        return Ok(None);
    }
    Ok(Some(Expr::call(parse_expr(*name, src, depth + 1)?, params)))
}

/// A wrapper element (`unitOverride`, `command`, `symResult`) holding exactly one expression.
fn wrapped(node: Node, src: &str, depth: usize) -> Result<Option<Box<Expr>>, Error> {
    Ok(one_child(node, src, depth)?.map(Box::new))
}

fn eval(node: Node, src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    let k = kids(node);
    let (first, rest) = match k.split_first() {
        Some((f, r)) if !(is_math(*f) && local(*f) == "unitOverride") => (*f, r),
        _ => return Ok(None),
    };
    let unit = match rest {
        [] => None,
        [u] if is_math(*u) && local(*u) == "unitOverride" => match wrapped(*u, src, depth)? {
            Some(e) => Some(e),
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some(Expr::Eval { expr: Box::new(parse_expr(first, src, depth + 1)?), unit }))
}

fn sym_eval(node: Node, src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    let k = kids(node);
    let Some((first, rest)) = k.split_first() else {
        return Ok(None);
    };
    if is_math(*first) && matches!(local(*first), "command" | "symResult") {
        return Ok(None);
    }
    let (mut lines, mut result) = (Vec::new(), None);
    for c in rest {
        if !is_math(*c) {
            return Ok(None);
        }
        let e = match wrapped(*c, src, depth) {
            // It is worked out again.
            Err(Error::TooDeep { .. }) if local(*c) == "symResult" => continue,
            e => e?,
        };
        let Some(e) = e else { return Ok(None) };
        match local(*c) {
            "command" => lines.push(flat_sequence(*e)),
            "symResult" if result.is_none() => result = Some(e),
            _ => return Ok(None),
        }
    }
    let command = match lines.len() {
        0 => None,
        1 => lines.pop().map(Box::new),
        _ => Some(Box::new(Expr::Stack(lines))),
    };
    Ok(Some(Expr::SymEval { expr: Box::new(parse_expr(*first, src, depth + 1)?), command, result }))
}

/// Mathcad nests the comma of a keyword line to the left (`explicit, a, b` is `((explicit a) b)`);
/// here the line is one flat list.
fn flat_sequence(e: Expr) -> Expr {
    match e {
        Expr::Sequence(mut items) if items.len() == 2 && matches!(items[0], Expr::Sequence(_)) => {
            let last = items.pop().unwrap_or(Expr::Placeholder);
            let Some(Expr::Sequence(mut head)) = items.pop().map(flat_sequence) else {
                return Expr::Placeholder;
            };
            head.push(last);
            Expr::Sequence(head)
        }
        other => other,
    }
}

fn apply(node: Node, src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    let k = kids(node);
    let Some((first, rest)) = k.split_first() else {
        return Ok(None);
    };
    if is_math(*first) && is_expr_tag(local(*first)) {
        let func = parse_expr(*first, src, depth + 1)?;
        let args = match rest {
            [seq] if is_math(*seq) && local(*seq) == "sequence" => list(&kids(*seq), src, depth)?,
            _ => list(rest, src, depth)?,
        };
        return Ok(Some(Expr::call(func, args)));
    }
    if is_math(*first)
        && !first.has_children()
        && let Some(op) = big_op_of(local(*first))
    {
        let op = match (op, first.attribute("direction")) {
            (Op::Limit(_), Some("left")) => Op::Limit(Side::Left),
            (Op::Limit(_), Some("right")) => Op::Limit(Side::Right),
            (_, None) => op,
            _ => return Ok(None),
        };
        return big(op, rest, src, depth);
    }
    if is_math(*first) && !first.has_children() && local(*first) == "indexer" && !rest.is_empty() {
        let base = parse_expr(rest[0], src, depth + 1)?;
        let args = match &rest[1..] {
            [seq] if is_math(*seq) && local(*seq) == "sequence" => list(&kids(*seq), src, depth)?,
            more => list(more, src, depth)?,
        };
        return Ok(Some(Expr::call(Expr::apply(Op::Index, [base]), args)));
    }
    let op = if is_math(*first) && !first.has_children() { op_of(local(*first)) } else { None };
    let Some(op) = op else { return Ok(None) };
    let inline = op == Op::Div && first.attribute("inline") == Some("true");
    let op = if inline { Op::InlineDiv } else { op };
    let args = list(rest, src, depth)?;
    // Mathcad saves a square root as a root with an empty index.
    if op == Op::NthRoot && matches!(args.first(), Some(Expr::Placeholder)) && args.len() == 2 {
        return Ok(Some(Expr::apply(Op::Sqrt, [args[1].clone()])));
    }
    Ok(Some(Expr::apply(op, args)))
}

/// The operators with a variable, a body and bounds: written as `lambda(boundVars(x) body)` and
/// the places around it.
pub fn big_op_of(tag: &str) -> Option<Op> {
    Some(match tag {
        "derivative" => Op::Derivative,
        "partDerivative" => Op::PartDerivative,
        "integral" => Op::Integral,
        "summation" => Op::Summation,
        "product" => Op::Product,
        "limit" => Op::Limit(Side::Both),
        _ => return None,
    })
}

/// `rest` are the siblings of the operator tag. The arguments come in the order the cursor visits
/// them (see [`Op::Derivative`]); anything unexpected keeps the element as it is.
fn big(op: Op, rest: &[Node], src: &str, depth: usize) -> Result<Option<Expr>, Error> {
    if let Op::Limit(_) = op {
        // The point is a bare argument after the lambda.
        let [l, point] = rest else { return Ok(None) };
        if !is_math(*l) || local(*l) != "lambda" {
            return Ok(None);
        }
        let k = kids(*l);
        let [vars, b] = k.as_slice() else { return Ok(None) };
        if !is_math(*vars) || local(*vars) != "boundVars" {
            return Ok(None);
        }
        let v = kids(*vars);
        let [v] = v.as_slice() else { return Ok(None) };
        let (var, body) = (parse_expr(*v, src, depth + 1)?, parse_expr(*b, src, depth + 1)?);
        return Ok(Some(Expr::apply(op, [var, parse_expr(*point, src, depth + 1)?, body])));
    }
    let (mut var, mut body) = (None, None);
    let (mut lower, mut upper, mut degree) = (None, None, None);
    for n in rest {
        if !is_math(*n) {
            return Ok(None);
        }
        match local(*n) {
            "lambda" => {
                let k = kids(*n);
                let [vars, b] = k.as_slice() else { return Ok(None) };
                if !is_math(*vars) || local(*vars) != "boundVars" {
                    return Ok(None);
                }
                let v = kids(*vars);
                let [v] = v.as_slice() else { return Ok(None) };
                var = Some(parse_expr(*v, src, depth + 1)?);
                body = Some(parse_expr(*b, src, depth + 1)?);
            }
            "lowerBound" => lower = wrapped(*n, src, depth)?,
            "upperBound" => upper = wrapped(*n, src, depth)?,
            "degree" => degree = wrapped(*n, src, depth)?,
            // Written next to a numeric integral: the automatic choice is written again by Hypatia;
            // a method picked by hand is kept by leaving the element as it is.
            "algorithm"
                if matches!(
                    text_of(*n).trim(),
                    "autoSelect-adaptive" | "autoSelect-infiniteLimit"
                ) => {}
            _ => return Ok(None),
        }
    }
    let (Some(var), Some(body)) = (var, body) else { return Ok(None) };
    let hole = |e: Option<Box<Expr>>| e.map_or(Expr::Placeholder, |e| *e);
    Ok(match op {
        Op::Derivative | Op::PartDerivative => {
            if lower.is_some() || upper.is_some() || degree.is_none() {
                return Ok(None);
            }
            Some(Expr::apply(op, [var, hole(degree), body]))
        }
        Op::Integral => {
            if degree.is_some() || lower.is_none() || upper.is_none() {
                return Ok(None);
            }
            Some(Expr::apply(op, [hole(lower), hole(upper), body, var]))
        }
        _ => {
            if degree.is_some() || upper.is_none() {
                return Ok(None);
            }
            // The place under the sign reads `i = 1` when there is a start value.
            let from = match lower {
                Some(l) => Expr::apply(Op::Equal, [var, *l]),
                None => var,
            };
            Some(Expr::apply(op, [from, hole(upper), body]))
        }
    })
}
