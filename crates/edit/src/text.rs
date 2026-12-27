//! Editing one text region: characters with their formatting, formulas, lists, a cursor and a
//! selection.
use hypatia_model::{FORMULA, ListLevel, Opens, ParagraphFormat, Region, Text, attribute};
use std::ops::Range;

/// Stands for the end of a paragraph, in the editor and in copied text.
pub const PARAGRAPH: char = '\u{2029}';
/// What Mathcad gives to text typed on an Austrian keyboard.
const TYPED: &str = r#" style="Normal" xml:lang="de-at""#;
const MAX_UNDO: usize = 500;
/// How far Tab moves a paragraph.
const INDENT: f64 = 20.0;

/// A character and the number of its formatting. A [`PARAGRAPH`] has that of the paragraph it
/// begins, a [`FORMULA`] the formula.
type Glyph = (char, u32);

#[derive(Debug, Clone, PartialEq)]
struct State {
    chars: Vec<Glyph>,
    /// Formatting of the first paragraph.
    head: u32,
    cursor: usize,
    anchor: usize,
    places: Vec<f64>,
}

/// What a paragraph looks like: its attributes and the lists around it.
type Head = (String, Vec<ListLevel>);

#[derive(Debug, Clone)]
pub struct TextEditor {
    now: State,
    /// By number: attributes of characters, looks of paragraphs, and formulas. A changed formula
    /// is a new one, so that undo has the old one still.
    styles: Vec<String>,
    heads: Vec<Head>,
    formulas: Vec<Region>,
    undo: Vec<State>,
    redo: Vec<State>,
    /// Whether the last change was typing: more of it is the same step for undo.
    typing: bool,
}

fn number<T: PartialEq + Clone>(all: &mut Vec<T>, x: &T) -> u32 {
    let i = all.iter().position(|a| a == x).unwrap_or_else(|| {
        all.push(x.clone());
        all.len() - 1
    });
    u32::try_from(i).unwrap_or(0)
}

/// `attrs` with another value for `name`, or without it.
fn with_attribute(attrs: &str, name: &str, value: Option<&str>) -> String {
    let new = value.map_or(String::new(), |v| format!(" {name}=\"{v}\""));
    match attribute(attrs, name) {
        Some(old) => attrs.replacen(&format!(" {name}=\"{old}\""), &new, 1),
        None => new + attrs,
    }
}

/// How far a paragraph's first line is moved in, and all of it.
pub fn indents(attrs: &str) -> (f64, f64) {
    let number = |v: &str| v.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let first = attribute(attrs, "TextIndent").and_then(number).unwrap_or(0.0);
    let margin = attribute(attrs, "Margin").and_then(|m| number(m.split(',').next()?));
    (first, margin.unwrap_or(0.0))
}

impl TextEditor {
    /// Cursor at the end.
    pub fn new(text: &Text) -> Self {
        let now = State { chars: vec![], head: 0, cursor: 0, anchor: 0, places: vec![] };
        let mut e = Self {
            now,
            styles: vec![TYPED.to_owned()],
            heads: vec![],
            formulas: vec![],
            undo: vec![],
            redo: vec![],
            typing: false,
        };
        let (head, chars) = e.glyphs(text);
        let end = chars.len();
        e.now = State { chars, head, cursor: end, anchor: end, places: vec![] };
        e
    }

    /// `text` with the numbers used here: its first paragraph's look, and its characters.
    fn glyphs(&mut self, text: &Text) -> (u32, Vec<Glyph>) {
        let mut head = number(&mut self.heads, &Head::default());
        let mut chars = Vec::new();
        let none = ParagraphFormat::default();
        let mut formulas = text.formulas.iter();
        for (i, p) in text.paragraphs.iter().enumerate() {
            let format = text.formats.get(i).unwrap_or(&none);
            let own = number(&mut self.heads, &(format.attrs.clone(), format.lists.clone()));
            if i == 0 {
                head = own;
            } else {
                chars.push((PARAGRAPH, own));
            }
            let mut runs = format.runs.iter().flat_map(|(n, s)| std::iter::repeat_n(s, *n));
            for c in p.chars() {
                let style = runs.next();
                if c != FORMULA {
                    chars.push((c, style.map_or(0, |s| number(&mut self.styles, s))));
                } else if let Some(f) = formulas.next() {
                    chars.push((FORMULA, self.keep(f.clone())));
                }
            }
        }
        (head, chars)
    }

