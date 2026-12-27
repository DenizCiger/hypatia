//! Builds a tiny `.mcdx` in memory, so this runs without any file.
use hypatia_mcdx::{Error, read_bytes};
use hypatia_model::{Content, Expr, Ident, Label, Op};
use std::io::{Cursor, Write};

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        w.start_file(*name, opts).expect("start file");
        w.write_all(data).expect("write file");
    }
    w.finish().expect("finish zip").into_inner()
}

const WORKSHEET: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<worksheet xmlns="http://schemas.mathsoft.com/worksheet50" xmlns:ml="http://schemas.mathsoft.com/math50">
<regions>
<region region-id="0" width="200" actualWidth="200" actualHeight="17.5" top="20" left="0">
  <text item-idref="Rtext"/></region>
<region region-id="1" height="50" width="60" actualWidth="60" actualHeight="50" top="60" left="0">
  <picture><png item-idref="Rpng" display-width="60" display-height="50"/></picture></region>
<region region-id="2" actualWidth="50" actualHeight="25" top="100" left="0">
  <math resultRef="0"><ml:define><ml:id labels="VARIABLE">a</ml:id><ml:real>2</ml:real></ml:define></math></region>
<region region-id="3" actualWidth="50" actualHeight="25" top="100" left="80">
  <math resultRef="1"><ml:eval><ml:apply><ml:mult /><ml:id labels="VARIABLE" label-is-contextual="true">a</ml:id><ml:real>1.5</ml:real></ml:apply><ml:unitOverride><ml:placeholder /></ml:unitOverride></ml:eval></math></region>
<region region-id="4" top="140" left="0"><math><ml:apply><ml:id labels="FUNCTION">f</ml:id><ml:sequence><ml:real>1</ml:real><ml:real>2</ml:real></ml:sequence></ml:apply></math></region>
</regions></worksheet>"#;

const RESULT: &str = r#"<resultsList xmlns:ml="http://schemas.mathsoft.com/math50" xmlns="http://schemas.mathsoft.com/result10"><resultData result-id="0" calculation-status="Synchronized"/><resultData result-id="1" calculation-status="Synchronized"><ml:result><ml:real>3</ml:real></ml:result></resultData></resultsList>"#;

const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/flowDocument" Target="/mathcad/xaml/T0.XamlPackage" Id="Rtext"/><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="/mathcad/media/Image1.png" Id="Rpng"/></Relationships>"#;

const CALC: &str = r#"<calculation><builtInVariables array-origin="1" convergence-tolerance="0.01" constraint-tolerance="0.02"/><calculationBehavior automatic-recalculation="false"/></calculation>"#;
const PRES: &str = r#"<presentation xmlns:ws="http://schemas.mathsoft.com/worksheet50"><ws:results><general precision="5"/></ws:results></presentation>"#;

const XAML: &str = r#"<Section xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"><Paragraph><Run>Hello &amp; </Run><Run>world</Run></Paragraph><Paragraph><Run></Run></Paragraph></Section>"#;

fn package() -> Vec<u8> {
    let text_pkg = zip_of(&[("Xaml/Document.xaml", XAML.as_bytes())]);
    zip_of(&[
        ("mathcad/worksheet.xml", WORKSHEET.as_bytes()),
        ("mathcad/result.xml", RESULT.as_bytes()),
        ("mathcad/_rels/worksheet.xml.rels", RELS.as_bytes()),
        ("mathcad/settings/calculation.xml", CALC.as_bytes()),
        ("mathcad/settings/presentation.xml", PRES.as_bytes()),
        ("mathcad/xaml/T0.XamlPackage", &text_pkg),
        ("mathcad/media/Image1.png", b"\x89PNG"),
    ])
}

