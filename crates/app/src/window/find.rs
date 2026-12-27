//! Find and replace: whole names and numbers in formulas (also those of plots), any part of a text.
//! As recorded in Mathcad, see recordings, set 20.
use super::{App, Editor};
use crate::sheet::Field;
use hypatia_edit::{At, Command, Cursor, PARAGRAPH, stops, stops_at};
use hypatia_model::{Content, Expr, FORMULA, Ident, PlotSlot, Text, Worksheet};
use std::ops::Range;

/// What is looked for, and where.
#[derive(Debug, Clone)]
pub struct Search {
    pub text: String,
    pub replacement: String,
    pub in_math: bool,
    pub in_text: bool,
    pub case: bool,
    pub whole: bool,
    /// The last search ended at this end of the sheet (`true`: the start): the next goes round.
    pub at_end: Option<bool>,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            text: String::new(),
            replacement: String::new(),
            in_math: true,
            in_text: true,
            case: false,
            whole: false,
            at_end: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// A name or number of a formula, or of a plot's field.
    Leaf(Field, Vec<usize>),
    /// Characters of a text, counted as its editor does.
    Text(Range<usize>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub region: usize,
    pub place: Place,
    /// Region in reading order (twice, so that there is room between two), field or place in the
    /// text, start.
    from: (usize, usize, usize),
    to: (usize, usize, usize),
}

impl Search {
    /// Where the text is in `s`, by characters.
    fn found(&self, s: &str) -> Vec<Range<usize>> {
        let same = |a: char, b: char| a == b || !self.case && a.to_lowercase().eq(b.to_lowercase());
        let (s, q): (Vec<char>, Vec<char>) = (s.chars().collect(), self.text.chars().collect());
        let mut out = vec![];
        let mut i = 0;
        while !q.is_empty() && i + q.len() <= s.len() {
            let end = i + q.len();
            let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
            let alone = !(self.whole && (i > 0 && word(s.get(i - 1)) || word(s.get(end))));
            if alone && s[i..end].iter().zip(&q).all(|(a, b)| same(*a, *b)) {
                out.push(i..end);
                i = end;
            } else {
                i += 1;
            }
        }
        out
    }

    fn matches(&self, leaf: &Expr) -> bool {
        match leaf {
            Expr::Id { name, .. } => {
                let sub = name.sub.as_deref().unwrap_or("");
                !self.found(&name.base).is_empty() || !self.found(sub).is_empty()
            }
            Expr::Real(s) | Expr::Str(s) => !self.found(s).is_empty(),
            _ => false,
        }
    }

    fn replaced(&self, s: &str) -> String {
        let mut chars: Vec<char> = s.chars().collect();
        for r in self.found(s).into_iter().rev() {
            chars.splice(r, self.replacement.chars());
        }
        chars.into_iter().collect()
    }

    /// The leaf with the replacement in it; `None` if that is no name or number.
    fn renamed(&self, leaf: &Expr) -> Option<Expr> {
        let number = |s: &str| {
            let digits = s.strip_suffix(['i', 'j']).unwrap_or(s);
            digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
                && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
                && digits.parse::<f64>().is_ok()
        };
        let name = |s: &str| {
            s.starts_with(|c: char| !c.is_ascii_digit()) && s.chars().all(hypatia_edit::name_char)
        };
        match leaf {
            Expr::Id { name: old, label, contextual } => {
                let base = self.replaced(&old.base);
                let sub = old.sub.as_ref().map(|s| self.replaced(s)).filter(|s| !s.is_empty());
                let sub_ok = sub.iter().all(|s| s.chars().all(hypatia_edit::name_char));
                if number(&base) && sub.is_none() {
                    return Some(Expr::Real(base));
                }
                (name(&base) && sub_ok).then(|| Expr::Id {
                    name: Ident { base, sub },
                    label: label.clone(),
                    contextual: *contextual,
                })
            }
            Expr::Real(s) => {
                let s = self.replaced(s);
                if number(&s) { Some(Expr::Real(s)) } else { name(&s).then(|| Expr::id(s)) }
            }
            Expr::Str(s) => Some(Expr::Str(self.replaced(s))),
            _ => None,
        }
    }

    /// Every name and number of a formula that is looked for, with its first and last place.
    fn leaves_of(&self, e: &Expr, mut hit: impl FnMut(Vec<usize>, usize, usize)) {
        let all = stops(e);
        for path in leaves(e) {
            if hypatia_edit::get(e, &path).is_some_and(|l| self.matches(l)) {
                let (a, b) = extent(e, &all, &path);
                hit(path, a, b);
            }
        }
    }