    /// Keep a formula and give its number.
    fn keep(&mut self, f: Region) -> u32 {
        self.formulas.push(f);
        u32::try_from(self.formulas.len() - 1).unwrap_or(0)
    }

    /// The edited text; everything but its contents is taken from `base`.
    pub fn text(&self, base: &Text) -> Text {
        self.part(0..self.end(), base)
    }

    fn part(&self, r: Range<usize>, base: &Text) -> Text {
        let mut out =
            Text { paragraphs: vec![], formats: vec![], formulas: vec![], ..base.clone() };
        let mut before: Vec<ListLevel> = vec![];
        let mut begin = |out: &mut Text, head: u32| {
            let (attrs, lists) = self.heads.get(head as usize).cloned().unwrap_or_default();
            let lists = fitting(&before, lists);
            before.clone_from(&lists);
            out.paragraphs.push(String::new());
            out.formats.push(ParagraphFormat { attrs, lists, runs: vec![] });
        };
        begin(&mut out, self.head_at(r.start));
        let mut last = None;
        for &(c, s) in &self.now.chars[r] {
            if c == PARAGRAPH {
                begin(&mut out, s);
                last = None;
                continue;
            }
            if let (Some(p), Some(f)) = (out.paragraphs.last_mut(), out.formats.last_mut()) {
                p.push(c);
                let formula = self.formulas.get(s as usize).filter(|_| c == FORMULA);
                match f.runs.last_mut() {
                    Some((n, _)) if formula.is_none() && last == Some(s) => *n += 1,
                    _ if formula.is_some() => f.runs.push((1, String::new())),
                    _ => {
                        let attrs = self.styles.get(s as usize).cloned().unwrap_or_default();
                        f.runs.push((1, attrs));
                    }
                }
                last = formula.is_none().then_some(s);
                out.formulas.extend(formula.cloned());
            }
        }
        out
    }

    /// Where the other regions are with this state of the text. The editor only keeps it, so that
    /// undo can put them back.
    pub fn places(&self) -> &[f64] {
        &self.now.places
    }

    pub fn set_places(&mut self, places: Vec<f64>) {
        self.now.places = places;
    }

    pub fn is_empty(&self) -> bool {
        self.now.chars.is_empty()
    }

    /// The place before the n-th character; a paragraph's end counts as one, a formula too.
    pub fn cursor(&self) -> usize {
        self.now.cursor
    }

    pub fn end(&self) -> usize {
        self.now.chars.len()
    }

    /// The selected places; empty if nothing is selected.
    pub fn range(&self) -> Range<usize> {
        self.now.cursor.min(self.now.anchor)..self.now.cursor.max(self.now.anchor)
    }

    /// What is selected, with its formulas and lists.
    pub fn selected(&self) -> Option<Text> {
        let r = self.range();
        (!r.is_empty()).then(|| self.part(r, &Text::default()))
    }

    /// Move the cursor, with `select` keeping the other end of the selection.
    pub fn go(&mut self, to: usize, select: bool) {
        self.now.cursor = to.min(self.end());
        if !select {
            self.now.anchor = self.now.cursor;
        }
        self.typing = false;
    }

    pub fn select_all(&mut self) {
        self.go(0, false);
        self.go(self.end(), true);
    }

    /// One character or word to a side. Without `select` a selection collapses to that side.
    pub fn step(&mut self, right: bool, word: bool, select: bool) {
        let r = self.range();
        if !r.is_empty() && !select && !word {
            return self.go(if right { r.end } else { r.start }, false);
        }
        self.go(self.next(right, word), select);
    }

    fn next(&self, right: bool, word: bool) -> usize {
        let at = self.now.cursor;
        let c = |i: usize| self.now.chars.get(i).map(|g| g.0);
        let space = |x: Option<char>| x.is_some_and(|x| x.is_whitespace() && x != PARAGRAPH);
        // A formula is a word of its own.
        let letter = |x: Option<char>| x.is_some_and(|x| !x.is_whitespace() && x != FORMULA);
        let mut i = at;
        if right {
            if !word || c(i) == Some(PARAGRAPH) {
                return (i + 1).min(self.end());
            }
            if c(i) == Some(FORMULA) {
                // The spaces behind it are a stop of their own (as recorded).
                return i + 1;
            }
            if !space(c(i)) {
                while letter(c(i)) {
                    i += 1;
                }
            }
            while space(c(i)) {
                i += 1;
            }
        } else {
            if i == 0 {
                return 0;
            }
            if !word || c(i - 1) == Some(PARAGRAPH) {
                return i - 1;
            }
            while i > 0 && space(c(i - 1)) {
                i -= 1;
            }
            if i > 0 && c(i - 1) == Some(FORMULA) {
                return if i == at { i - 1 } else { i };
            }
            while i > 0 && letter(c(i - 1)) {
                i -= 1;
            }
        }
        i
    }

