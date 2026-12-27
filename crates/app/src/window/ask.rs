//! Questions that have to be answered before anything else happens, as otherwise work could be lost: on
//! closing (as in Mathcad), and when a worksheet cannot simply be saved.
use super::{App, Msg};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, opaque, rich_text, row, span, text};
use iced::{Center, Color, Element, Fill};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    /// The window is to be closed, and there are changes.
    Close,
    /// Somebody else has written to this file since.
    Changed(PathBuf),
    /// This name got its ending after the dialog, so nobody has asked yet.
    Exists(PathBuf),
    /// Not saved there, and why. The last is whether it was to be overwritten.
    Failed(PathBuf, String, bool),
    /// Changes from before that do not go with the file any more are here now.
    Found(Vec<PathBuf>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Save,
    Discard,
    SaveAs,
    Overwrite,
    Retry,
    Open,
    Cancel,
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

impl Question {
    fn words(&self, sheet: &str) -> String {
        match self {
            Self::Close => format!("Möchten Sie die Änderungen an {sheet} speichern?"),
            Self::Changed(p) => format!(
                "{} wurde inzwischen in einem anderen Fenster oder Programm geändert.\n\n\
                 Beim Überschreiben bleibt die andere Fassung als Sicherung (.bak) daneben.",
                name(p)
            ),
            Self::Exists(p) => format!("{} gibt es schon.", name(p)),
            Self::Failed(p, why, _) => format!("{} wurde nicht gespeichert.\n\n{why}", name(p)),
            Self::Found(all) => {
                let all: Vec<_> = all.iter().map(|p| p.display().to_string()).collect();
                format!(
                    "Von früher gibt es noch Änderungen, die nie gespeichert wurden. Sie passen nicht mehr \
                     zu dieser Datei und liegen jetzt hier:\n\n{}",
                    all.join("\n")
                )
            }
        }
    }

    /// With the letter that picks it. The first one is what Enter does.
    fn answers(&self) -> &'static [(Answer, &'static str, char)] {
        const CANCEL: (Answer, &str, char) = (Answer::Cancel, "Abbrechen", 'a');
        const SAVE_AS: (Answer, &str, char) = (Answer::SaveAs, "Speichern unter …", 's');
        match self {
            Self::Close => &[
                (Answer::Save, "Speichern", 's'),
                (Answer::Discard, "Nicht speichern", 'n'),
                CANCEL,
            ],
            Self::Changed(_) | Self::Exists(_) => {
                &[SAVE_AS, (Answer::Overwrite, "Überschreiben", 'ü'), CANCEL]
            }
            Self::Failed(..) => &[SAVE_AS, (Answer::Retry, "Noch einmal", 'n'), CANCEL],
            Self::Found(_) => &[(Answer::Open, "Öffnen", 'ö'), (Answer::Cancel, "OK", 'o')],
        }
    }
}

impl App {
    pub(super) fn ask(&mut self, q: Question) {
        (self.asked, self.answer) = (Some(q), 0);
        (self.menu, self.tips, self.alt_alone) = (None, None, false);
        // Else the letters go into the search. There is no such field.
        self.ask_focus = Some("none");
    }

    /// Strg+W, or the button of the window.
    pub(super) fn close(&mut self) {
        match self.asked {
            Some(_) => {}
            None if self.changed => self.ask(Question::Close),
            None => self.closing = true,
        }
    }

    pub(super) fn answered(&mut self, a: Answer) {
        let Some(q) = self.asked.take() else { return };
        match a {
            Answer::Cancel => self.leaving = false,
            Answer::Discard => {
                // Else it would come after it is removed.
                self.copied(true);
                self.unsaved.forget();
                (self.changed, self.closing) = (false, true);
            }
            Answer::Save => {
                self.leaving = true;
                match self.path.clone() {
                    Some(path) => self.save_to(path),
                    None => self.ask_save_as(),
                }
            }
            Answer::SaveAs => self.ask_save_as(),
            Answer::Overwrite | Answer::Retry => match q {
                Question::Changed(path) | Question::Exists(path) => self.store(path, true),
                Question::Failed(path, _, over) => self.store(path, over),
                _ => {}
            },
            Answer::Open => {
                if let Question::Found(all) = q {
                    all.iter().for_each(|p| self.open_other(p));
                }
            }
        }
    }

