//! Saving and reading back gives the same worksheet.
use hypatia_mcdx::Document;
use hypatia_model::{
    Content, Expr, Frame, Ident, Label, ListLevel, Math, MathResult, NumberStyle, Op, Opens,
    ParagraphFormat, RawXml, Region, ResultFormat, Settings, Side, Text, Worksheet,
};
use std::io::{Cursor, Read, Write};

fn math(id: u32, top: f64, expr: Expr, value: Option<&str>) -> Region {
    Region {
        id,
        frame: Frame {
            left: 18.9,
            top,
            actual_width: 40.0,
            actual_height: 20.0,
            ..Frame::default()
        },
        content: Content::Math(Math {
            expr,
            result: MathResult {
                status: Some("Synchronized".into()),
                value: value.map(Expr::real),
                tried: false,
            },
            format: None,
            kept: None,
        }),
    }
}

fn every_kind() -> Vec<Expr> {
    let n = Expr::real;
    let x = || Expr::Id {
        name: Ident::with_sub("x", "unten & <oben>"),
        label: Some(Label::Variable),
        contextual: true,
    };
    let f = Expr::Id { name: Ident::new("qnorm"), label: Some(Label::Function), contextual: true };
    let ops = [
        Op::Plus,
        Op::Minus,
        Op::Mult,
        Op::Scale,
        Op::Div,
        Op::Pow,
        Op::NthRoot,
        Op::Equal,
        Op::NotEqual,
        Op::Less,
        Op::LessOrEqual,
        Op::Greater,
        Op::GreaterOrEqual,
        Op::And,
        Op::Or,
        Op::Xor,
        Op::InlineDiv,
    ];
    let mut all: Vec<Expr> =
        ops.iter().map(|op| Expr::define(x(), Expr::apply(*op, [n("1"), x()]))).collect();
    for op in [Op::Neg, Op::Not, Op::Sqrt, Op::Factorial, Op::Percent, Op::Abs, Op::Norm] {
        all.push(Expr::eval(Expr::apply(op, [n("2")])));
    }
    all.push(Expr::define(
        Expr::id("z"),
        Expr::Eval {
            expr: Box::new(Expr::call(f.clone(), [n("0.2"), n("0"), n("1")])),
            unit: Some(Box::new(Expr::Placeholder)),
        },
    ));
    all.push(Expr::call(f, [Expr::Parens(Box::new(n("1")))]));
    all.push(Expr::Define { lhs: Box::new(x()), rhs: Box::new(n("7")), global: true });
    all.push(Expr::define(
        Expr::id("μ"),
        Expr::eval(Expr::SymEval {
            expr: Box::new(Expr::apply(Op::Equal, [Expr::id("z"), Expr::id("μ")])),
            command: Some(Box::new(Expr::Sequence(vec![Expr::id("solve"), Expr::id("μ")]))),
            result: Some(Box::new(n("2.4345721982449042098"))),
        }),
    ));
    let big = |op, args: Vec<Expr>| Expr::apply(op, args);
    all.push(big(Op::Derivative, vec![Expr::id("x"), n("2"), Expr::id("f")]));
    all.push(big(Op::PartDerivative, vec![Expr::id("x"), Expr::Placeholder, Expr::id("f")]));
    all.push(Expr::eval(big(Op::Integral, vec![n("1"), n("2"), Expr::id("f"), Expr::id("x")])));
    for side in [Side::Both, Side::Left, Side::Right] {
        all.push(big(Op::Limit(side), vec![Expr::id("x"), n("0"), Expr::id("f")]));
    }
    all.push(big(Op::Integral, vec![n("1"), Expr::id("∞"), Expr::id("f"), Expr::id("x")]));
    all.push(big(
        Op::Summation,
        vec![Expr::apply(Op::Equal, [Expr::id("k"), n("1")]), n("9"), Expr::id("k")],
    ));
    all.push(big(Op::Product, vec![Expr::id("k"), Expr::Placeholder, Expr::Placeholder]));
    all.push(Expr::eval(Expr::apply(Op::Plus, [n("3"), n("4i")])));
    all.push(Expr::eval(Expr::apply(Op::Mult, [n("2.5j"), Expr::apply(Op::Neg, [n("1i")])])));
    all.push(Expr::Str("a \"b\" & c".into()));
    all.push(Expr::Placeholder);
    all.push(Expr::Raw(RawXml(r#"<ml:frobnicate xmlns:ml="http://schemas.mathsoft.com/math50"><ml:real>1</ml:real></ml:frobnicate>"#.into())));
    all
}

#[test]
fn a_new_worksheet_survives_saving() {
    let regions = every_kind()
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            let kept = i % 3 == 0 && !matches!(e, Expr::Define { global: true, .. });
            math(i as u32, 20.0 * (i + 1) as f64, e, kept.then_some("1.5"))
        })
        .collect();
    let ws = Worksheet { regions, ..Worksheet::default() };
    let bytes = Document::default().save(&ws).unwrap();
    let back = hypatia_mcdx::read_bytes(&bytes).unwrap();
    assert_eq!(back.settings, ws.settings);
    assert_eq!(back.regions.len(), ws.regions.len());
    for (a, b) in ws.regions.iter().zip(&back.regions) {
        assert_eq!(a, b, "region {}", a.id);
    }
    // And once more: saving what was read changes nothing.
    let again = Document::from_bytes(bytes.clone()).unwrap().save(&back).unwrap();
    assert_eq!(hypatia_mcdx::read_bytes(&again).unwrap(), back);
}

#[test]
fn complex_results_are_stored_as_mathcad_does() {
    let n = Expr::real;
    let neg = |e: Expr| Expr::apply(Op::Neg, [e]);
    let values = [
        Expr::apply(Op::Plus, [n("3"), n("4i")]),
        Expr::apply(Op::Minus, [n("1"), n("2i")]),
        Expr::apply(Op::Plus, [neg(n("0.5")), n("1i")]),
        neg(n("2i")),
    ];
    let regions = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let mut r = math(i as u32, 20.0 * (i + 1) as f64, Expr::eval(n("1")), None);
            if let Content::Math(m) = &mut r.content {
                m.result.value = Some(v.clone());
            }
            r
        })
        .collect();
    let ws = Worksheet { regions, ..Worksheet::default() };
    let bytes = Document::default().save(&ws).unwrap();
    assert_eq!(hypatia_mcdx::read_bytes(&bytes).unwrap().regions, ws.regions);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut z.by_name("mathcad/result.xml").unwrap(), &mut xml).unwrap();
    assert!(xml.contains("<ml:complex><ml:real>3</ml:real><ml:imag>4</ml:imag></ml:complex>"));
    assert!(xml.contains("<ml:complex><ml:real>1</ml:real><ml:imag>-2</ml:imag></ml:complex>"));
    assert!(xml.contains("<ml:complex><ml:real>-0.5</ml:real><ml:imag>1</ml:imag></ml:complex>"));
    assert!(xml.contains(r#"<ml:imag symbol="i">-2</ml:imag>"#));
}

/// Recorded: `<resultData … />` for `gg≡7`, a value for `gg:=7`.
#[test]
fn a_global_definition_is_saved_without_its_value() {
    let save = |global: bool| {
        let (lhs, rhs) = (Box::new(Expr::id("g")), Box::new(Expr::real("7")));
        let region = math(0, 20.0, Expr::Define { lhs, rhs, global }, Some("7"));
        let ws = Worksheet { regions: vec![region], ..Worksheet::default() };
        let bytes = Document::default().save(&ws).unwrap();
        match hypatia_mcdx::read_bytes(&bytes).unwrap().regions.remove(0).content {
            Content::Math(m) => (m.expr, m.result.value),
            c => panic!("{c:?}"),
        }
    };
    assert!(matches!(save(true), (Expr::Define { global: true, .. }, None)));
    assert!(matches!(save(false), (Expr::Define { global: false, .. }, Some(_))));
}

#[test]
fn a_result_format_survives_saving() {
    let xml = r#"<resultFormat><percent precision="4" show-trailing-zeros="false" radix="dec" imaginary-value="i" /></resultFormat>"#;
    let mut r =
        math(0, 20.0, Expr::eval(Expr::apply(Op::Percent, [Expr::real("2")])), Some("0.02"));
    if let Content::Math(m) = &mut r.content {
        m.format = Some(ResultFormat {
            style: NumberStyle::Percent,
            precision: Some(4),
            exponential_threshold: None,
            zero_threshold: None,
            trailing_zeros: false,
            xml: RawXml(xml.into()),
        });
    }
    let ws = Worksheet { regions: vec![r], ..Worksheet::default() };
    let bytes = Document::default().save(&ws).unwrap();
    assert_eq!(hypatia_mcdx::read_bytes(&bytes).unwrap().regions, ws.regions);
}

#[test]
fn a_result_format_is_changed_as_mathcad_writes_it() {
    use hypatia_mcdx::result_format;
    let st = Settings::default();
    let percent = result_format(None, &st, (NumberStyle::Percent, 1, false));
    let xml = r#"<resultFormat><percent precision="1" show-trailing-zeros="false" radix="dec" imaginary-value="i" /></resultFormat>"#;
    assert_eq!(percent.xml.0, xml);
    let general = result_format(Some(&percent), &st, (NumberStyle::General, 5, true));
    let xml = r#"<resultFormat><general precision="5" show-trailing-zeros="true" radix="dec" zero-threshold="15" imaginary-value="i" exponential-threshold="3" complex-threshold="10" /></resultFormat>"#;
    assert_eq!(general.xml.0, xml);
    // What else the format holds stays.
    let old = ResultFormat {
        xml: RawXml(r#"<resultFormat><matrix size="3,3" /></resultFormat>"#.into()),
        ..percent.clone()
    };
    let new = result_format(Some(&old), &st, (NumberStyle::Scientific, 3, false));
    let xml = r#"<resultFormat><scientific use-e-notation="false" precision="3" show-trailing-zeros="false" radix="dec" imaginary-value="i" /><matrix size="3,3" /></resultFormat>"#;
    assert_eq!(new.xml.0, xml);
    // For the whole sheet: in a new file, and changed in one that exists.
    let mut ws = Worksheet::default();
    ws.settings.result_style = NumberStyle::Engineering;
    ws.settings.trailing_zeros = true;
    let bytes = Document::default().save(&ws).unwrap();
    assert_eq!(hypatia_mcdx::read_bytes(&bytes).unwrap().settings, ws.settings);
    let doc = Document::from_bytes(bytes).unwrap();
    ws.settings.result_style = NumberStyle::General;
    ws.settings.result_precision = 7;
    let bytes = doc.save(&ws).unwrap();
    assert_eq!(hypatia_mcdx::read_bytes(&bytes).unwrap().settings, ws.settings);
}

#[test]
fn the_examples_survive_saving() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut sheets = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "mcdx") {
            survives_saving(&path);
            sheets += 1;
        }
    }
    assert!(sheets >= 8, "{sheets} sheets");
}