    /// `joins`: more of the typing before it. `typing`: more typing may join this.
    fn change(&mut self, joins: bool, typing: bool, f: impl FnOnce(&mut Self)) -> bool {
        let before = self.now.clone();
        f(self);
        self.settle();
        if (&before.chars, before.head) == (&self.now.chars, self.now.head) {
            return false;
        }
        if !(joins && self.typing) {
            self.undo.push(before);
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.typing = typing;
        self.redo.clear();
        true
    }

    fn remove(&mut self, r: Range<usize>) {
        self.now.cursor = r.start;
        self.now.anchor = r.start;
        self.now.chars.drain(r);
    }

    /// Type over the selection. A new line is a step of its own for undo.
    /// Returns whether the text changed, as do the others.
    pub fn insert(&mut self, s: &str) -> bool {
        let line = s.contains(['\n', PARAGRAPH]);
        let joins = self.range().is_empty() && !line;
        self.change(joins, !line, |e| e.put(s))
    }

    /// Like typing, but always one step.
    pub fn paste(&mut self, s: &str) -> bool {
        self.change(false, false, |e| e.put(s))
    }

    /// Whether the selection has all of its last paragraph: what is copied then ends that too.
    pub fn selects_end(&self) -> bool {
        let r = self.range();
        let last = self.paragraph(r.end);
        !r.is_empty() && r.end == last.end && r.start <= last.start
    }

    /// Put in what was copied from a text, with `end` as [`Self::selects_end`] said. Its formulas
    /// need ids nothing else has.
    pub fn paste_text(&mut self, t: &Text, end: bool) -> bool {
        self.change(false, false, |e| {
            e.remove(e.range());
            let empty = e.now.chars.is_empty();
            let (head, mut new) = e.glyphs(t);
            let own = e.head_at(e.now.cursor);
            let listed =
                |e: &Self, h: u32| e.heads.get(h as usize).is_some_and(|h| !h.1.is_empty());
            for g in &mut new {
                if g.0 == PARAGRAPH && !listed(e, g.1) {
                    g.1 = own;
                }
            }
            // Items of a list stay that also where the first of them goes into an empty paragraph.
            if t.paragraphs.len() > 1 && e.paragraph(e.now.cursor).is_empty() && listed(e, head) {
                e.set_head(e.now.cursor, head);
            }
            // What stood behind the cursor is a paragraph of its own then.
            if end && !empty {
                new.push((PARAGRAPH, own));
            }
            e.splice(new);
        })
    }

    fn splice(&mut self, new: Vec<Glyph>) {
        let at = self.now.cursor;
        self.now.cursor = at + new.len();
        self.now.anchor = self.now.cursor;
        self.now.chars.splice(at..at, new);
    }

    fn put(&mut self, s: &str) {
        self.remove(self.range());
        let at = self.now.cursor;
        let paragraph = self.continued(self.head_at(at));
        let none = |c: char| matches!(c, PARAGRAPH | FORMULA | '\n');
        let plain = |i: usize| self.now.chars.get(i).filter(|g| !none(g.0));
        // Like the character before, else like the one after.
        let like = at.checked_sub(1).and_then(plain).or_else(|| plain(at)).map_or(0, |g| g.1);
        let new: Vec<Glyph> = s
            .chars()
            .filter(|c| !c.is_control() && *c != FORMULA || matches!(c, '\t' | '\n'))
            .map(|c| (c, if c == PARAGRAPH { paragraph } else { like }))
            .collect();
        self.splice(new);
    }

    /// Backspace, or Delete with `right`. At the start of a paragraph Backspace first takes away
    /// what moves it in: the item, the list, the indent.
    pub fn delete(&mut self, right: bool, word: bool) -> bool {
        self.change(false, false, |e| {
            let r = e.range();
            let to = e.next(right, word);
            let at = e.now.cursor;
            if r.is_empty() && !right && e.paragraph(at).start == at && e.unindent(at) {
                return;
            }
            e.remove(if r.is_empty() { at.min(to)..at.max(to) } else { r });
        })
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.now, s));
        self.typing = false;
        true
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.now, s));
        self.typing = false;
        true
    }
}