    /// All hits, in the order the search goes through them.
    pub fn hits(&self, ws: &Worksheet) -> Vec<Hit> {
        let mut out = vec![];
        if self.text.is_empty() {
            return out;
        }
        for (rank, region) in order(ws).into_iter().enumerate() {
            let rank = 2 * rank + 1;
            let mut formula = |own: Field, field: usize, e: &Expr| {
                self.leaves_of(e, |path, a, b| {
                    let place = Place::Leaf(own, path);
                    out.push(Hit { region, place, from: (rank, field, a), to: (rank, field, b) });
                });
            };
            match &ws.regions[region].content {
                Content::Math(m) if self.in_math => formula(Field::Own, 0, &m.expr),
                Content::Plot(p) if self.in_math => {
                    for (i, slot) in fields(p).into_iter().enumerate() {
                        if let Some(e) = p.slot(slot) {
                            formula(Field::Plot(slot), i, &e);
                        }
                    }
                }
                Content::Text(t) if !t.fixed => {
                    let first = out.len();
                    let flat = flat(t);
                    let places = flat.chars().enumerate().filter(|(_, c)| *c == FORMULA);
                    for ((at, _), f) in places.zip(&t.formulas).filter(|_| self.in_math) {
                        if let Content::Math(m) = &f.content {
                            // Behind the place in front of it and before the next one.
                            self.leaves_of(&m.expr, |path, a, b| {
                                let place = Place::Leaf(Field::Text(f.id), path);
                                let (from, to) = ((rank, at, a + 1), (rank, at, b + 1));
                                out.push(Hit { region, place, from, to });
                            });
                        }
                    }
                    for r in self.found(&flat).into_iter().filter(|_| self.in_text) {
                        let (from, to) = ((rank, r.start, 0), (rank, r.end, 0));
                        out.push(Hit { region, place: Place::Text(r), from, to });
                    }
                    out[first..].sort_by_key(|h| h.from);
                }
                _ => {}
            }
        }
        out
    }
}

/// Indices of the regions in reading order.
fn order(ws: &Worksheet) -> Vec<usize> {
    // Not those of headers and footers, as in Mathcad.
    let own = |i: &usize| ws.regions[*i].frame.zone == hypatia_model::Zone::Sheet;
    let mut order: Vec<usize> = (0..ws.regions.len()).filter(own).collect();
    let at = |i: &usize| (ws.regions[*i].frame.top, ws.regions[*i].frame.left);
    order.sort_by(|a, b| at(a).0.total_cmp(&at(b).0).then(at(a).1.total_cmp(&at(b).1)));
    order
}

/// The fields of a plot in the order of Tab; only limits that were typed.
fn fields(p: &hypatia_model::Plot) -> Vec<PlotSlot> {
    let typed = [&p.x.start, &p.x.second, &p.x.end, &p.y.start, &p.y.second, &p.y.end];
    let limits = PlotSlot::LIMITS.into_iter().zip(typed).filter(|(_, e)| e.is_some());
    p.slots(PlotSlot::Y(0)).into_iter().chain(limits.map(|(s, _)| s)).collect()
}

fn flat(t: &Text) -> String {
    t.paragraphs.join(&PARAGRAPH.to_string())
}

/// Names, numbers and strings, in the order the cursor meets them.
fn leaves(e: &Expr) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![];
    for c in stops(e) {
        if matches!(c.at, At::Base(_) | At::Sub(_)) && !out.contains(&c.path) {
            out.push(c.path);
        }
    }
    out
}

/// The first and last place of the cursor in the node at `path`, counted through the formula.
fn extent(e: &Expr, all: &[Cursor], path: &[usize]) -> (usize, usize) {
    let own = hypatia_edit::get(e, path).map(|leaf| stops_at(leaf, path)).unwrap_or_default();
    let at = |c: Option<&Cursor>| c.and_then(|c| all.iter().position(|a| a == c)).unwrap_or(0);
    (at(own.first()), at(own.last()))
}

