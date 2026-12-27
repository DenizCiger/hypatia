use crate::expr::{MAX_DEPTH, parse_expr};
use crate::{Document, Error, Problem, read_bytes, settings, worksheet};
use hypatia_model::{Content, Expr, Ident, Label, Op, RawXml, Settings, Zone};
use std::io::{Cursor, Write};

const NS: &str = r#"xmlns:ml="http://schemas.mathsoft.com/math50""#;

fn parse(xml: &str) -> Result<Expr, Error> {
    let wrapped = format!("<root {NS}>{xml}</root>");
    let doc = roxmltree::Document::parse(&wrapped).expect("test xml is well-formed");
    let node = doc.root_element().first_element_child().expect("test has one child");
    parse_expr(node, &wrapped, 0)
}

fn ex(xml: &str) -> Expr {
    parse(xml).expect("parses")
}

fn shown(xml: &str) -> String {
    ex(xml).to_string()
}

#[test]
fn literals() {
    assert_eq!(ex("<ml:real>0.80</ml:real>"), Expr::real("0.80"));
    assert_eq!(ex("<ml:real> -1e3 </ml:real>"), Expr::apply(Op::Neg, [Expr::real("1e3")]));
    assert_eq!(ex("<ml:str>a &amp; b</ml:str>"), Expr::Str("a & b".into()));
    assert_eq!(ex("<ml:placeholder />"), Expr::Placeholder);
}