fn survives_saving(path: &std::path::Path) {
    let original = std::fs::read(path).unwrap();
    let doc = Document::from_bytes(original.clone()).unwrap();
    let saved = doc.save(&doc.worksheet).unwrap();
    assert_eq!(hypatia_mcdx::read_bytes(&saved).unwrap(), doc.worksheet);
    // Everything except the two rewritten parts is byte for byte the same.
    let mut a = zip::ZipArchive::new(std::io::Cursor::new(&original)).unwrap();
    let mut b = zip::ZipArchive::new(std::io::Cursor::new(&saved)).unwrap();
    assert_eq!(a.len(), b.len());
    for i in 0..a.len() {
        let mut fa = a.by_index(i).unwrap();
        let name = fa.name().unwrap().into_owned();
        let mut x = Vec::new();
        std::io::Read::read_to_end(&mut fa, &mut x).unwrap();
        drop(fa);
        let mut fb = b.by_name(&name).unwrap();
        let mut y = Vec::new();
        std::io::Read::read_to_end(&mut fb, &mut y).unwrap();
        if name != "mathcad/worksheet.xml" && name != "mathcad/result.xml" {
            assert_eq!(x, y, "{name} changed");
        }
    }
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// `bytes` with some parts replaced.
fn with_parts(bytes: &[u8], new: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(vec![]));
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut b = vec![];
        f.read_to_end(&mut b).unwrap();
        if let Some((_, s)) = new.iter().find(|(n, _)| *n == name) {
            b = s.as_bytes().to_vec();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&b).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// The text recorded from Mathcad on 2026-12-23 as `v1`, with a line break and a nested list more:
/// a bullet list with a formula in its second item, and a formula in the paragraph behind it.
fn text_with_formulas() -> Text {
    let level = |opens, marker: &str| ListLevel {
        opens,
        list: format!(" MarkerStyle=\"{marker}\""),
        item: String::new(),
    };
    let own = |n| (n, " xml:lang=\"de-at\"".to_owned());
    let bare = |n| (n, String::new());
    let format = |lists, runs| ParagraphFormat { attrs: String::new(), lists, runs };
    let inner = |id, e, value| {
        let mut r = math(id, 0.0, e, value);
        r.frame.left = 0.0;
        r
    };
    Text {
        paragraphs: vec![
            "a".into(),
            "b \u{FFFC}".into(),
            "tief".into(),
            "noch".into(),
            "c".into(),
            "\u{FFFC}z\n\u{FFFC}\u{FFFC}".into(),
        ],
        formats: vec![
            format(vec![level(Opens::List, "Disc")], vec![own(1)]),
            format(vec![level(Opens::Item, "Disc")], vec![own(2), bare(1)]),
            format(
                vec![level(Opens::Nothing, "Disc"), level(Opens::List, "Decimal")],
                vec![own(4)],
            ),
            format(
                vec![level(Opens::Nothing, "Disc"), level(Opens::Nothing, "Decimal")],
                vec![own(4)],
            ),
            format(vec![level(Opens::Item, "Disc")], vec![own(1)]),
            format(vec![], vec![bare(1), own(1), bare(1), bare(1), bare(1)]),
        ],
        formulas: vec![
            inner(11, Expr::id("x"), None),
            inner(
                12,
                Expr::eval(Expr::apply(Op::Plus, [Expr::real("1"), Expr::real("2")])),
                Some("3"),
            ),
            inner(13, Expr::Placeholder, None),
            inner(14, Expr::define(Expr::id("a"), Expr::real("5")), None),
        ],
        ..Text::default()
    }
}

#[test]
fn texts_with_lists_and_formulas_survive_saving() {
    let frame = Frame { top: 38.4, width: Some(200.0), ..Frame::default() };
    let text = Region { id: 3, frame, content: Content::Text(text_with_formulas()) };
    let regions = vec![
        math(0, 20.0, Expr::eval(Expr::real("7")), Some("7")),
        text,
        math(1, 90.0, Expr::eval(Expr::real("8")), Some("8")),
    ];
    let ws = Worksheet { regions, ..Worksheet::default() };
    let bytes = Document::default().save(&ws).unwrap();
    let doc = Document::from_bytes(bytes.clone()).unwrap();
    let back = &doc.worksheet;
    let Content::Text(t) = &back.regions[1].content else { panic!() };
    assert_eq!(Text { part: None, ..t.clone() }, text_with_formulas());
    assert_eq!((&back.regions[0], &back.regions[2]), (&ws.regions[0], &ws.regions[2]));
    // As Mathcad counted for the first formula in the list, and by the same rule behind it.
    let sheet = part(&bytes, "mathcad/worksheet.xml");
    let places: Vec<&str> = sheet
        .split("text-caret-position=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    assert_eq!(places, ["14", "48", "56", "59"]);
    // Saving again, also after another formula was changed, keeps all of it.
    let mut ws = back.clone();
    assert_eq!(
        hypatia_mcdx::read_bytes(&doc.save(&ws).unwrap()).unwrap().regions[1].formulas(),
        t.formulas
    );
    ws.region_mut(11).unwrap().content = math(11, 0.0, Expr::id("neu"), None).content;
    let again = hypatia_mcdx::read_bytes(&doc.save(&ws).unwrap()).unwrap();
    assert_eq!(again.region(11), ws.region(11));
}

/// A text with something unknown in it is saved as it was, but the results its formulas refer to
/// are numbered with all the others.
#[test]
fn a_fixed_text_keeps_the_results_of_its_formulas() {
    let frame = Frame { top: 38.4, width: Some(200.0), ..Frame::default() };
    let text = Region { id: 3, frame, content: Content::Text(text_with_formulas()) };
    let ws = Worksheet {
        regions: vec![text, math(1, 90.0, Expr::eval(Expr::real("8")), Some("8"))],
        ..Worksheet::default()
    };
    let bytes = Document::default().save(&ws).unwrap();
    // One of its formulas becomes a plot: Hypatia has none in texts.
    let sheet = part(&bytes, "mathcad/worksheet.xml");
    let bytes = with_parts(
        &bytes,
        &[(
            "mathcad/worksheet.xml",
            &sheet.replace("<ml:placeholder /></math>", "<ml:placeholder /></math><plot />"),
        )],
    );
    let doc = Document::from_bytes(bytes).unwrap();
    let mut ws = doc.worksheet.clone();
    assert!(matches!(&ws.regions[0].content, Content::Text(t) if t.fixed));
    // Another formula comes before it.
    ws.regions.insert(0, math(5, 20.0, Expr::eval(Expr::real("7")), Some("7")));
    let back = hypatia_mcdx::read_bytes(&doc.save(&ws).unwrap()).unwrap();
    let value = |id: u32| match &back.region(id).unwrap().content {
        Content::Math(m) => m.result.value.clone(),
        _ => None,
    };
    assert_eq!(value(5), Some(Expr::real("7")));
    assert_eq!(value(12), Some(Expr::real("3")));
    assert_eq!(value(1), Some(Expr::real("8")));
    assert!(back.region(14).is_some());
}

// Recorded from Mathcad (recordings, set 31): `∫ 1/x` from 0 to 1.
#[test]
fn an_integral_without_a_value_keeps_its_method_if_it_was_calculated() {
    let args = [Expr::real("0"), Expr::real("1"), Expr::id("f"), Expr::id("x")];
    let written = |tried: bool| {
        let mut r = math(1, 20.0, Expr::eval(Expr::apply(Op::Integral, args.to_vec())), None);
        if let Content::Math(m) = &mut r.content {
            m.result.tried = tried;
        }
        let ws = Worksheet { regions: vec![r], ..Worksheet::default() };
        let bytes = Document::default().save(&ws).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut xml = String::new();
        z.by_name("mathcad/worksheet.xml").unwrap().read_to_string(&mut xml).unwrap();
        xml
    };
    assert!(written(true).contains("<ml:algorithm>autoSelect-adaptive</ml:algorithm>"));
    assert!(!written(false).contains("algorithm"));
}