/// Formulas.
impl TextEditor {
    /// A formula in place of the selection, as one step. Its id must be new.
    pub fn insert_formula(&mut self, f: Region) -> bool {
        self.change(false, false, |e| {
            e.remove(e.range());
            let n = e.keep(f);
            e.splice(vec![(FORMULA, n)]);
        })
    }

    /// The formula behind the place `at`.
    pub fn formula(&self, at: usize) -> Option<&Region> {
        let (c, n) = self.now.chars.get(at)?;
        self.formulas.get(*n as usize).filter(|_| *c == FORMULA)
    }

    /// The place before the formula with this id.
    pub fn place_of(&self, id: u32) -> Option<usize> {
        (0..self.end()).find(|i| self.formula(*i).is_some_and(|f| f.id == id))
    }

    /// Put another formula behind `at`, as one step.
    pub fn set_formula(&mut self, at: usize, f: Region) -> bool {
        if self.formula(at).is_none_or(|old| *old == f) {
            return false;
        }
        self.change(false, false, |e| {
            let n = e.keep(f);
            e.now.chars[at].1 = n;
        })
    }
}

/// `lists` behind a paragraph in the lists `before`: what goes on there does so in the same list,
/// and what cannot go on begins.
fn fitting(before: &[ListLevel], mut lists: Vec<ListLevel>) -> Vec<ListLevel> {
    let mut goes_on = true;
    for (i, l) in lists.iter_mut().enumerate() {
        match before.get(i).filter(|_| goes_on && l.opens != Opens::List) {
            Some(b) => {
                l.list.clone_from(&b.list);
                goes_on = l.opens == Opens::Nothing;
            }
            None => {
                l.opens = Opens::List;
                goes_on = false;
            }
        }
    }
    lists
}

/// Paragraphs and lists, as recorded from Mathcad.
impl TextEditor {
    /// The places of the paragraph `at` is in, without its end.
    fn paragraph(&self, at: usize) -> Range<usize> {
        let (chars, at) = (&self.now.chars, at.min(self.end()));
        let start = chars[..at].iter().rposition(|g| g.0 == PARAGRAPH).map_or(0, |i| i + 1);
        let end = chars[at..].iter().position(|g| g.0 == PARAGRAPH).map_or(chars.len(), |i| at + i);
        start..end
    }

    /// The number of the look of the paragraph `at` is in.
    fn head_at(&self, at: usize) -> u32 {
        let start = self.paragraph(at).start;
        start.checked_sub(1).map_or(self.now.head, |i| self.now.chars[i].1)
    }

    fn look(&self, at: usize) -> Head {
        self.heads.get(self.head_at(at) as usize).cloned().unwrap_or_default()
    }

    fn set_head(&mut self, at: usize, head: u32) {
        match self.paragraph(at).start.checked_sub(1) {
            Some(i) => self.now.chars[i].1 = head,
            None => self.now.head = head,
        }
    }

    /// After a change: every paragraph in the lists that go on from the one before it.
    fn settle(&mut self) {
        let starts: Vec<usize> = std::iter::once(0)
            .chain((0..self.end()).filter(|i| self.now.chars[*i].0 == PARAGRAPH).map(|i| i + 1))
            .collect();
        let mut before = vec![];
        for i in starts {
            let (attrs, lists) = self.look(i);
            let new = fitting(&before, lists.clone());
            if new != lists {
                self.set_look(i, &(attrs, new.clone()));
            }
            before = new;
        }
    }

    fn set_look(&mut self, at: usize, head: &Head) {
        let n = number(&mut self.heads, head);
        self.set_head(at, n);
    }

    /// The look of a new paragraph behind one that looks like `head`: in a list the next item.
    fn continued(&mut self, head: u32) -> u32 {
        let Some((attrs, mut lists)) = self.heads.get(head as usize).cloned() else { return head };
        let last = lists.len().saturating_sub(1);
        for (i, l) in lists.iter_mut().enumerate() {
            l.opens = if i == last { Opens::Item } else { Opens::Nothing };
        }
        number(&mut self.heads, &(attrs, lists))
    }