#[test]
fn reads_a_tiny_worksheet() {
    let ws = read_bytes(&package()).expect("reads");
    assert_eq!(ws.regions.len(), 5);

    let Content::Text(t) = &ws.regions[0].content else { panic!("region 0 is not text") };
    assert_eq!(t.paragraphs, ["Hello & world", ""]);
    assert_eq!(t.part.as_deref(), Some("mathcad/xaml/T0.XamlPackage"));
    assert_eq!(ws.regions[0].frame.width, Some(200.0));
    assert_eq!(ws.regions[0].frame.height, None);

    let Content::Picture(p) = &ws.regions[1].content else { panic!("region 1 is not a picture") };
    assert_eq!(p.part, "mathcad/media/Image1.png");
    assert_eq!((p.display_width, p.display_height), (60.0, 50.0));

    let Content::Math(m) = &ws.regions[2].content else { panic!("region 2 is not math") };
    assert_eq!(m.expr.to_string(), "a := 2");
    assert_eq!(m.result.status.as_deref(), Some("Synchronized"));
    assert_eq!(m.result.value, None);

    let Content::Math(m) = &ws.regions[3].content else { panic!("region 3 is not math") };
    assert_eq!(
        m.expr,
        Expr::Eval {
            expr: Box::new(Expr::apply(
                Op::Mult,
                [
                    Expr::Id {
                        name: Ident::new("a"),
                        label: Some(Label::Variable),
                        contextual: true
                    },
                    Expr::real("1.5")
                ]
            )),
            unit: Some(Box::new(Expr::Placeholder)),
        }
    );
    assert_eq!(m.result.value, Some(Expr::real("3")));

    let Content::Math(m) = &ws.regions[4].content else { panic!("region 4 is not math") };
    assert_eq!(m.expr.to_string(), "f(1, 2)");
    assert_eq!(m.result, Default::default());

    assert_eq!(ws.settings.array_origin, 1);
    assert_eq!(ws.settings.convergence_tolerance, 0.01);
    assert_eq!(ws.settings.constraint_tolerance, 0.02);
    assert!(!ws.settings.automatic_recalculation);
    assert_eq!(ws.settings.result_precision, 5);

    let order: Vec<u32> = ws.reading_order().iter().map(|r| r.id).collect();
    assert_eq!(order, [0, 1, 2, 3, 4]);
}