#[test]
fn imaginary_numbers_and_complex_results() {
    assert_eq!(ex(r#"<ml:imag symbol="i">4</ml:imag>"#), Expr::real("4i"));
    assert_eq!(ex(r#"<ml:imag symbol="j">2.5</ml:imag>"#), Expr::real("2.5j"));
    assert_eq!(ex("<ml:imag>-2</ml:imag>"), Expr::apply(Op::Neg, [Expr::real("2i")]));
    assert_eq!(
        ex("<ml:complex><ml:real>3</ml:real><ml:imag>4</ml:imag></ml:complex>").to_string(),
        "3 + 4i"
    );
    assert_eq!(
        ex("<ml:complex><ml:real>-3</ml:real><ml:imag>-4</ml:imag></ml:complex>").to_string(),
        "-3 - 4i"
    );
}

#[test]
fn what_is_no_number_is_kept_as_it_is() {
    for bad in ["1.2.3", "", "NaN", "inf", "-", "+5", "abc", "1,5", "--1"] {
        let xml = format!("<ml:real>{bad}</ml:real>");
        assert_eq!(ex(&xml), Expr::Raw(RawXml(xml.clone())), "{bad}");
    }
    // Too large to calculate with, but it can be typed, so it has to be read again.
    let long = "7".repeat(400);
    for good in [long.as_str(), "1e400", "1e-400"] {
        assert_eq!(ex(&format!("<ml:real>{good}</ml:real>")), Expr::real(good));
    }
    assert_eq!(ex(r#"<ml:imag symbol="j">1.5e-9</ml:imag>"#), Expr::real("1.5e-9j"));
}

#[test]
fn id_labels() {
    let e = ex(
        r#"<ml:id labels="FUNCTION" label-is-contextual="true" xml:space="preserve"> qnorm </ml:id>"#,
    );
    assert_eq!(
        e,
        Expr::Id { name: Ident::new("qnorm"), label: Some(Label::Function), contextual: true }
    );
    let e = ex(r#"<ml:id labels="WEIRD">a</ml:id>"#);
    assert_eq!(
        e,
        Expr::Id {
            name: Ident::new("a"),
            label: Some(Label::Other("WEIRD".into())),
            contextual: false
        }
    );
    assert_eq!(ex("<ml:id>μ</ml:id>"), Expr::id("μ"));
}

#[test]
fn id_subscript() {
    let e = ex(
        r#"<ml:id labels="VARIABLE"><Span xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:pw="clr-namespace:Ptc.Wpf;assembly=Ptc.Core">x<pw:Subscript> unten </pw:Subscript></Span></ml:id>"#,
    );
    assert_eq!(
        e,
        Expr::Id {
            name: Ident::with_sub("x", "unten"),
            label: Some(Label::Variable),
            contextual: false
        }
    );
}

#[test]
fn id_with_unmappable_rich_content_is_raw() {
    let e = ex(r#"<ml:id><Span><Bold>x</Bold></Span></ml:id>"#);
    assert!(matches!(e, Expr::Raw(RawXml(s)) if s.starts_with("<ml:id>")));
    let e = ex(r#"<ml:id><Span>x<Subscript>a<b/></Subscript></Span></ml:id>"#);
    assert!(matches!(e, Expr::Raw(_)));
}

#[test]
fn operators_and_calls() {
    assert_eq!(
        ex("<ml:apply><ml:plus /><ml:real>1</ml:real><ml:real>2</ml:real></ml:apply>"),
        Expr::apply(Op::Plus, [Expr::real("1"), Expr::real("2")])
    );
    assert_eq!(
        shown(
            "<ml:apply><ml:div /><ml:apply><ml:minus /><ml:id>x</ml:id><ml:id>μ</ml:id></ml:apply>\
             <ml:id>σ</ml:id></ml:apply>"
        ),
        "(x - μ)/σ"
    );
    assert_eq!(
        ex("<ml:apply><ml:absval /><ml:id>x</ml:id></ml:apply>"),
        Expr::apply(Op::Abs, [Expr::id("x")])
    );
    // Single argument and sequence argument.
    assert_eq!(
        ex("<ml:apply><ml:id>f</ml:id><ml:real>1</ml:real></ml:apply>"),
        Expr::call(Expr::id("f"), [Expr::real("1")])
    );
    assert_eq!(
        ex("<ml:apply><ml:id>f</ml:id><ml:sequence><ml:real>1</ml:real><ml:real>2</ml:real>\
            </ml:sequence></ml:apply>"),
        Expr::call(Expr::id("f"), [Expr::real("1"), Expr::real("2")])
    );
}

#[test]
fn every_operator_tag() {
    let table = [
        ("plus", Op::Plus),
        ("minus", Op::Minus),
        ("neg", Op::Neg),
        ("mult", Op::Mult),
        ("div", Op::Div),
        ("pow", Op::Pow),
        ("equal", Op::Equal),
        ("notEqual", Op::NotEqual),
        ("lessThan", Op::Less),
        ("lessOrEqual", Op::LessOrEqual),
        ("greaterThan", Op::Greater),
        ("greaterOrEqual", Op::GreaterOrEqual),
        ("and", Op::And),
        ("or", Op::Or),
        ("not", Op::Not),
        ("xor", Op::Xor),
        ("sqrt", Op::Sqrt),
        ("factorial", Op::Factorial),
        ("percent", Op::Percent),
        ("scale", Op::Scale),
        ("nthRoot", Op::NthRoot),
        ("abs", Op::Abs),
        ("absval", Op::Abs),
        ("matcol", Op::Column),
        ("matrow", Op::Row),
    ];
    for (tag, op) in table {
        let xml = format!("<ml:apply><ml:{tag} /><ml:id>a</ml:id></ml:apply>");
        assert_eq!(ex(&xml), Expr::apply(op, [Expr::id("a")]), "{tag}");
    }
}

#[test]
fn unknown_operator_or_element_is_raw() {
    let xml = "<ml:apply><ml:frobnicate /><ml:id>a</ml:id></ml:apply>";
    assert_eq!(ex(xml), Expr::Raw(RawXml(xml.into())));
    let xml = "<ml:matrix><ml:id>a</ml:id></ml:matrix>";
    assert_eq!(ex(xml), Expr::Raw(RawXml(xml.into())));
    // Unknown element nested: only that element is raw.
    let inner = "<ml:matrix />";
    let e = ex(&format!("<ml:parens>{inner}</ml:parens>"));
    assert_eq!(e, Expr::Parens(Box::new(Expr::Raw(RawXml(inner.into())))));
    // Empty apply and operator with content.
    assert!(matches!(ex("<ml:apply />"), Expr::Raw(_)));
    assert!(matches!(ex("<ml:apply><ml:plus>x</ml:plus></ml:apply>"), Expr::Raw(_)));
    // Wrong child count.
    assert!(matches!(ex("<ml:define><ml:id>a</ml:id></ml:define>"), Expr::Raw(_)));
}

#[test]
fn define_eval_symeval() {
    assert_eq!(
        ex("<ml:define><ml:id>x</ml:id><ml:real>200</ml:real></ml:define>"),
        Expr::define(Expr::id("x"), Expr::real("200"))
    );
    assert_eq!(
        ex("<ml:parens><ml:id>a</ml:id></ml:parens>"),
        Expr::Parens(Box::new(Expr::id("a")))
    );
    assert_eq!(
        ex("<ml:eval><ml:id>a</ml:id><ml:unitOverride><ml:placeholder /></ml:unitOverride>\
            </ml:eval>"),
        Expr::Eval { expr: Box::new(Expr::id("a")), unit: Some(Box::new(Expr::Placeholder)) }
    );
    assert_eq!(ex("<ml:eval><ml:id>a</ml:id></ml:eval>"), Expr::eval(Expr::id("a")));
    let e = ex("<ml:symEval><ml:id>a</ml:id><ml:command><ml:sequence><ml:id>solve</ml:id>\
                <ml:id>μ</ml:id></ml:sequence></ml:command><ml:symResult><ml:real>2</ml:real>\
                </ml:symResult></ml:symEval>");
    assert_eq!(
        e,
        Expr::SymEval {
            expr: Box::new(Expr::id("a")),
            command: Some(Box::new(Expr::Sequence(vec![Expr::id("solve"), Expr::id("μ")]))),
            result: Some(Box::new(Expr::real("2"))),
        }
    );
    let e = ex("<ml:symEval><ml:id>a</ml:id></ml:symEval>");
    assert_eq!(e, Expr::SymEval { expr: Box::new(Expr::id("a")), command: None, result: None });
    // Two commands: a stack of keyword lines.
    let two = "<ml:symEval><ml:id>a</ml:id><ml:command><ml:id>b</ml:id></ml:command>\
               <ml:command><ml:id>c</ml:id></ml:command></ml:symEval>";
    let Expr::SymEval { command: Some(c), .. } = ex(two) else { panic!() };
    assert_eq!(*c, Expr::Stack(vec![Expr::id("b"), Expr::id("c")]));
    // `explicit, a, b`: Mathcad nests the comma to the left, here the line is flat.
    let three = "<ml:symEval><ml:id>a</ml:id><ml:command><ml:sequence><ml:sequence><ml:id>explicit\
                 </ml:id><ml:id>a</ml:id></ml:sequence><ml:id>b</ml:id></ml:sequence></ml:command>\
                 </ml:symEval>";
    let Expr::SymEval { command: Some(c), .. } = ex(three) else { panic!() };
    assert_eq!(*c, Expr::Sequence(vec![Expr::id("explicit"), Expr::id("a"), Expr::id("b")]));
}

#[test]
fn too_deep_nesting_is_an_error() {
    let n = MAX_DEPTH + 50;
    let xml = format!("{}<ml:id>a</ml:id>{}", "<ml:parens>".repeat(n), "</ml:parens>".repeat(n));
    assert!(matches!(parse(&xml), Err(Error::TooDeep { .. })));
    let n = 100;
    let xml = format!("{}<ml:id>a</ml:id>{}", "<ml:parens>".repeat(n), "</ml:parens>".repeat(n));
    assert!(parse(&xml).is_ok());
}

#[test]
fn paragraphs_keep_empty_ones_and_decode_entities() {
    let xaml = r#"<Section xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"><Paragraph><Run>a &lt;= </Run><Run>b</Run></Paragraph><Paragraph><Run></Run></Paragraph><Paragraph /><Paragraph><Span><Run>x</Run></Span></Paragraph></Section>"#;
    assert_eq!(worksheet::paragraphs(xaml, vec![]).unwrap().paragraphs, ["a <= b", "", "", "x"]);
}

#[test]
fn settings_defaults_and_values() {
    let mut s = Settings::default();
    settings::apply_calculation("<calculation/>", &mut s).unwrap();
    settings::apply_presentation("<presentation/>", &mut s).unwrap();
    assert_eq!(s, Settings::default());

    let calc = r#"<calculation><builtInVariables array-origin="1" convergence-tolerance="0.5"/>
        <calculationBehavior automatic-recalculation="false"/></calculation>"#;
    settings::apply_calculation(calc, &mut s).unwrap();
    assert_eq!(s.array_origin, 1);
    assert_eq!(s.convergence_tolerance, 0.5);
    assert_eq!(s.constraint_tolerance, Settings::default().constraint_tolerance);
    assert!(!s.automatic_recalculation);

    let pres = r#"<presentation xmlns:ws="urn:x"><ws:results><general precision="7"/></ws:results></presentation>"#;
    settings::apply_presentation(pres, &mut s).unwrap();
    assert_eq!(s.result_precision, 7);

    let bad = r#"<calculation><builtInVariables array-origin="x"/></calculation>"#;
    assert!(settings::apply_calculation(bad, &mut s).is_err());
    assert!(settings::apply_calculation("<calculation>", &mut s).is_err());
    // The number of which there is no positive one.
    let least =
        format!(r#"<calculation><builtInVariables array-origin="{}"/></calculation>"#, i64::MIN);
    assert!(crate::settings::apply_calculation(&least, &mut Settings::default()).is_err());
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

const WS_HEAD: &str = r#"<worksheet xmlns="http://schemas.mathsoft.com/worksheet50" xmlns:ml="http://schemas.mathsoft.com/math50">"#;

fn sheet(regions: &str) -> Vec<u8> {
    let mut v = vec![0xEF, 0xBB, 0xBF];
    v.extend(format!("{WS_HEAD}<regions>{regions}</regions></worksheet>").bytes());
    v
}

#[test]
fn minimal_package_with_bom_and_missing_optional_parts() {
    let regions = r#"<region region-id="3" left="1" top="2"><math resultRef="9"><ml:real>1</ml:real></math></region>"#;
    let bytes = zip_of(&[("mathcad/worksheet.xml", &sheet(regions))]);
    let ws = read_bytes(&bytes).unwrap();
    assert_eq!(ws.settings, Settings::default());
    let r = &ws.regions[0];
    assert_eq!((r.id, r.frame.left, r.frame.top, r.frame.width), (3, 1.0, 2.0, None));
    let Content::Math(m) = &r.content else { panic!("not math") };
    assert_eq!(m.expr, Expr::real("1"));
    assert_eq!(m.result, Default::default());
}

#[test]
fn unknown_region_content_is_raw() {
    let regions = r#"<region region-id="0"><plot kind="xy"/></region><region region-id="1"/>"#;
    let bytes = zip_of(&[("mathcad/worksheet.xml", &sheet(regions))]);
    let ws = read_bytes(&bytes).unwrap();
    assert_eq!(ws.regions[0].content, Content::Raw(RawXml(r#"<plot kind="xy"/>"#.into())));
    assert!(matches!(ws.regions[1].content, Content::Damaged(_)));
}

#[test]
fn malformed_inputs_are_errors() {
    // As in Mathcad.
    assert_eq!(read_bytes(b"").unwrap(), Default::default());
    assert!(read_bytes(b"not a zip at all").is_err());

    let good = zip_of(&[("mathcad/worksheet.xml", &sheet(""))]);
    assert!(read_bytes(&good).is_ok());
    assert!(read_bytes(&good[..good.len() - 10]).is_err());
    assert!(read_bytes(&good[..good.len() / 2]).is_err());

    let no_sheet = zip_of(&[("other.xml", b"<a/>")]);
    assert!(matches!(read_bytes(&no_sheet), Err(Error::MissingPart(_))));

    let bad_xml = zip_of(&[("mathcad/worksheet.xml", b"<worksheet><regions>")]);
    assert!(matches!(read_bytes(&bad_xml), Err(Error::Xml { .. })));

    let not_utf8 = zip_of(&[("mathcad/worksheet.xml", &[0xFF, 0xFE, 0x00])]);
    assert!(matches!(read_bytes(&not_utf8), Err(Error::Utf8 { .. })));

    let wrong_root = zip_of(&[("mathcad/worksheet.xml", b"<other/>")]);
    assert!(matches!(read_bytes(&wrong_root), Err(Error::Structure(_))));

    // Such an entry could not be written again.
    let mut locked = zip_of(&[("mathcad/worksheet.xml", &sheet(""))]);
    let central = locked.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    locked[6] |= 1;
    locked[central + 8] |= 1;
    assert!(read_bytes(&locked).is_err());
}

const GOOD: &str =
    r#"<region region-id="7" left="1" top="2"><math><ml:real>1</ml:real></math></region>"#;

fn document(files: &[(&str, &[u8])]) -> Document {
    document_of(zip_of(files))
}

fn document_of(bytes: Vec<u8>) -> Document {
    Document::from_bytes(bytes).unwrap()
}

/// What is saved is read again with the same regions.
fn again(d: &Document) -> Document {
    let new = Document::from_bytes(d.save(&d.worksheet).unwrap()).unwrap();
    let all = |d: &Document| -> Vec<_> {
        let plain = d.worksheet.regions.iter().cloned().map(|mut r| {
            r.forget_results();
            (r.id, r.content, r.frame)
        });
        plain.collect()
    };
    assert_eq!(all(&new), all(d));
    new
}

#[test]
fn a_damaged_region_leaves_the_others_readable_and_stays_in_the_file() {
    // Nothing in it, two things, a text or picture that is nowhere, and too many brackets.
    let deep = format!(
        "<math>{}<ml:real>1</ml:real>{}</math>",
        "<ml:parens>".repeat(MAX_DEPTH + 1),
        "</ml:parens>".repeat(MAX_DEPTH + 1)
    );
    let two = "<math><ml:real>1</ml:real></math><math><ml:real>2</ml:real></math>";
    let text = r#"<text item-idref="R1"/>"#;
    let picture =
        r#"<picture><png item-idref="R1" display-width="5" display-height="5"/></picture>"#;
    for bad in ["", two, text, picture, deep.as_str()] {
        let xml = sheet(&format!(
            r#"<region region-id="3" left="9.5" top="4.0" new="a=b">{bad}</region>{GOOD}"#
        ));
        let d = document(&[("mathcad/worksheet.xml", &xml)]);
        assert_eq!(d.problems(), [Problem::Regions(1)], "{bad:.60}");
        let r = &d.worksheet.regions[0];
        assert_eq!((r.id, r.frame.left, r.frame.top), (3, 9.5, 4.0));
        assert!(matches!(&r.content, Content::Damaged(x) if x.0.contains(bad)));
        assert!(matches!(d.worksheet.regions[1].content, Content::Math(_)));
        assert_eq!(again(&d).problems(), d.problems());
        // It can be moved like the others.
        let mut ws = d.worksheet.clone();
        ws.regions[0].frame.top = 77.0;
        let moved = read_bytes(&d.save(&ws).unwrap()).unwrap();
        assert_eq!(moved.regions[0].frame.top, 77.0);
    }
}

#[test]
fn places_and_ids_are_made_usable() {
    let of = |attributes: &str| {
        let r = GOOD.replace(r#"region-id="7" left="1" top="2""#, attributes);
        let d = document(&[("mathcad/worksheet.xml", &sheet(&format!("{GOOD}{r}{GOOD}")))]);
        assert_eq!(d.problems(), []);
        let ids: std::collections::HashSet<_> = d.worksheet.regions.iter().map(|r| r.id).collect();
        assert_eq!((ids.len(), d.worksheet.regions[0].id), (3, 7), "{attributes}");
        assert!(ids.iter().all(|id| *id < d.free_id()));
        again(&d).worksheet.regions[1].clone()
    };
    for id in ["", r#"region-id="x""#, r#"region-id="-1""#, r#"region-id="4294967295""#] {
        assert_eq!((of(id).frame.left, of(id).frame.top), (0.0, 0.0));
    }
    let place = |left: &str, top: &str| {
        let f = of(&format!(r#"region-id="8" left="{left}" top="{top}" width="-3" height="NaN""#));
        assert_eq!((f.id, f.frame.width, f.frame.height), (8, None, None));
        (f.frame.left, f.frame.top)
    };
    assert_eq!(place("-500", "-900"), (0.0, 0.0));
    assert_eq!(place("abc", "inf"), (0.0, 0.0));
    let (left, top) = place("1e15", "1e308");
    assert!(left <= 1e5 && top <= 4e6);
}

#[test]
fn damaged_parts_do_not_keep_the_rest_from_being_read_and_saved() {
    let ws = sheet(GOOD);
    let main = ("mathcad/worksheet.xml", &ws[..]);
    let no_xml: &[u8] = b"<results";
    let no_text: &[u8] = &[0xFF, 0xFE];
    for bad in [no_xml, no_text, b""] {
        for (part, problems) in [
            ("mathcad/result.xml", vec![]),
            ("mathcad/_rels/worksheet.xml.rels", vec![]),
            ("_rels/.rels", vec![]),
            ("[Content_Types].xml", vec![]),
            ("something/else.bin", vec![]),
            ("mathcad/header.xml", vec![Problem::Zone(Zone::Header)]),
            ("mathcad/footer.xml", vec![Problem::Zone(Zone::Footer)]),
            ("mathcad/settings/presentation.xml", vec![Problem::Settings]),
            ("mathcad/settings/calculation.xml", vec![Problem::Settings]),
        ] {
            let d = document(&[main, (part, bad)]);
            assert_eq!(d.problems(), problems, "{part}");
            assert_eq!(d.worksheet.regions.len(), 1);
            let new = again(&d);
            // Only what Hypatia writes afresh is another one now.
            if !part.contains("result") && !part.contains("worksheet") {
                assert_eq!(new.part(part).unwrap(), bad, "{part}");
            }
            // A new text needs some of them.
            let mut ws = d.worksheet.clone();
            let paragraphs = vec!["neu".to_owned()];
            let text = hypatia_model::Text { paragraphs, ..Default::default() };
            let content = Content::Text(text);
            let id = d.free_id();
            ws.regions.push(hypatia_model::Region { id, frame: Default::default(), content });
            let new = read_bytes(&d.save(&ws).unwrap()).unwrap();
            assert!(matches!(&new.regions[1].content, Content::Text(t) if t.paragraphs == ["neu"]));
        }
    }
}

#[test]
fn a_part_with_a_wrong_checksum_is_copied_as_it_is() {
    let ws = sheet(GOOD);
    let mut bytes = zip_of(&[("mathcad/worksheet.xml", &ws), ("other/part.bin", b"0123456789")]);
    let at = bytes.windows(14).position(|w| w == b"other/part.bin").unwrap() + 14;
    // Where the packed bytes begin.
    bytes[at + 2] ^= 0x10;
    let d = Document::from_bytes(bytes).unwrap();
    assert!(d.part("other/part.bin").is_err());
    let new = again(&d);
    assert!(new.part("other/part.bin").is_err(), "still there, and still damaged");
}

#[test]
fn huge_and_deep_files_are_opened_or_refused_in_time() {
    let start = std::time::Instant::now();
    let many: String = (0..200_000).map(|i| format!(" a{i}='1'")).collect();
    let ws = sheet(&format!("<region region-id=\"1\"{many}/>"));
    assert!(matches!(
        read_bytes(&zip_of(&[("mathcad/worksheet.xml", &ws)])),
        Err(Error::Structure(_))
    ));
    // Nested far deeper than any stack.
    for (open, close) in [("<ml:parens>", "</ml:parens>"), ("<x>", "</x>")] {
        let (open, close) = (open.repeat(100_000), close.repeat(100_000));
        let ws = sheet(&format!(
            "<region region-id=\"1\" left=\"0.0\" top=\"0.0\"><math>{open}{close}</math></region>{GOOD}"
        ));
        let d = document(&[("mathcad/worksheet.xml", &ws)]);
        assert!(matches!(again(&d).worksheet.regions[1].content, Content::Math(_)));
    }
    // A few kilobytes that would become more than there is room for.
    let zeros = vec![0; 80 << 20];
    let bomb = zip_of(&[("mathcad/worksheet.xml", &sheet(GOOD)), ("mathcad/result.xml", &zeros)]);
    assert!(bomb.len() < 1 << 20);
    assert_eq!(again(&document_of(bomb)).worksheet.regions.len(), 1);
    assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
}

/// The part of a text is gone, a new text gets another name: else the old region would show it.
#[test]
fn new_parts_do_not_mend_damaged_regions() {
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/flowDocument" Target="/mathcad/xaml/HypatiaText0.XamlPackage" Id="RHypatiaText0" /></Relationships>"#;
    let two = r#"<region region-id="1"><text item-idref="RHypatiaText0"/></region><region region-id="2"><text item-idref="RHypatiaText1"/></region><region region-id="3"><picture><png item-idref="RHypatiaImage0" display-width="1" display-height="1"/></picture></region>"#;
    let ws = sheet(two);
    let mut d = document(&[
        ("mathcad/worksheet.xml", &ws),
        ("mathcad/_rels/worksheet.xml.rels", rels.as_bytes()),
    ]);
    assert_eq!(d.problems(), [Problem::Regions(3)]);
    let picture = d.add_picture(vec![1], "png").unwrap();
    assert_eq!(picture, "mathcad/media/HypatiaImage1.png");
    let mut ws = d.worksheet.clone();
    for id in 4..6 {
        let text = hypatia_model::Text { paragraphs: vec!["neu".into()], ..Default::default() };
        let content = Content::Text(text);
        ws.regions.push(hypatia_model::Region { id, frame: Default::default(), content });
    }
    let new = Document::from_bytes(d.save(&ws).unwrap()).unwrap();
    assert_eq!(new.problems(), [Problem::Regions(3)]);
    assert!(new.part("mathcad/xaml/HypatiaText3.XamlPackage").is_ok());
}

#[test]
fn unknown_xml_keeps_its_names_and_stays_beside_the_regions() {
    let ws = r#"<w:worksheet xmlns:w="http://schemas.mathsoft.com/worksheet50" xmlns:m="http://schemas.mathsoft.com/math50" xmlns:n="urn:new" xmlns="urn:other"><w:regions><w:region region-id="1" a="1>0"><n:thing n:x='1'/></w:region><w:region region-id="2"><w:math><m:apply><m:plus/><m:real>1</m:real><m:strange>5</m:strange></m:apply></w:math></w:region><n:more/><w:region region-id="4" a="1>0"/></w:regions><n:beside y="2"/></w:worksheet>"#;
    let d = document(&[("mathcad/worksheet.xml", ws.as_bytes())]);
    assert_eq!(d.problems(), [Problem::Regions(1)]);
    assert_eq!(d.worksheet.regions.len(), 4);
    let new = again(&again(&d));
    let xml = String::from_utf8(new.part("mathcad/worksheet.xml").unwrap()).unwrap();
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).unwrap();
    let named = |ns: &str, name: &str| {
        doc.descendants().filter(|n| n.tag_name() == (ns, name).into()).count()
    };
    assert_eq!(named("urn:new", "thing"), 1);
    assert_eq!(named("urn:new", "more"), 1);
    assert_eq!(named("urn:new", "beside"), 1);
    assert_eq!(named("http://schemas.mathsoft.com/math50", "strange"), 1);
}

/// What is written into a text stays, however its file says that it was empty.
#[test]
fn an_empty_text_can_be_filled() {
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/flowDocument" Target="/mathcad/xaml/T.XamlPackage" Id="T" /></Relationships>"#;
    let flow = r#"<FlowDocument Tag="1>0" xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"/>"#;
    let ws =
        sheet(&format!(r#"<region region-id="1"><text item-idref="T">{flow}</text></region>"#));
    let name = r#"xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" FontSize="20""#;
    for section in [
        "<Section N></Section>",
        "<Section N/>",
        "<Section N Tag='1>0' ></Section >",
        "<Section N> <!-- --></Section>",
    ] {
        let xaml = section.replace('N', name);
        let part = zip_of(&[("Xaml/Document.xaml", xaml.as_bytes())]);
        let d = document(&[
            ("mathcad/worksheet.xml", &ws),
            ("mathcad/_rels/worksheet.xml.rels", rels.as_bytes()),
            ("mathcad/xaml/T.XamlPackage", &part),
        ]);
        let mut ws = d.worksheet.clone();
        let Content::Text(t) = &mut ws.regions[0].content else { panic!("{section}") };
        assert!(!t.fixed, "{section}");
        t.paragraphs = vec!["neu".into()];
        t.formats = vec![Default::default()];
        let new = Document::from_bytes(d.save(&ws).unwrap()).unwrap();
        assert_eq!(new.problems(), [], "{section}");
        let Content::Text(t) = &new.worksheet.regions[0].content else { panic!("{section}") };
        assert_eq!(t.paragraphs, ["neu"], "{section}");
        let part = new.part(t.part.as_deref().unwrap()).unwrap();
        assert!(crate::worksheet::document(&part).unwrap().contains("FontSize=\"20\""));
        let _ = again(&new);
    }
}

/// `x + 1 →` for all values of a long range: what is saved can be opened again.
#[test]
fn results_do_not_make_a_file_too_large() {
    let long = Expr::Matrix { rows: 10, cols: 1, items: vec![Expr::id("a".repeat(7_000_000)); 10] };
    let arrow = |result: Expr| Expr::SymEval {
        expr: Box::new(Expr::id("x")),
        command: None,
        result: Some(Box::new(result)),
    };
    let saved = |expr: Expr, value: Option<Expr>| {
        let result = hypatia_model::MathResult { value, ..Default::default() };
        let content = Content::Math(hypatia_model::Math { expr, result, format: None, kept: None });
        let mut ws = hypatia_model::Worksheet::default();
        ws.regions.push(hypatia_model::Region { id: 0, frame: Default::default(), content });
        Document::default().save(&ws)
    };
    for (expr, value) in [
        (arrow(long.clone()), None),
        (Expr::Eval { expr: Box::new(Expr::id("x")), unit: None }, Some(long.clone())),
    ] {
        let new = document_of(saved(expr.clone(), value).unwrap());
        let mut kept = new.worksheet.regions[0].clone();
        kept.forget_results();
        let Content::Math(m) = kept.content else { panic!() };
        let mut expr = expr;
        expr.forget_results();
        assert_eq!(m.expr, expr);
    }
    // Something that long that was typed is not written at all: the file before is still there.
    assert!(matches!(saved(long, None), Err(Error::TooLarge { .. })));
}

#[test]
fn everything_damaged_stays_where_it_is_moved() {
    let ws = sheet(r#"<regions/><n:more xmlns:n="urn:new"/><region region-id="4" left='3'/>"#);
    let d = document(&[("mathcad/worksheet.xml", &ws)]);
    assert_eq!(d.worksheet.regions.len(), 3);
    let mut ws = d.worksheet.clone();
    for (r, n) in ws.regions.iter_mut().zip(1..) {
        assert!(matches!(r.content, Content::Damaged(_)));
        (r.frame.top, r.frame.left) = (100.0 * f64::from(n), 9.6);
    }
    let new = Document::from_bytes(d.save(&ws).unwrap()).unwrap();
    let places: Vec<_> =
        new.worksheet.regions.iter().map(|r| (r.frame.top, r.frame.left)).collect();
    assert_eq!(places, [(100.0, 9.6), (200.0, 9.6), (300.0, 9.6)]);
}

#[test]
fn letters_that_xml_cannot_hold_are_left_out() {
    let mut ws = hypatia_model::Worksheet::default();
    let math = |e: Expr| {
        Content::Math(hypatia_model::Math {
            expr: e,
            result: Default::default(),
            format: None,
            kept: None,
        })
    };
    let content = math(Expr::Str("a\u{0}\u{1b}\u{ffff}<b".into()));
    ws.regions.push(hypatia_model::Region { id: 0, frame: Default::default(), content });
    let new = read_bytes(&Document::default().save(&ws).unwrap()).unwrap();
    let Content::Math(m) = &new.regions[0].content else { panic!() };
    assert_eq!(m.expr, Expr::Str("a<b".into()));
}

/// Text width and first row as Mathcad 11 saved them on each kind of page.
#[test]
fn pages_as_recorded() {
    let page = |attrs: &str| {
        let mut s = Settings::default();
        let xml = format!("<presentation><pageModel {attrs}/></presentation>");
        settings::apply_presentation(&xml, &mut s).unwrap();
        s.page
    };
    for (paper, grid, orientation, margins, room, row) in [
        ("Letter", "Standard", "Portrait", "Standard", 624.0, 19.2),
        ("A4", "Standard", "Portrait", "Standard", 604.724_409, 18.897_638),
        ("A5", "Standard", "Portrait", "Standard", 370.393_701, 18.897_638),
        ("A3", "Standard", "Portrait", "Standard", 933.543_307, 18.897_638),
        ("Legal", "Standard", "Portrait", "Standard", 624.0, 19.2),
        ("Ledger", "Standard", "Portrait", "Standard", 864.0, 19.2),
        ("A4", "Standard", "Landscape", "Standard", 933.543_307, 18.897_638),
        ("A4", "Standard", "Portrait", "Narrow", 699.212_598, 18.897_638),
        ("A4", "Standard", "Portrait", "Wide", 415.748_031, 18.897_638),
        ("A4", "Standard", "Portrait", "Legacy", 563.300_787, 18.897_638),
        ("A4", "Fine", "Portrait", "Standard", 604.724_409, 9.448_819),
        ("Letter", "Fine", "Portrait", "Standard", 624.0, 9.6),
        ("Letter", "Standard", "Portrait", "Narrow", 720.0, 19.2),
        ("Letter", "Standard", "Portrait", "Wide", 432.0, 19.2),
        ("Letter", "Standard", "Portrait", "Legacy", 585.6, 19.2),
    ] {
        let p = page(&format!(
            r#"paper-code="{paper}" grid-size="{grid}" orientation="{orientation}" margin-type="{margins}""#
        ));
        let what = format!("{paper} {grid} {orientation} {margins}: {p:?}");
        assert!((p.width - p.left - p.right - room).abs() < 1e-4, "{what}");
        assert!((p.grid - row).abs() < 1e-5, "{what}");
        assert!(p.top == p.left && p.bottom == p.left, "{what}");
    }
    let own = page(r#"paper-code="Letter" margin-type="Custom" page-margin="76.8,57.6,105.6,144""#);
    assert_eq!([own.left, own.top, own.right, own.bottom], [76.8, 57.6, 105.6, 144.0]);
    // Nothing here may keep the file from opening, or leave no room on the page.
    for odd in [
        r#"paper-code="B7""#,
        r#"paper-code="A4" margin-type="Custom""#,
        r#"paper-code="A4" margin-type="Custom" page-margin="1,2,x""#,
        r#"paper-code="A4" margin-type="Custom" page-margin="NaN,1,1,1""#,
        r#"paper-code="A4" margin-type="Custom" page-margin="500,1,500,1""#,
    ] {
        assert_eq!(page(odd), hypatia_model::Page::default(), "{odd}");
    }
}

#[test]
fn derivative_integral_sum_and_product_in_the_order_of_the_cursor() {
    let id = |s: &str| format!(r#"<ml:id xml:space="preserve">{s}</ml:id>"#);
    let lambda = |v: &str, b: &str| {
        format!("<ml:lambda><ml:boundVars>{}</ml:boundVars>{}</ml:lambda>", id(v), id(b))
    };
    // Derivative: variable, order, body.
    let d = format!(
        "<ml:apply><ml:derivative />{}<ml:degree><ml:real>2</ml:real></ml:degree></ml:apply>",
        lambda("x", "f")
    );
    assert_eq!(shown(&d), "Derivative(x, 2, f)");
    // Integral: lower, upper, body, variable; the method Mathcad noted is dropped.
    let i = format!(
        "<ml:apply><ml:integral />{}<ml:lowerBound><ml:real>1</ml:real></ml:lowerBound><ml:upperBound><ml:real>2</ml:real></ml:upperBound><ml:algorithm>autoSelect-adaptive</ml:algorithm></ml:apply>",
        lambda("x", "f")
    );
    assert_eq!(shown(&i), "Integral(1, 2, f, x)");
    // Sum: the start value joins the variable under the sign.
    let s = format!(
        "<ml:apply><ml:summation />{}<ml:lowerBound><ml:real>1</ml:real></ml:lowerBound><ml:upperBound>{}</ml:upperBound></ml:apply>",
        lambda("k", "k"),
        id("n")
    );
    assert_eq!(shown(&s), "Summation(k = 1, n, k)");
    let s = format!(
        "<ml:apply><ml:product />{}<ml:upperBound>{}</ml:upperBound></ml:apply>",
        lambda("k", "k"),
        id("n")
    );
    assert_eq!(shown(&s), "Product(k, n, k)");
    // A method chosen by hand is not ours to drop.
    let by_hand = i.replace("autoSelect-adaptive", "romberg");
    assert!(matches!(ex(&by_hand), Expr::Raw(_)));
    // Missing parts keep the element as it is.
    let bad = format!("<ml:apply><ml:integral />{}</ml:apply>", lambda("x", "f"));
    assert!(matches!(ex(&bad), Expr::Raw(_)));
}

/// Recorded from Mathcad Prime 11 on 2026-12-21: `f(x) := x²` and `f′(3)`.
#[test]
fn function_definition_and_prime() {
    let d = ex(
        r#"<ml:define><ml:function><ml:id labels="VARIABLE">f</ml:id><ml:boundVars><ml:id labels="VARIABLE">x</ml:id></ml:boundVars></ml:function><ml:id>x</ml:id></ml:define>"#,
    );
    assert_eq!(d.to_string(), "f(x) := x");
    let p = ex(
        r#"<ml:apply><ml:apply><ml:functionDerivative /><ml:id>f</ml:id></ml:apply><ml:real>3</ml:real></ml:apply>"#,
    );
    assert_eq!(p.to_string(), "f′(3)");
    assert!(matches!(&p, Expr::Call { func, .. }
        if matches!(**func, Expr::Apply { op: hypatia_model::Op::FunctionDerivative, .. })));
}

#[test]
fn matrices_are_read_down_the_columns_and_written_back() {
    let xml = r#"<ml:matrix rows="2" cols="2"><ml:real>1</ml:real><ml:placeholder /><ml:real>2</ml:real><ml:real>-3</ml:real></ml:matrix>"#;
    let e = ex(xml);
    assert_eq!(e.to_string(), "[1 2; □ -3]");
    // Dimensions that do not fit the entries stay raw.
    assert!(matches!(
        ex(r#"<ml:matrix rows="2" cols="2"><ml:real>1</ml:real></ml:matrix>"#),
        Expr::Raw(_)
    ));
}

#[test]
fn range_is_its_own_element() {
    let xml = "<ml:range><ml:real>0</ml:real><ml:real>5</ml:real></ml:range>";
    assert_eq!(ex(xml), Expr::apply(Op::Range, [Expr::real("0"), Expr::real("5")]));
}

/// A plot as Mathcad Prime 11 saved it (two traces, the second one with `x + 1`, a typed end limit).
const PLOT: &str = r##"<region region-id="1" height="288" width="345.6" actualWidth="345.6" actualHeight="288" top="115.2" left="211.2"><plot origin-positioning="true"><xyPlot><title /><legend /><traces><trace resultRef="1"><traceStyle color="#FF00008B" symbol="none" line-weight="1" line-style="Solid">lines</traceStyle></trace><trace resultRef="2"><traceStyle color="#FF000000" symbol="none" line-weight="1" line-style="Solid">lines</traceStyle></trace></traces><graph-size width="230.4" height="230.4" /><axes><xAxis rank="1" legend-position="PlotBoundaryBottom" start="-3" end="3"><axisLine position="origin" positionticmark="0" legendWidth="71.4666666666667" /><axisGrid><gridFrequency>11</gridFrequency><gridLabels display="true" /><gridLines /><tickMarks display="true" /></axisGrid><axisLabel /><markers /><plotEquations><plotEquation><math><ml:id labels="VARIABLE" label-is-contextual="true" xml:space="preserve">x</ml:id></math><math><ml:placeholder /></math></plotEquation><plotEquation><math><ml:id xml:space="preserve">x</ml:id></math><math><ml:placeholder /></math></plotEquation></plotEquations><xyDomain scale-type="linear" auto-scale="true"><startValue><ml:placeholder /></startValue><endValue resultRef="3"><ml:real>5</ml:real></endValue></xyDomain></xAxis><yAxis rank="1" legend-position="PlotBoundaryRight" start="0" end="9"><axisLine position="origin" positionticmark="5" legendWidth="80.02" /><axisGrid><gridFrequency>11</gridFrequency><gridLabels display="true" /><gridLines /><tickMarks display="true" /></axisGrid><axisLabel /><markers /><plotEquations><plotEquation><math><ml:apply><ml:pow /><ml:id xml:space="preserve">x</ml:id><ml:real>2</ml:real></ml:apply></math><math><ml:placeholder /></math></plotEquation><plotEquation><math><ml:apply><ml:plus /><ml:id xml:space="preserve">x</ml:id><ml:real>1</ml:real></ml:apply></math><math><ml:placeholder /></math></plotEquation></plotEquations><xyDomain scale-type="linear" auto-scale="true"><startValue><ml:placeholder /></startValue><endValue><ml:placeholder /></endValue></xyDomain></yAxis></axes></xyPlot></plot></region>"##;

#[test]
fn plots_are_read_and_written() {
    use hypatia_model::{AxisScale, TraceData, TraceKind};
    let ws = read_bytes(&zip_of(&[("mathcad/worksheet.xml", &sheet(PLOT))])).unwrap();
    let Content::Plot(p) = &ws.regions[0].content else { panic!("not a plot") };
    assert_eq!((ws.regions[0].frame.width, ws.regions[0].frame.height), (Some(345.6), Some(288.0)));
    assert_eq!(p.traces.len(), 2);
    assert_eq!(p.traces[0].style.color, "#FF00008B");
    assert_eq!(p.y.names[1].expr.to_string(), "x + 1");
    assert_eq!(p.x.end, Some(Expr::real("5")));
    assert_eq!(p.y.start, None);
    assert_eq!((p.graph_width, p.graph_height), (230.4, 230.4));
    // written again, with a calculated trace, it reads back the same
    let mut ws = ws;
    let Content::Plot(p) = &mut ws.regions[0].content else { unreachable!() };
    p.y.scale = Some(AxisScale::auto(0.0, 9.0));
    p.x.end_value = Some(5.0);
    p.traces[0].data =
        Some(TraceData { kind: TraceKind::Range, x: vec![-1.0, 0.0, 1.0], y: vec![1.0, 0.0, 1.0] });
    // The second one has a gap, and zero is outside the scale of the axis above.
    p.traces[1].data = Some(TraceData {
        kind: TraceKind::Parametric,
        x: vec![-1.0, f64::NAN, 1.0],
        y: vec![-4.0, f64::NAN, 4.0],
    });
    p.x.scale = Some(AxisScale::auto(1.0, 3.0));
    let bytes = crate::Document::default().save(&ws).unwrap();
    let again = read_bytes(&bytes).unwrap();
    let (Content::Plot(a), Content::Plot(b)) = (&ws.regions[0].content, &again.regions[0].content)
    else {
        panic!("not a plot")
    };
    let bare = |p: &hypatia_model::Plot| {
        let mut p = p.clone();
        for t in &mut p.traces {
            t.data = None;
        }
        (p.x.start, p.x.end, p.x.names, p.y.start, p.y.end, p.y.names, p.traces, p.graph_width)
    };
    assert_eq!(bare(a), bare(b));
    let z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut z = z;
    let mut result = String::new();
    std::io::Read::read_to_string(&mut z.by_name("mathcad/result.xml").unwrap(), &mut result)
        .unwrap();
    assert!(result.contains(r#"TraceType="Range""#) && result.contains("[-1,0,1]"), "{result}");
    assert!(result.contains("[-4,NaN,4]") && result.contains(r#"Min="-4" Max="4""#), "{result}");
    let mut book = String::new();
    std::io::Read::read_to_string(&mut z.by_name("mathcad/worksheet.xml").unwrap(), &mut book)
        .unwrap();
    assert!(book.contains(r#"position="left" positionticmark="-1""#), "{book}");
    assert!(
        result.contains(r#"result-id="2""#) && result.contains(r#"<ml:real>5</ml:real>"#),
        "{result}"
    );
}

/// Shared expressions, units, a second mark and styles: read, written and read again the same, with
/// the results in the order of the file. What Hypatia has no place for stays as it is written.
#[test]
fn plots_keep_styles_units_and_second_marks() {
    use hypatia_model::{Label, LineStyle, PlotSlot, Symbol};
    let style = |t: &str| {
        t.replace(
            r#"symbol="none" line-weight="1" line-style="Solid""#,
            r#"symbol="filledStar" line-weight="0.5" line-style="DashDot""#,
        )
    };
    let unit = |t: &str, u: &str| {
        t.replacen("</math><math><ml:placeholder /></math>", &format!("</math><math>{u}</math>"), 1)
    };
    // The horizontal axis has one expression, `x (cm)`, the second mark is -7.
    let second = r#"<plotEquation><math><ml:id xml:space="preserve">x</ml:id></math><math><ml:placeholder /></math></plotEquation></plotEquations><xyDomain scale-type="linear" auto-scale="true"><startValue><ml:placeholder /></startValue>"#;
    let xml = unit(&style(PLOT), r#"<ml:id labels="UNIT" xml:space="preserve">cm</ml:id>"#).replacen(second, r#"</plotEquations><xyDomain scale-type="linear" auto-scale="true"><startValue><ml:placeholder /></startValue><secondTickValue resultRef="3"><ml:real>-7</ml:real></secondTickValue>"#, 1);
    let read = |xml: &str| read_bytes(&zip_of(&[("mathcad/worksheet.xml", &sheet(xml))])).unwrap();
    let mut ws = read(&xml);
    let Content::Plot(p) = &mut ws.regions[0].content else { panic!("not a plot") };
    assert_eq!((p.x.names.len(), p.y.names.len(), p.traces.len()), (1, 2, 2));
    let unit = p.slot(PlotSlot::XUnit(0));
    assert!(matches!(unit, Some(Expr::Id { label: Some(Label::Unit), .. })), "{unit:?}");
    assert_eq!(p.x.second, Some(hypatia_model::number(-7.0)));
    let s = &p.traces[1].style;
    assert_eq!((s.symbol, s.weight, s.line), (Symbol::FilledStar, 0.5, LineStyle::DashDot));
    (p.x.second_value, p.x.end_value) = (Some(-7.0), Some(5.0));
    let before = p.clone();
    let bytes = crate::Document::default().save(&ws).unwrap();
    let Content::Plot(p) = &read_bytes(&bytes).unwrap().regions[0].content else {
        panic!("not a plot")
    };
    assert_eq!(
        (&p.x.names, &p.y.names, &p.x.second, &p.x.end),
        (&before.x.names, &before.y.names, &before.x.second, &before.x.end)
    );
    assert_eq!(p.traces, before.traces);
    let mut result = String::new();
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    std::io::Read::read_to_string(&mut z.by_name("mathcad/result.xml").unwrap(), &mut result)
        .unwrap();
    let (a, b) =
        (result.find(r#"result-id="2""#).unwrap(), result.find(r#"result-id="3""#).unwrap());
    assert!(result[a..b].contains("-7") && result[b..].contains(">5<"), "{result}");
    for (from, to) in [
        ("<title />", "<title>T</title>"),
        ("<markers />", r#"<markers><marker value="1" /></markers>"#),
        (
            "<markers />",
            r##"<markers><marker display="false" color="#FF000000" value="1" /></markers>"##,
        ),
        (r#"scale-type="linear""#, r#"scale-type="log""#),
        (r#"symbol="none""#, r#"symbol="heart""#),
        ("<gridLines />", r#"<gridLines display="true" />"#),
    ] {
        let xml = PLOT.replacen(from, to, 1);
        assert!(
            matches!(&read(&xml).regions[0].content, Content::Raw(r) if r.0.contains(to)),
            "{to}"
        );
    }
}

/// As Mathcad writes them (recordings, set 31): each option is read, and written in the same words.
#[test]
fn the_options_of_the_axes_are_read_and_written() {
    let options = [
        (r#"scale-type="linear""#, r#"scale-type="logarithmic""#),
        (r#"<tickMarks display="true" />"#, r#"<tickMarks display="false" />"#),
        (r#"<gridLabels display="true" />"#, r#"<gridLabels display="false" />"#),
        (
            r#"<plot origin-positioning="true">"#,
            r#"<plot origin-positioning="true" show-axis-expressions="false">"#,
        ),
        (
            r#"<plot origin-positioning="true">"#,
            r#"<plot origin-positioning="true" background-type="white">"#,
        ),
        (
            "<markers />",
            r#"<markers /><numberFormat><scientific use-e-notation="false" precision="3" show-trailing-zeros="false" radix="dec" imaginary-value="i" /></numberFormat>"#,
        ),
        (
            "<markers />",
            r##"<markers><marker display="true" color="#FF000000" value="10" /></markers>"##,
        ),
        (
            "<markers />",
            r##"<markers><marker display="true" color="#FF5C5435" line-weight="2" value="10" /></markers>"##,
        ),
        (
            "<markers />",
            r##"<markers><marker resultRef="2" display="true" color="#FF000000" line-style="Dash" value="0"><ml:real>3</ml:real></marker></markers>"##,
        ),
        // The value of an expression has 17 digits where 15 do not say which number it is.
        (
            "<markers />",
            r##"<markers><marker display="true" color="#FF000000" value="9.8380387151066646" /></markers>"##,
        ),
        (
            "<markers />",
            r##"<markers><marker display="true" color="#FF000000" value="0.7" /></markers>"##,
        ),
    ];
    for (from, to) in options {
        let xml = PLOT.replacen(from, to, 1);
        let mut ws = read_bytes(&zip_of(&[("mathcad/worksheet.xml", &sheet(&xml))])).unwrap();
        let Content::Plot(p) = &mut ws.regions[0].content else { panic!("not a plot: {to}") };
        // (the value of a marker is that of its formula)
        p.x.markers.iter_mut().filter(|m| m.expr.is_some()).for_each(|m| m.value = Some(0.0));
        let written = part(&ws, "mathcad/worksheet.xml");
        assert!(written.contains(to), "{to}\n{written}");
        let result = part(&ws, "mathcad/result.xml");
        let ids = 4 + usize::from(to.contains("resultRef"));
        assert_eq!(result.matches("<resultData").count(), ids - 1, "{result}");
    }
    // Axes that cross at a mark, and curves with other numbers of points.
    let at = PLOT.replacen("origin-positioning=\"true\"", "origin-positioning=\"false\"", 1);
    let at = at.replacen("<trace ", "<trace num-of-points=\"100\" ", 1);
    let ws = read_bytes(&zip_of(&[("mathcad/worksheet.xml", &sheet(&at))])).unwrap();
    let Content::Plot(p) = &ws.regions[0].content else { panic!("not a plot") };
    assert_eq!((p.x.crosses, p.y.crosses), (Some(0), Some(5)));
    assert_eq!((p.traces[0].points, p.traces[1].points), (100, 500));
    let written = part(&ws, "mathcad/worksheet.xml");
    assert!(written.contains(r#"<axisLine position="origin" positionticmark="5""#), "{written}");
    assert!(written.contains("origin-positioning=\"false\""));
}

fn part(ws: &hypatia_model::Worksheet, name: &str) -> String {
    let bytes = crate::Document::default().save(ws).unwrap();
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

#[test]
fn the_side_of_a_limit_is_read() {
    use hypatia_model::Side;
    let of = |attribute: &str| {
        ex(&format!(
            "<ml:apply><ml:limit{attribute} /><ml:lambda><ml:boundVars><ml:id>x</ml:id></ml:boundVars>\
             <ml:id>x</ml:id></ml:lambda><ml:real>0</ml:real></ml:apply>"
        ))
    };
    for (text, side) in [
        ("", Side::Both),
        (" direction=\"left\"", Side::Left),
        (" direction=\"right\"", Side::Right),
    ] {
        assert!(matches!(of(text), Expr::Apply { op: Op::Limit(s), .. } if s == side), "{text}");
    }
    // Anything else stays as it is in the file.
    assert!(matches!(of(" direction=\"up\""), Expr::Raw(_)));
}