    /// Enter: a new paragraph or item. In an empty item the list ends instead, or the inner one.
    pub fn enter(&mut self) -> bool {
        let at = self.now.cursor;
        let empty = self.range().is_empty() && self.paragraph(at).is_empty();
        if empty && !self.look(at).1.is_empty() {
            return self.change(false, false, |e| e.leave_list(at));
        }
        self.insert(&PARAGRAPH.to_string())
    }

    /// Out of the innermost list: an item of the one around it, or no item.
    fn leave_list(&mut self, at: usize) {
        let (attrs, mut lists) = self.look(at);
        lists.pop();
        let last = lists.len().saturating_sub(1);
        for (i, l) in lists.iter_mut().enumerate() {
            l.opens = if i == last { Opens::Item } else { Opens::Nothing };
        }
        self.set_look(at, &(attrs, lists));
    }

    /// Take away what moves the paragraph in, one thing at a time. Returns whether there was any.
    fn unindent(&mut self, at: usize) -> bool {
        let (attrs, mut lists) = self.look(at);
        if let Some(l) = lists.last_mut() {
            if l.opens == Opens::Item {
                // It joins the item before it.
                l.opens = Opens::Nothing;
                self.set_look(at, &(attrs, lists));
            } else {
                self.leave_list(at);
            }
            return true;
        }
        let (first, left) = indents(&attrs);
        let new = if first > 0.0 {
            with_attribute(&attrs, "TextIndent", None)
        } else if left > 0.0 {
            margin(&attrs, (left - INDENT).max(0.0))
        } else {
            return false;
        };
        self.set_look(at, &(new, lists));
        true
    }

    /// Tab: at the start of a paragraph it moves in, and an item into a list of its own;
    /// elsewhere a tab. With `back` the paragraph or item moves out.
    pub fn tab(&mut self, back: bool) -> bool {
        let at = self.now.cursor;
        if !self.range().is_empty() || self.paragraph(at).start != at {
            return self.insert("\t");
        }
        self.change(false, false, |e| {
            let (attrs, mut lists) = e.look(at);
            if back && lists.len() > 1 {
                return e.leave_list(at);
            }
            if let Some(l) = lists.last_mut() {
                // The first item has none before it that could take it in.
                if !back && l.opens == Opens::Item {
                    l.opens = Opens::Nothing;
                    let list = with_attribute(&l.list, "StartIndex", None);
                    lists.push(ListLevel { opens: Opens::List, list, item: String::new() });
                    e.set_look(at, &(attrs, lists));
                }
                return;
            }
            let (first, left) = indents(&attrs);
            let attrs = match (back, first > 0.0) {
                (false, false) => with_attribute(&attrs, "TextIndent", Some("20")),
                (false, true) => margin(&attrs, left + INDENT),
                (true, _) if left > 0.0 => margin(&attrs, (left - INDENT).max(0.0)),
                (true, _) => with_attribute(&attrs, "TextIndent", None),
            };
            e.set_look(at, &(attrs, lists));
        })
    }

    /// Make the selected paragraphs items of a list with this marker (`Disc`, `Decimal`), or take
    /// them out of it if they all are.
    pub fn toggle_list(&mut self, marker: &str) -> bool {
        let r = self.range();
        let mut at = vec![self.paragraph(r.start).start];
        at.extend((r.start..r.end).filter(|i| self.now.chars[*i].0 == PARAGRAPH).map(|i| i + 1));
        let is = |e: &Self, i: usize| e.look(i).1.last().map(|l| l.marker() == marker);
        self.change(false, false, |e| {
            if at.iter().all(|i| is(e, *i) == Some(true)) {
                at.iter().for_each(|i| e.leave_list(*i));
                return;
            }
            let list = format!(" MarkerStyle=\"{marker}\"");
            let mut first = true;
            for &i in &at {
                let (attrs, mut lists) = e.look(i);
                if lists.is_empty() {
                    let opens = if first { Opens::List } else { Opens::Item };
                    lists.push(ListLevel { opens, list: list.clone(), item: String::new() });
                    e.set_look(i, &(attrs, lists));
                } else {
                    // The whole list gets it, from the paragraph it begins with.
                    let level = lists.len() - 1;
                    let begins =
                        |i: usize| e.look(i).1.get(level).is_some_and(|l| l.opens == Opens::List);
                    let mut i = i;
                    while !begins(i) && i > 0 {
                        i = e.paragraph(i - 1).start;
                    }
                    let (attrs, mut lists) = e.look(i);
                    if let Some(l) = lists.get_mut(level) {
                        l.list.clone_from(&list);
                    }
                    e.set_look(i, &(attrs, lists));
                }
                first = false;
            }
        })
    }