    /// Every key that is pressed while there is a question.
    pub(super) fn question_key(&mut self, key: &Key, mods: keyboard::Modifiers) {
        let Some(q) = &self.asked else { return };
        let all = q.answers();
        let by = |n: usize| (self.answer + n) % all.len();
        match key {
            Key::Named(Named::Escape) => self.answered(Answer::Cancel),
            Key::Named(Named::Enter | Named::Space) if !mods.control() => {
                self.answered(all[self.answer].0);
            }
            Key::Named(Named::Tab) if mods.shift() => self.answer = by(all.len() - 1),
            Key::Named(Named::ArrowLeft | Named::ArrowUp) => self.answer = by(all.len() - 1),
            Key::Named(Named::Tab | Named::ArrowRight | Named::ArrowDown) => self.answer = by(1),
            Key::Character(c) if !mods.control() => {
                let c = c.to_lowercase();
                if let Some(a) = all.iter().find(|a| c.starts_with(a.2)) {
                    self.answered(a.0);
                }
            }
            _ => {}
        }
    }

    /// In the middle of the window. Nothing else can be clicked.
    pub(super) fn question_view(&self, q: &Question) -> Element<'_, Msg> {
        let mut answers = row![Space::new().width(Fill)].spacing(8);
        for (i, (a, label, letter)) in q.answers().iter().enumerate() {
            let at = label.to_lowercase().find(*letter).unwrap_or(0);
            let end = at + letter.len_utf8();
            let label = rich_text::<(), Msg, _, _>([
                span(&label[..at]),
                span(&label[at..end]).underline(true),
                span(&label[end..]),
            ]);
            let picked = i == self.answer;
            let b = button(label.size(13)).padding([5, 14]).on_press(Msg::Answer(*a));
            answers = answers.push(b.style(move |_, state| {
                let over = state == button::Status::Hovered;
                let (ground, edge) = if picked { (0.90, 0.35) } else { (0.96, 0.7) };
                let ground = if over { 0.86 } else { ground };
                button::Style {
                    background: Some(Color::from_rgb(ground, ground + 0.02, 1.0).into()),
                    text_color: Color::from_rgb(0.1, 0.1, 0.1),
                    border: iced::border::color(Color::from_rgb(edge, edge + 0.08, edge + 0.2))
                        .width(1.0)
                        .rounded(3),
                    ..Default::default()
                }
            }));
        }
        let words = text(q.words(&self.name)).size(14).width(Fill);
        let words = words.wrapping(text::Wrapping::WordOrGlyph);
        let panel = container(column![words, answers.align_y(Center)].spacing(20))
            .padding(18)
            .max_width(500)
            .style(|_| container::Style {
                background: Some(Color::WHITE.into()),
                text_color: Some(Color::from_rgb(0.1, 0.1, 0.1)),
                border: iced::border::color(Color::from_rgb(0.45, 0.5, 0.56)).width(1.0).rounded(4),
                ..Default::default()
            });
        let all = container(panel).center(Fill).padding(10).style(|_| container::Style {
            background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.25).into()),
            ..Default::default()
        });
        opaque(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::{GRID, Sheet};
    use crate::window::Tool;
    use hypatia_edit::Command;
    use iced::Point;
    use iced::keyboard::{Location, Modifiers, key::Code, key::Physical};
    use std::fs;

    const NONE: Modifiers = Modifiers::empty();

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hypatia-ask-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn open(file: &Path) -> App {
        let rec = file.parent().unwrap().join("rec/recovery.mcdx");
        App::with_recovery(Some(&file.to_path_buf()), rec).0
    }

    /// Without leaving the formula.
    fn typ(a: &mut App, row: f32, s: &str) {
        a.finish();
        a.crosshair = Some((GRID, row * GRID));
        a.edit(s.chars().map(Command::Char).collect());
    }

    fn send(a: &mut App, key: Key, code: Code, modifiers: Modifiers) {
        // `closing` is used up by `update`.
        a.handle(Msg::Key(keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: Physical::Code(code),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }));
    }

    fn letter(a: &mut App, c: &str, code: Code, mods: Modifiers) {
        send(a, Key::Character(c.into()), code, mods);
    }

    fn regions(file: &Path) -> usize {
        Sheet::open(file).unwrap().worksheet.regions.len()
    }

    /// Opened again after the program was killed.
    fn killed(mut a: App, file: &Path) -> App {
        let _ = a.update(Msg::Tick);
        a.copied(true);
        drop(a);
        open(file)
    }

    #[test]
    fn closing_asks_as_in_mathcad() {
        let file = temp("close").join("a.mcdx");
        let mut a = open(&file);
        a.close();
        assert!(a.closing && a.asked.is_none(), "nothing to save");
        let mut a = open(&file);
        typ(&mut a, 3.0, "a:1");
        letter(&mut a, "w", Code::KeyW, Modifiers::CTRL);
        assert_eq!(a.asked, Some(Question::Close));
        assert!(!a.closing && !file.exists());
        // Nothing else happens now.
        let before = a.sheet.worksheet.regions.clone();
        letter(&mut a, "x", Code::KeyX, NONE);
        letter(&mut a, "s", Code::KeyS, Modifiers::CTRL);
        a.handle(Msg::Press(Point::new(300.0, 300.0), NONE));
        a.handle(Msg::Tool(Tool::DeleteRegion));
        assert!(a.asked.is_some() && before == a.sheet.worksheet.regions && !file.exists());
        send(&mut a, Key::Named(Named::Escape), Code::Escape, NONE);
        assert!(a.asked.is_none() && !a.closing && a.changed);
        // The cursor is where it was.
        a.edit(vec![Command::Char('2')]);
        a.handle(Msg::Close);
        letter(&mut a, "s", Code::KeyS, NONE);
        assert!(a.closing && !a.changed, "{}", a.status);
        assert_eq!(Sheet::open(&file).unwrap().expr(0).unwrap().to_string(), "a := 12");
        // Not saved: the file stays, and the changes do not come back.
        let mut a = open(&file);
        typ(&mut a, 6.0, "b:1");
        let mut a = killed(a, &file);
        assert!(a.changed && a.sheet.worksheet.regions.len() == 2);
        a.handle(Msg::Close);
        send(&mut a, Key::Named(Named::Tab), Code::Tab, NONE);
        send(&mut a, Key::Named(Named::Enter), Code::Enter, NONE);
        assert!(a.closing);
        drop(a);
        let a = open(&file);
        assert!(!a.changed && a.sheet.worksheet.regions.len() == 1);
    }

    #[test]
    fn a_new_worksheet_is_closed_once_it_has_a_file() {
        let dir = temp("new");
        let mut a = App::with_recovery(None, dir.join("rec/recovery.mcdx")).0;
        typ(&mut a, 3.0, "1");
        a.close();
        a.answered(Answer::Save);
        assert!(a.ask_save && !a.closing);
        // The dialog was cancelled, or there is none: the window stays.
        a.handle(Msg::SaveAs(None));
        assert!(!a.closing && !a.leaving && a.status.contains("Strg+S"), "{}", a.status);
        a.close();
        a.answered(Answer::Save);
        // There is already one of this name, and the dialog did not know.
        let other = dir.join("Übung 2.5.mcdx");
        fs::write(&other, b"other").unwrap();
        a.handle(Msg::SaveAs(Some(dir.join("Übung 2.5"))));
        assert_eq!(a.asked, Some(Question::Exists(other.clone())));
        assert_eq!(fs::read(&other).unwrap(), b"other");
        a.answered(Answer::SaveAs);
        assert!(!a.closing);
        a.handle(Msg::SaveAs(Some(dir.join("Übung 2.6"))));
        assert!(a.closing && regions(&dir.join("Übung 2.6.mcdx")) == 1);
        assert_eq!(fs::read(&other).unwrap(), b"other");
    }

    #[test]
    fn what_somebody_else_has_written_is_not_overwritten() {
        let dir = temp("changed");
        let file = dir.join("a.mcdx");
        let mut a = open(&file);
        typ(&mut a, 3.0, "1");
        a.save();
        // Another window with the same file.
        let mut b = open(&file);
        assert!(b.status.contains("in einem anderen Fenster"), "{}", b.status);
        typ(&mut b, 6.0, "2");
        b.save();
        assert!(b.asked.is_none() && regions(&file) == 2);
        let theirs = fs::read(&file).unwrap();
        typ(&mut a, 9.0, "3");
        typ(&mut a, 12.0, "4");
        a.save();
        assert_eq!(a.asked, Some(Question::Changed(file.clone())));
        assert!(a.changed && fs::read(&file).unwrap() == theirs);
        a.answered(Answer::Cancel);
        a.save();
        letter(&mut a, "ü", Code::BracketLeft, NONE);
        assert!(!a.changed && a.asked.is_none(), "{}", a.status);
        assert_eq!(regions(&file), 3);
        let kept = fs::read_dir(&dir).unwrap().filter_map(|e| fs::read(e.unwrap().path()).ok());
        assert_eq!(kept.filter(|b| *b == theirs).count(), 1, "theirs is beside it");
        // Its own last version is no reason to ask, and neither is a file that is gone.
        typ(&mut a, 15.0, "5");
        a.save();
        fs::remove_file(&file).unwrap();
        typ(&mut a, 18.0, "6");
        a.save();
        assert!(a.asked.is_none() && regions(&file) == 5);
        // Both windows are killed with changes: both come back.
        typ(&mut a, 21.0, "7");
        typ(&mut b, 21.0, "8");
        for x in [&mut a, &mut b] {
            let _ = x.update(Msg::Tick);
            x.copied(true);
        }
        assert_ne!(a.unsaved.path, b.unsaved.path);
        drop((a, b));
        let c = open(&file);
        assert!(c.changed && c.sheet.worksheet.regions.len() == 6);
        let Some(Question::Found(others)) = &c.asked else { panic!("{:?}", c.asked) };
        // b had 1 and 2, and now 8.
        assert_eq!(others.iter().map(|p| regions(p)).collect::<Vec<_>>(), [3]);
        let _ = c.view();
        others.iter().for_each(|p| fs::remove_file(p).unwrap());
    }

    #[test]
    fn what_cannot_be_saved_is_said_and_can_go_elsewhere() {
        let dir = temp("failed");
        let stick = dir.join("stick");
        fs::create_dir(&stick).unwrap();
        let file = stick.join("a.mcdx");
        // Not on the stick: Windows would not let go of it.
        let mut a = App::with_recovery(Some(&file), dir.join("rec/recovery.mcdx")).0;
        typ(&mut a, 3.0, "1");
        a.save();
        assert!(!a.changed, "{}", a.status);
        // Pulled out.
        typ(&mut a, 6.0, "2");
        crate::files::rename(&stick, &dir.join("away")).unwrap();
        a.close();
        a.answered(Answer::Save);
        let failed = |a: &App| matches!(&a.asked, Some(Question::Failed(p, why, false)) if *p == file && why.contains("Ordner"));
        assert!(failed(&a) && a.changed && !a.closing && !stick.exists(), "{:?}", a.asked);
        let _ = a.view();
        a.answered(Answer::Retry);
        assert!(failed(&a));
        a.answered(Answer::SaveAs);
        assert!(a.ask_save);
        let other = dir.join("b.mcdx");
        a.handle(Msg::SaveAs(Some(other.clone())));
        assert!(a.closing && regions(&other) == 2, "{}", a.status);
    }

    #[test]
    fn a_read_only_worksheet_stays_as_it_is() {
        let file = temp("read-only").join("a.mcdx");
        let mut a = open(&file);
        typ(&mut a, 3.0, "1");
        a.save();
        let mut mode = fs::metadata(&file).unwrap().permissions();
        mode.set_readonly(true);
        fs::set_permissions(&file, mode).unwrap();
        if fs::OpenOptions::new().write(true).open(&file).is_ok() {
            // Root may do everything.
            return;
        }
        let before = fs::read(&file).unwrap();
        typ(&mut a, 6.0, "2");
        a.save();
        assert!(matches!(a.asked, Some(Question::Failed(..))) && a.changed);
        assert_eq!(fs::read(&file).unwrap(), before);
    }

    /// Letters are kept while the cursor is still in the formula or the text.
    #[test]
    fn a_killed_program_loses_nothing_that_was_typed() {
        let file = temp("killed").join("a.mcdx");
        let mut a = open(&file);
        typ(&mut a, 3.0, "a:21*2");
        assert!(a.editing.is_some());
        let mut a = killed(a, &file);
        assert_eq!(a.sheet.expr(0).unwrap().to_string(), "a := 21*2");
        a.crosshair = Some((GRID, 6.0 * GRID));
        a.new_text(false);
        a.write("grün");
        assert!(a.writing.is_some());
        let mut a = killed(a, &file);
        let text = |a: &App| match &a.sheet.worksheet.regions[1].content {
            hypatia_model::Content::Text(t) => format!("{t:?}").contains("grün"),
            _ => false,
        };
        assert!(text(&a));
        a.save();
        // In the middle of writing the next copy: the last one is still whole.
        a.write("!");
        typ(&mut a, 9.0, "5");
        let mut a = killed(a, &file);
        fs::write(a.unsaved.path.with_file_name(".hypatia-1-1.tmp"), b"half").unwrap();
        a.handle(Msg::Tick);
        let a = killed(a, &file);
        assert!(a.changed && text(&a) && a.sheet.worksheet.regions.len() == 3);
    }

    #[test]
    fn a_copy_that_brings_the_program_down_is_put_aside() {
        let dir = temp("loop");
        let file = dir.join("absturz.mcdx");
        let mut a = open(&file);
        typ(&mut a, 3.0, "1");
        a.save();
        typ(&mut a, 6.0, "2");
        // It ends before two seconds are over.
        let a = killed(a, &file);
        assert!(a.changed && a.asked.is_none());
        drop(a);
        let a = open(&file);
        assert!(!a.changed && a.sheet.worksheet.regions.len() == 1);
        let Some(Question::Found(all)) = &a.asked else { panic!() };
        assert_eq!(regions(&all[0]), 2);
        fs::remove_file(&all[0]).unwrap();
        // One that cannot be opened is not thrown away either.
        let place = a.unsaved.path.clone();
        drop(a);
        fs::write(&place, b"no worksheet").unwrap();
        let a = open(&file);
        let Some(Question::Found(all)) = &a.asked else { panic!() };
        assert_eq!(fs::read(&all[0]).unwrap(), b"no worksheet");
        fs::remove_file(&all[0]).unwrap();
        assert!(!a.changed && a.sheet.worksheet.regions.len() == 1);
    }

    #[test]
    fn the_pdf_of_somebody_else_stays() {
        let dir = temp("pdf");
        let file = dir.join("Angabe.mcdx");
        let (theirs, ours) = (dir.join("Angabe.pdf"), dir.join("Angabe-hypatia.pdf"));
        fs::write(&theirs, b"%PDF-1.7 from elsewhere").unwrap();
        let mut a = open(&file);
        typ(&mut a, 3.0, "1");
        for _ in 0..2 {
            a.pdf = None;
            a.pdf_to(Some(a.pdf_proposed()));
            assert!(a.status.contains("Angabe-hypatia.pdf"), "{}", a.status);
        }
        assert_eq!(fs::read(&theirs).unwrap(), b"%PDF-1.7 from elsewhere");
        assert!(ours.exists() && !dir.join("Angabe-hypatia-2.pdf").exists());
        // Its own is written again.
        fs::rename(&ours, &theirs).unwrap();
        a.pdf = None;
        a.pdf_to(Some(a.pdf_proposed()));
        assert!(!ours.exists());
    }

    #[test]
    fn what_was_said_on_opening_does_not_hide_the_rest() {
        let file = temp("message").join("a.mcdx");
        fs::write(&file, b"no worksheet").unwrap();
        let mut a = open(&file);
        assert!(a.message.is_some());
        letter(&mut a, "1", Code::Digit1, NONE);
        assert!(a.message.is_none());
    }
}
