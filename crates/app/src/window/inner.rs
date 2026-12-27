//! Formulas in texts: from the text into them and back, as recorded in Mathcad (recordings,
//! set 24).
use super::{App, Editing, Host, Writing};
use crate::sheet::Field;
use hypatia_edit::{Command, Editor};
use hypatia_model::{Content, Expr, Region, ResultFormat};

impl Editing {
    /// Which formula of its region this is.
    pub(super) fn field(&self) -> Field {
        match (&self.host, self.slot) {
            (Some(h), _) => Field::Text(h.id),
            (None, Some(s)) => Field::Plot(s),
            (None, None) => Field::Own,
        }
    }
}

fn math_of(r: &Region) -> Option<(&Expr, &Option<ResultFormat>)> {
    match &r.content {
        Content::Math(m) => Some((&m.expr, &m.format)),
        _ => None,
    }
}

impl App {
    /// From the text into the formula behind the place `at`, to its start or end. Returns whether
    /// there is one.
    pub(super) fn enter_formula(&mut self, at: usize, end: bool) -> bool {
        let Some(mut w) = self.writing.take() else { return false };
        let id = w.editor.formula(at).map(|f| f.id);
        let start = id
            .and_then(|id| self.sheet.worksheet.region(id))
            .and_then(math_of)
            .map(|(e, f)| (e.clone(), f.clone()));
        let (Some(id), Some(start)) = (id, start) else {
            self.writing = Some(w);
            return false;
        };
        w.editor.go(at, false);
        let mut editor = Editor::new(start.0.clone());
        editor.run(if end { &Command::End } else { &Command::Home });
        let region = w.region;
        let host = Some(Box::new(Host { writing: w, at, id, start }));
        self.editing =
            Some(Editing { region, editor, before: None, new_at: None, slot: None, host });
        self.crosshair = None;
        self.sync_plot_edit();
        true
    }

    /// From a formula in a text back into the text, in front of the formula or behind it. Whatever
    /// was changed in it is one step to undo there. Returns whether the cursor was in one.
    pub(super) fn leave_formula(&mut self, behind: bool) -> bool {
        if self.editing.as_ref().is_some_and(|e| e.host.is_some()) {
            self.tidy_formula();
        }
        let Some(e) = self.editing.take_if(|e| e.host.is_some()) else { return false };
        let Some(host) = e.host else { return false };
        let Host { writing: mut w, at, id, start } = *host;
        if let Some(r) = self.sheet.worksheet.region(id)
            && math_of(r).is_some_and(|(e, f)| (e, f) != (&start.0, &start.1))
        {
            w.editor.set_formula(at, r.clone());
            w.editor.set_places(self.sheet.places());
            w.note();
        }
        w.editor.go(at + usize::from(behind), false);
        (w.column, w.line_end) = (None, false);
        self.writing = Some(w);
        self.sync_plot_edit();
        true
    }

    /// Strg+Umschalt+M in a text: an empty formula in place of the selection, with the cursor in it.
    pub(super) fn insert_formula(&mut self) {
        self.put_formula(self.sheet.new_formula());
        if let Some(at) = self.writing.as_ref().and_then(|w| w.editor.cursor().checked_sub(1)) {
            self.enter_formula(at, true);
        }
    }

    /// `f` into the text, with the cursor behind it.
    pub(super) fn put_formula(&mut self, f: Region) {
        if let Some(w) = &mut self.writing {
            w.editor.insert_formula(f);
            self.written();
        }
    }

    /// Strg+Z in a formula of a text with nothing left to undo there: go on in the text.
    pub(super) fn undo_in_text(&mut self) -> bool {
        self.leave_formula(true) && self.undo_text()
    }

    /// One step back in the text, or the steps outside if it has none.
    pub(super) fn undo_text(&mut self) -> bool {
        if self.writing.as_mut().is_some_and(|w| w.editor.undo()) {
            self.take_over(true);
        } else {
            self.undo_regions();
        }
        true
    }

    /// Remove the formula of the text the cursor is in.
    pub(super) fn delete_formula(&mut self) {
        if self.leave_formula(true)
            && let Some(w) = &mut self.writing
        {
            w.editor.delete(false, false);
            self.written();
        }
    }
}

impl Writing {
    /// What the sheet has now is what the editor holds.
    pub(super) fn note(&mut self) {
        self.last = self.editor.text(&self.last);
    }
}