    /// The marker of the innermost list the cursor is in.
    pub fn marker(&self) -> Option<String> {
        self.look(self.now.cursor).1.last().map(|l| l.marker().to_owned())
    }
}

/// `attrs` with this much room on the left.
fn margin(attrs: &str, left: f64) -> String {
    let old = attribute(attrs, "Margin").unwrap_or("0,0,0,0");
    let rest = old.split_once(',').map_or("0,0,0", |r| r.1);
    let none = left == 0.0 && rest == "0,0,0";
    with_attribute(attrs, "Margin", (!none).then(|| format!("{left},{rest}")).as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> TextEditor {
        let mut e = TextEditor::new(&Text::default());
        for c in s.chars() {
            e.insert(&c.to_string());
        }
        e
    }

    fn shown(e: &TextEditor) -> String {
        e.text(&Text::default()).paragraphs.join("|")
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-20.
    #[test]
    fn words_selections_and_undo() {
        let mut e = typed("eins zwei");
        e.delete(false, true);
        e.insert("X");
        assert_eq!(shown(&e), "eins X");
        let mut e = typed("eins zwei");
        e.go(0, false);
        e.delete(true, true);
        e.insert("X");
        assert_eq!(shown(&e), "Xzwei");
        // Typing is undone as a whole, up to where the cursor was moved.
        let mut e = typed("abc def ghi");
        assert!(e.undo());
        assert!(e.is_empty());
        let mut e = typed("abc");
        e.step(false, false, false);
        e.insert("X");
        e.undo();
        assert_eq!(shown(&e), "abc");
        e.redo();
        assert_eq!(shown(&e), "abXc");
        let mut e = typed("eins zwei");
        e.step(false, true, false);
        e.insert("X");
        e.go(0, true);
        e.insert("Y");
        assert_eq!(shown(&e), "Yzwei");
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-20.
    #[test]
    fn steps_of_undo() {
        let undone = |s: &str, n| {
            let mut e = typed(s);
            (0..n).for_each(|_| assert!(e.undo()));
            shown(&e)
        };
        assert_eq!(undone("a\u{2029}b\u{2029}c", 3), "a|");
        assert_eq!(undone("abc\ndef", 2), "abc");
        assert_eq!(undone("abc\tdef", 1), "");
        assert_eq!(undone("abc\u{2029}\u{2029}", 1), "abc|");
        let mut e = typed("abcd");
        e.delete(false, false);
        e.delete(false, false);
        e.undo();
        assert_eq!(shown(&e), "abc");
        // Typing over a selection is one step.
        e.go(1, true);
        e.insert("X");
        e.insert("Y");
        assert_eq!(shown(&e), "aXY");
        e.undo();
        assert_eq!(shown(&e), "abc");
    }

    #[test]
    fn paragraphs_split_and_join() {
        let mut e = typed("abc\u{2029}\u{2029}def");
        assert_eq!(shown(&e), "abc||def");
        e.go(3, false);
        e.delete(true, false);
        assert_eq!(shown(&e), "abc|def");
        e.select_all();
        assert_eq!(e.selected().map(|t| t.paragraphs), Some(vec!["abc".into(), "def".into()]));
        e.delete(false, false);
        assert!(e.is_empty() && !e.delete(false, false));
    }

    /// Paragraphs with `*` or `#` for each list around them, and a `-` where one goes on with the
    /// item before it.
    fn listed(e: &TextEditor) -> String {
        let t = e.text(&Text::default());
        let one = |(p, f): (&String, &ParagraphFormat)| {
            let mark = |l: &ListLevel| if l.marker() == "Disc" { '*' } else { '#' };
            let marks: String = f.lists.iter().map(mark).collect();
            let on = f.lists.last().is_some_and(|l| l.opens == Opens::Nothing);
            format!("{marks}{}{p}", if on { "-" } else { "" })
        };
        t.paragraphs.iter().zip(&t.formats).map(one).collect::<Vec<_>>().join("|")
    }

    fn keys(e: &mut TextEditor, s: &str) {
        for c in s.chars() {
            match c {
                '\n' => e.enter(),
                '\t' => e.tab(false),
                '<' => e.tab(true),
                '*' => e.toggle_list("Disc"),
                '#' => e.toggle_list("Decimal"),
                '⌫' => e.delete(false, false),
                c => e.insert(&c.to_string()),
            };
        }
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-23.
    #[test]
    fn lists_as_in_mathcad() {
        let after = |s: &str| {
            let mut e = typed("");
            keys(&mut e, s);
            e
        };
        assert_eq!(listed(&after("a*b\nc\n\nd\n#e\nf\tg")), "*ab|*c|d|#e|#f\tg");
        assert_eq!(listed(&after("*a\n\tb\nc\n\nd\n\ne")), "*a|**b|**c|*d|e");
        assert_eq!(listed(&after("#a\n\tb\n<c")), "#a|##b|#c");
        // The first item cannot go into another one.
        assert_eq!(listed(&after("*\ta")), "*a");
        assert_eq!(listed(&after("*a\nb\n\nc*")), "*a|*b|*c");
        assert_eq!(
            after("*a\nb\n\nc*").text(&Text::default()).formats[2].lists[0].opens,
            Opens::List
        );
        // Backspace at the start of an item: into the one before, then out of the list.
        let mut e = after("*a\nb\nc");
        e.go(2, false);
        e.delete(false, false);
        assert_eq!(listed(&e), "*a|*-b|*c");
        e.delete(false, false);
        assert_eq!(listed(&e), "*a|b|*c");
        e.undo();
        e.undo();
        assert_eq!(listed(&e), "*a|*b|*c");
        // Another marker is for the whole list, none only for the selected items.
        e.toggle_list("Decimal");
        assert_eq!(listed(&e), "#a|#b|#c");
        e.toggle_list("Decimal");
        assert_eq!(listed(&e), "#a|b|#c");
        let mut e = after("a\nb\nc");
        e.go(3, true);
        e.toggle_list("Decimal");
        assert_eq!(listed(&e), "a|#b|#c");
        e.toggle_list("Disc");
        assert_eq!(listed(&e), "a|*b|*c");
        e.toggle_list("Disc");
        assert_eq!(listed(&e), "a|b|c");
        // Copied items stay items; what is behind them does not become one.
        let mut from = after("#a\nb\nc");
        from.select_all();
        let mut e = after("x");
        e.paste_text(&from.selected().unwrap(), from.selects_end());
        assert_eq!(listed(&e), "xa|#b|#c|");
        let mut e = after("");
        e.paste_text(&from.selected().unwrap(), from.selects_end());
        assert_eq!(listed(&e), "#a|#b|#c");
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-23.
    #[test]
    fn tab_moves_a_paragraph_in_and_backspace_out() {
        let mut e = typed("");
        let attrs = |e: &TextEditor| e.text(&Text::default()).formats[0].attrs.clone();
        keys(&mut e, "\t");
        assert_eq!(attrs(&e), " TextIndent=\"20\"");
        keys(&mut e, "\t\ta");
        assert_eq!(indents(&attrs(&e)), (20.0, 40.0));
        assert_eq!(attribute(&attrs(&e), "Margin"), Some("40,0,0,0"));
        e.go(0, false);
        for expected in [(0.0, 40.0), (0.0, 20.0), (0.0, 0.0)] {
            e.delete(false, false);
            assert_eq!(indents(&attrs(&e)), expected);
        }
        assert_eq!(attrs(&e), "");
        assert!(!e.delete(false, false));
    }

    fn formula(id: u32, name: &str) -> Region {
        let math = hypatia_model::Math {
            expr: hypatia_model::Expr::id(name),
            result: Default::default(),
            format: None,
            kept: None,
        };
        let frame = Default::default();
        Region { id, frame, content: hypatia_model::Content::Math(math) }
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-23.
    #[test]
    fn a_formula_is_one_character_and_a_word() {
        let mut e = typed("ab ");
        e.insert_formula(formula(5, "x"));
        keys(&mut e, "cd");
        assert_eq!(shown(&e), "ab \u{FFFC}cd");
        assert_eq!((e.place_of(5), e.formula(3).map(|f| f.id)), (Some(3), Some(5)));
        // Changed, undone, and changed again.
        assert!(e.set_formula(3, formula(5, "y")) && !e.set_formula(3, formula(5, "y")));
        assert_eq!(e.text(&Text::default()).formulas, [formula(5, "y")]);
        e.undo();
        assert_eq!(e.text(&Text::default()).formulas, [formula(5, "x")]);
        e.go(0, false);
        for to in [3, 4, 6] {
            e.step(true, true, false);
            assert_eq!(e.cursor(), to);
        }
        for to in [4, 3, 0] {
            e.step(false, true, false);
            assert_eq!(e.cursor(), to);
        }
        e.go(4, false);
        e.delete(false, false);
        assert_eq!(shown(&e), "ab cd");
        assert!(e.text(&Text::default()).formulas.is_empty());
        e.undo();
        // The spaces behind it are a stop of their own.
        let mut spaced = typed("ab ");
        spaced.insert_formula(formula(5, "x"));
        keys(&mut spaced, " cd");
        spaced.go(0, false);
        for to in [3, 4, 5, 7] {
            spaced.step(true, true, false);
            assert_eq!(spaced.cursor(), to);
        }
        for to in [5, 4, 3, 0] {
            spaced.step(false, true, false);
            assert_eq!(spaced.cursor(), to);
        }
        // Copied it comes along; the sign alone is not typed.
        e.go(2, false);
        e.go(5, true);
        let part = e.selected().unwrap();
        assert_eq!((part.paragraphs[0].as_str(), part.formulas.len()), (" \u{FFFC}c", 1));
        let mut other = typed("\u{FFFC}");
        assert!(other.is_empty());
        other.paste_text(&part, false);
        assert_eq!(other.text(&Text::default()).formulas, part.formulas);
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-23.
    #[test]
    fn a_whole_paragraph_is_copied_with_its_end() {
        let pasted = |from: &str, r: Range<usize>, into: &str, at: usize| {
            let mut a = typed(from);
            a.go(r.start, false);
            a.go(r.end, true);
            let mut b = typed(into);
            b.go(at, false);
            b.paste_text(&a.selected().unwrap(), a.selects_end());
            keys(&mut b, "R");
            shown(&b).replace(PARAGRAPH, "|")
        };
        assert_eq!(pasted("ab cd", 0..5, "Q", 1), "Qab cd|R");
        assert_eq!(pasted("ab cd", 0..5, "QS", 1), "Qab cd|RS");
        assert_eq!(pasted("ab cd", 3..5, "Q", 1), "QcdR");
        assert_eq!(pasted("ab\u{2029}cd", 1..5, "Q", 1), "Qb|cd|R");
        assert_eq!(pasted("ab\u{2029}cd", 0..2, "Q", 1), "Qab|R");
        assert_eq!(pasted("ab", 0..2, "Q\u{2029}\u{2029}S", 2), "Q|ab|R|S");
        assert_eq!(pasted("ab", 0..2, "", 0), "abR");
    }

    #[test]
    fn formatting_stays_with_its_characters() {
        let bold = ParagraphFormat {
            attrs: " A=\"1\"".into(),
            lists: vec![],
            runs: vec![(2, " n".into()), (2, " b".into())],
        };
        let text = Text {
            paragraphs: vec!["abcd".into(), "e".into()],
            formats: vec![
                bold,
                ParagraphFormat {
                    attrs: String::new(),
                    lists: vec![],
                    runs: vec![(1, " n".into())],
                },
            ],
            part: Some("p".into()),
            ..Text::default()
        };
        let mut e = TextEditor::new(&text);
        assert_eq!(e.text(&text), text);
        e.go(3, false);
        e.insert("X\u{2029}Y");
        let t = e.text(&text);
        assert_eq!(t.paragraphs, ["abcX", "Yd", "e"]);
        assert_eq!(t.formats[0].runs, [(2, " n".to_owned()), (2, " b".to_owned())]);
        assert_eq!(
            (t.formats[1].attrs.as_str(), &t.formats[1].runs),
            (" A=\"1\"", &vec![(2, " b".to_owned())])
        );
        assert_eq!(t.part, text.part);
    }
}