#[test]
fn reads_from_a_file() {
    let dir = std::env::temp_dir().join(format!("hypatia-mcdx-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("tiny.mcdx");
    std::fs::write(&path, package()).expect("write file");
    let ws = hypatia_mcdx::read(&path).expect("reads");
    assert_eq!(ws.regions.len(), 5);
    std::fs::remove_dir_all(&dir).ok();
    assert!(matches!(hypatia_mcdx::read(&dir.join("missing.mcdx")), Err(Error::Io(_))));
}

#[test]
fn oversized_entry_is_refused() {
    let big = vec![b' '; (hypatia_mcdx::MAX_ENTRY_BYTES + 1) as usize];
    let bytes = zip_of(&[("mathcad/worksheet.xml", &big)]);
    assert!(bytes.len() < 1_000_000, "should compress well");
    assert!(matches!(read_bytes(&bytes), Err(Error::TooLarge { .. })));
}

#[test]
fn every_truncation_is_an_error_or_ok_never_a_panic() {
    let bytes = package();
    for n in (0..bytes.len()).step_by(7) {
        let _ = read_bytes(&bytes[..n]);
    }
}

#[test]
fn copied_text_and_pictures_are_saved_with_their_contents() {
    let mut doc = hypatia_mcdx::Document::from_bytes(package()).expect("reads");
    let mut ws = doc.worksheet.clone();
    for i in [0, 1] {
        let mut copy = ws.regions[i].clone();
        copy.id = doc.free_id();
        assert!(ws.regions.iter().all(|r| r.id != copy.id));
        doc.copy_original(ws.regions[i].id, copy.id);
        ws.regions.push(copy);
    }
    let back = read_bytes(&doc.save(&ws).expect("saves")).expect("reads again");
    assert_eq!(back.regions.len(), 7);
    assert_eq!(back.regions[5].content, ws.regions[0].content);
    assert_eq!(back.regions[6].content, ws.regions[1].content);
}

#[test]
fn changed_and_new_texts_are_written_as_new_parts() {
    let doc = hypatia_mcdx::Document::from_bytes(package()).expect("reads");
    let mut ws = doc.worksheet.clone();
    let Content::Text(t) = &mut ws.regions[0].content else { panic!("not text") };
    assert!(!t.fixed && !t.block);
    t.paragraphs[0] = "a <b>\nc & d".into();
    t.formats[0].runs = vec![(2, r#" FontWeight="Bold""#.into()), (9, String::new())];
    let mut new = ws.regions[0].clone();
    new.id = doc.free_id();
    new.content = Content::Text(hypatia_model::Text {
        paragraphs: vec!["neu".into()],
        block: true,
        ..Default::default()
    });
    ws.regions.push(new);
    let bytes = doc.save(&ws).expect("saves");
    let back = hypatia_mcdx::Document::from_bytes(bytes.clone()).expect("reads again");
    let texts: Vec<_> = back
        .worksheet
        .regions
        .iter()
        .filter_map(|r| match &r.content {
            Content::Text(t) => Some((t.paragraphs.clone(), t.block, t.fixed)),
            _ => None,
        })
        .collect();
    assert_eq!(texts[0], (vec!["a <b>\nc & d".into(), String::new()], false, false));
    assert_eq!(texts[1], (vec!["neu".into()], true, false));
    let Content::Text(t) = &back.worksheet.regions[0].content else { panic!("not text") };
    assert_eq!(t.formats[0].runs[0], (2, r#" FontWeight="Bold""#.to_owned()));
    // The old part is no longer shown anywhere, so it is gone; the picture stays.
    assert!(doc.part("mathcad/xaml/T0.XamlPackage").is_ok());
    assert!(back.part("mathcad/xaml/T0.XamlPackage").is_err());
    assert!(back.part("mathcad/media/Image1.png").is_ok());
    // Saved once more, nothing changes.
    let again = read_bytes(&back.save(&back.worksheet).expect("saves")).expect("reads");
    assert_eq!(again, back.worksheet);
}

#[test]
fn pictures_are_put_in_and_resized() {
    let mut doc = hypatia_mcdx::Document::from_bytes(package()).expect("reads");
    let mut ws = doc.worksheet.clone();
    let Content::Picture(p) = &mut ws.regions[1].content else { panic!("not a picture") };
    (p.display_width, p.display_height) = (120.0, 100.0);
    let part = doc.add_picture(b"GIF89a".to_vec(), "gif").expect("fits");
    assert_ne!(part, doc.add_picture(b"unused".to_vec(), "png").expect("fits"));
    let mut new = ws.regions[1].clone();
    new.id = doc.free_id();
    new.content = Content::Picture(hypatia_model::Picture {
        part: part.clone(),
        display_width: 30.0,
        display_height: 20.0,
    });
    ws.regions.push(new);
    let back = hypatia_mcdx::Document::from_bytes(doc.save(&ws).expect("saves")).expect("reads");
    let pictures: Vec<_> = back
        .worksheet
        .regions
        .iter()
        .filter_map(|r| match &r.content {
            Content::Picture(p) => Some((p.part.as_str(), p.display_width, p.display_height)),
            _ => None,
        })
        .collect();
    assert_eq!(pictures[0], ("mathcad/media/Image1.png", 120.0, 100.0));
    assert_eq!(pictures[1], (part.as_str(), 30.0, 20.0));
    assert_eq!(back.part(&part).expect("there"), b"GIF89a");
    // Deleted pictures leave the file, and a new worksheet can hold one too.
    let mut ws = back.worksheet.clone();
    ws.regions.retain(|r| !matches!(r.content, Content::Picture(_)));
    let less = hypatia_mcdx::Document::from_bytes(back.save(&ws).expect("saves")).expect("reads");
    assert!(less.part(&part).is_err() && less.part("mathcad/media/Image1.png").is_err());
    let mut doc = hypatia_mcdx::Document::default();
    let part = doc.add_picture(b"GIF89a".to_vec(), "gif").expect("fits");
    let mut ws = back.worksheet.clone();
    ws.regions.retain(|r| matches!(&r.content, Content::Picture(p) if p.part == part));
    assert_eq!(ws.regions.len(), 1);
    let bytes = doc.save(&ws).expect("saves");
    let back = hypatia_mcdx::Document::from_bytes(bytes).expect("reads");
    assert_eq!(back.worksheet.regions, ws.regions);
    let types = String::from_utf8(back.part("[Content_Types].xml").expect("there")).expect("text");
    assert!(types.contains(r#"Extension="gif""#), "{types}");
}