impl App {
    /// From where to where the user is now, comparable with the hits.
    fn here(&self) -> Option<[(usize, usize, usize); 2]> {
        if self.sheet.zone().0 != hypatia_model::Zone::Sheet {
            return None;
        }
        let ws = &self.sheet.worksheet;
        let order = order(ws);
        let rank = |r: usize| Some(2 * order.iter().position(|i| *i == r)? + 1);
        if let Some(w) = &self.writing {
            let (rank, r) = (rank(w.region)?, w.editor.range());
            return Some([(rank, r.start, 0), (rank, r.end, 0)]);
        }
        if let Some(e) = &self.editing {
            let rank = rank(e.region)?;
            let field = match (e.slot, self.sheet.plot(e.region)) {
                (Some(s), Some(p)) => fields(p).iter().position(|f| *f == s).unwrap_or(0),
                _ => 0,
            };
            let (expr, c) = (e.editor.expr(), e.editor.cursor());
            let all = stops(expr);
            let (a, b) = match all.iter().position(|a| a == c) {
                Some(i) => (i, i),
                None => extent(expr, &all, &c.path),
            };
            if let Some(h) = &e.host {
                return Some([(rank, h.at, a + 1), (rank, h.at, b + 1)]);
            }
            return Some([(rank, field, a), (rank, field, b)]);
        }
        if let Some(r) = self.selected.first().copied().or(self.framed) {
            return rank(r).map(|r| [(r, 0, 0); 2]);
        }
        let (x, y) = self.crosshair?;
        let before = |i: &&usize| {
            let f = &ws.regions[**i].frame;
            (f.top as f32, f.left as f32) < (y, x)
        };
        let n = order.iter().filter(before).count();
        Some([(2 * n, 0, 0); 2])
    }

    /// The next hit after the cursor, or the one before it. Behind the last one the search stops
    /// and says so; asked again, it goes round.
    pub(super) fn find(&mut self, back: bool) {
        let hits = self.search.hits(&self.sheet.worksheet);
        let next = match self.here() {
            None => hits.first(),
            Some([from, _]) if back => hits.iter().rfind(|h| h.to <= from && h.from < from),
            Some([_, to]) => hits.iter().find(|h| h.from >= to),
        };
        let round = || if back { hits.last() } else { hits.first() };
        let next = next.or_else(|| round().filter(|_| self.search.at_end == Some(back))).cloned();
        self.search.at_end = next.is_none().then_some(back);
        match next {
            Some(h) => {
                self.status.clear();
                self.go_to(&h);
            }
            None if back => self.status = "Anfang des Arbeitsblattes".into(),
            None => self.status = "Ende des Arbeitsblattes".into(),
        }
    }

    /// Select a hit.
    fn go_to(&mut self, h: &Hit) {
        // Leaving an empty formula removes it, and the regions behind it move up.
        let id = self.sheet.worksheet.regions.get(h.region).map(|r| r.id);
        self.finish();
        self.leave_zone();
        self.selected.clear();
        self.crosshair = None;
        let regions = &self.sheet.worksheet.regions;
        let Some(region) = regions.iter().position(|r| Some(r.id) == id) else { return };
        match &h.place {
            Place::Text(r) => {
                self.write_in(region);
                if let Some(w) = &mut self.writing {
                    w.editor.go(r.start, false);
                    w.editor.go(r.end, true);
                }
            }
            Place::Leaf(field, path) => {
                let cursor = Cursor { path: path.clone(), at: At::Whole };
                match field {
                    Field::Plot(slot) => self.edit_field(region, *slot, None),
                    Field::Text(id) => {
                        self.write_in(region);
                        let at = self.writing.as_ref().and_then(|w| w.editor.place_of(*id));
                        at.map(|at| self.enter_formula(at, true));
                    }
                    Field::Own => {
                        let Some(e) = self.sheet.expr(region).cloned() else { return };
                        let before = Some(self.sheet.regions());
                        let editor = Editor::new(e);
                        self.editing = Some(super::Editing {
                            region,
                            editor,
                            before,
                            new_at: None,
                            slot: None,
                            host: None,
                        });
                    }
                }
                if let Some(e) = &mut self.editing {
                    e.editor.set_cursor(cursor);
                }
            }
        }
    }

    /// Replace what the search selected and go on to the next hit.
    pub(super) fn replace(&mut self) {
        let here = self.here();
        let hits = self.search.hits(&self.sheet.worksheet);
        let hit = hits.into_iter().find(|h| here == Some([h.from, h.to]));
        let done = match hit.map(|h| h.place) {
            Some(Place::Text(_)) => {
                let new = self.search.replacement.clone();
                if let Some(w) = &mut self.writing {
                    if new.is_empty() {
                        w.editor.delete(true, false)
                    } else {
                        w.editor.paste(&new)
                    };
                    self.written();
                }
                true
            }
            Some(Place::Leaf(_, path)) => {
                let selected = self.editing.as_ref().and_then(|e| {
                    (e.editor.cursor().at == At::Whole).then(|| e.editor.selection())?
                });
                match selected.and_then(|e| self.search.renamed(&e)) {
                    Some(new) => {
                        self.edit(vec![Command::Paste(Box::new(new))]);
                        if let Some(e) = &mut self.editing {
                            e.editor.set_cursor(Cursor { path, at: At::Whole });
                        }
                        true
                    }
                    None => false,
                }
            }
            None => false,
        };
        if done {
            self.find(false);
        } else {
            self.status = "Keine Ersetzung".into();
        }
    }
}
