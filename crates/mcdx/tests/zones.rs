//! Headers and footers, with their own relationships.
use hypatia_mcdx::{Document, read_bytes};
use hypatia_model::{
    AutoKind, AutoText, Content, Expr, Frame, Math, MathResult, Region, Text, Worksheet, Zone,
};
use std::io::{Cursor, Read, Write};

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn part(package: &[u8], name: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut s = String::new();
    z.by_name(name).ok()?.read_to_string(&mut s).unwrap();
    Some(s)
}

const NS: &str = r#"xmlns="http://schemas.mathsoft.com/worksheet50" xmlns:ml="http://schemas.mathsoft.com/math50""#;

/// As Mathcad writes it (recorded): a page number, bold, a text and a formula never worked out.
fn field(id: u32, kind: &str) -> String {
    format!(
        r##"<region region-id="{id}" actualWidth="91" actualHeight="19.7" top="9.4488188976377945" left="0"><fieldText><text><FlowDocument FontFamily="Tahoma" FontWeight="Bold" FontSize="14.6666666666667" Foreground="#FF000000" xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"><Paragraph>Seite 1 von 1</Paragraph></FlowDocument></text>{kind}</fieldText></region>"##
    )
}

fn rels(all: &[(&str, &str, &str)]) -> String {
    let one = |(id, kind, target): &(&str, &str, &str)| {
        format!(
            r#"<Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="/{target}" Id="{id}" />"#
        )
    };
    format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
        all.iter().map(one).collect::<String>()
    )
}

const PAGE: &str = r#"<pageNumber template="Page_@PageNo_of_@PagesTotal" />"#;

fn package() -> Vec<u8> {
    let xaml = |s: &str| {
        let x = format!(
            r#"<Section xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"><Paragraph><Run>{s}</Run></Paragraph></Section>"#
        );
        zip_of(&[("Xaml/Document.xaml", x.as_bytes())])
    };
    let sheet = format!(
        r#"<worksheet {NS}><regions><region region-id="0" top="20" left="0" width="200"><text item-idref="Rone"/></region><region region-id="1" top="60" left="0"><math resultRef="0"><ml:id>a</ml:id></math></region></regions></worksheet>"#
    );
    // Its ids are those of the worksheet again, which Mathcad does not do.
    let header = format!(
        r#"<header {NS}><regions>{}<region region-id="1" top="28.3" left="94.5" width="200"><text item-idref="Rtwo"/></region><region region-id="2" top="28.3" left="300"><math resultRef="1"><ml:id>b</ml:id></math></region>{}</regions></header>"#,
        field(0, PAGE),
        field(3, r#"<pageNumber template="Unknown_@PageNo" />"#)
    );
    let footer = format!(
        r#"<footer {NS}><regions><region region-id="9" top="9.4" left="0" height="50" width="60"><picture><png item-idref="Rpng" display-width="60" display-height="50"/></picture></region></regions></footer>"#
    );
    zip_of(&[
        ("[Content_Types].xml", br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"></Types>"#),
        ("mathcad/worksheet.xml", sheet.as_bytes()),
        (
            "mathcad/result.xml",
            br#"<resultsList xmlns:ml="http://schemas.mathsoft.com/math50" xmlns="http://schemas.mathsoft.com/result10"><resultData result-id="0" calculation-status="Synchronized" /><resultData result-id="1" calculation-status="Pending"><ml:result /></resultData></resultsList>"#,
        ),
        ("mathcad/header.xml", header.as_bytes()),
        ("mathcad/footer.xml", footer.as_bytes()),
        ("mathcad/_rels/worksheet.xml.rels", rels(&[("Rone", "flowDocument", "mathcad/xaml/T0.XamlPackage")]).as_bytes()),
        ("mathcad/_rels/header.xml.rels", rels(&[("Rtwo", "flowDocument", "mathcad/xaml/T1.XamlPackage")]).as_bytes()),
        ("mathcad/_rels/footer.xml.rels", rels(&[("Rpng", "image", "mathcad/media/Image1.png")]).as_bytes()),
        ("mathcad/xaml/T0.XamlPackage", &xaml("Blatt")),
        ("mathcad/xaml/T1.XamlPackage", &xaml("Kopf")),
        ("mathcad/media/Image1.png", b"\x89PNG"),
    ])
}

fn words(r: &Region) -> &str {
    let Content::Text(t) = &r.content else { panic!("{r:?}") };
    &t.paragraphs[0]
}

#[test]
fn headers_and_footers_are_read() {
    let ws = read_bytes(&package()).unwrap();
    let zones: Vec<_> = ws.regions.iter().map(|r| r.frame.zone).collect();
    use Zone::{Footer as F, Header as H, Sheet as S};
    assert_eq!(zones, [S, S, H, H, H, H, F]);
    let mut ids: Vec<_> = ws.regions.iter().map(|r| r.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 7, "every region has an id of its own");
    let Content::Auto(a) = &ws.regions[2].content else { panic!("{:?}", ws.regions[2]) };
    assert_eq!((a.kind, a.shown.as_str()), (AutoKind::PageNumber(4), "Seite 1 von 1"));
    assert!(a.format.contains(r#"FontWeight="Bold""#));
    assert_eq!((words(&ws.regions[0]), words(&ws.regions[3])), ("Blatt", "Kopf"));
    // What is not known is kept, and nothing there is worked out.
    assert!(matches!(ws.regions[5].content, Content::Raw(_)));
    assert_eq!(ws.reading_order().len(), 2);
    assert_eq!(ws.reading_order_in(H).len(), 4);
}

#[test]
fn headers_and_footers_survive_saving() {
    let doc = Document::from_bytes(package()).unwrap();
    let saved = doc.save(&doc.worksheet).unwrap();
    let back = read_bytes(&saved).unwrap();
    assert_eq!(back.regions, doc.worksheet.regions);
    let header = part(&saved, "mathcad/header.xml").unwrap();
    assert!(header.contains(PAGE) && header.contains("Unknown_@PageNo"), "{header}");
    // Results are numbered through all three parts.
    assert!(header.contains(r#"resultRef="1""#), "{header}");
    assert_eq!(part(&saved, "mathcad/result.xml").unwrap().matches("<resultData").count(), 2);
    // Without its picture the footer is empty, and the picture goes.
    let mut ws = doc.worksheet.clone();
    ws.regions.pop();
    let saved = doc.save(&ws).unwrap();
    assert!(part(&saved, "mathcad/footer.xml").unwrap().contains("<regions></regions>"));
    assert!(part(&saved, "mathcad/media/Image1.png").is_none());
}

#[test]
fn copies_in_another_zone_bring_their_relationships() {
    let mut doc = Document::from_bytes(package()).unwrap();
    let mut ws = doc.worksheet.clone();
    // The sheet's text into the footer, the footer's picture into the header; the originals go.
    for (from, zone) in [(0, Zone::Footer), (6, Zone::Header)] {
        let mut copy = ws.regions[from].clone();
        let old = copy.id;
        copy.id = doc.free_id();
        copy.frame.zone = zone;
        doc.copy_original(old, copy.id);
        ws.regions.push(copy);
    }
    ws.regions.remove(6);
    ws.regions.remove(0);
    let saved = doc.save(&ws).unwrap();
    let back = read_bytes(&saved).unwrap();
    let last = |z| back.regions.iter().rfind(|r| r.frame.zone == z).unwrap();
    assert_eq!(words(last(Zone::Footer)), "Blatt");
    assert!(
        matches!(&last(Zone::Header).content, Content::Picture(p) if p.part.ends_with("Image1.png"))
    );
    assert!(part(&saved, "mathcad/_rels/worksheet.xml.rels").unwrap().matches("Rone").count() == 0);
}

#[test]
fn a_new_sheet_gets_header_and_footer() {
    let region = |id, zone, content| Region {
        id,
        frame: Frame { zone, top: 9.45, width: Some(200.0), ..Frame::default() },
        content,
    };
    let text = Text { paragraphs: vec!["Blatt 5".into()], ..Text::default() };
    let auto =
        |kind| Content::Auto(AutoText { kind, format: String::new(), shown: "a & b".into() });
    let math = Content::Math(Math {
        expr: Expr::id("x"),
        result: MathResult { status: Some("Pending".into()), ..MathResult::default() },
        format: None,
        kept: None,
    });
    let ws = Worksheet {
        regions: vec![
            region(0, Zone::Footer, auto(AutoKind::PageNumber(4))),
            region(1, Zone::Header, Content::Text(text)),
            region(2, Zone::Header, auto(AutoKind::DateSaved(6))),
            region(3, Zone::Sheet, math),
            region(4, Zone::Footer, auto(AutoKind::FilePath)),
        ],
        ..Worksheet::default()
    };
    let saved = Document::default().save(&ws).unwrap();
    let back = read_bytes(&saved).unwrap();
    let ids: Vec<_> = back.regions.iter().map(|r| r.id).collect();
    assert_eq!(ids, [3, 1, 2, 0, 4]);
    let kinds: Vec<_> = back
        .regions
        .iter()
        .filter_map(|r| match &r.content {
            Content::Auto(a) => Some((a.kind, a.shown.as_str())),
            _ => None,
        })
        .collect();
    use AutoKind::{DateSaved, FilePath, PageNumber};
    assert_eq!(kinds, [(DateSaved(6), "a & b"), (PageNumber(4), "a & b"), (FilePath, "a & b")]);
    assert_eq!(words(&back.regions[1]), "Blatt 5");
    // Without any they stay as in Mathcad's own empty sheets.
    let empty = Document::default().save(&Worksheet::default()).unwrap();
    assert!(part(&empty, "mathcad/header.xml").unwrap().contains("<regions />"));
    assert!(part(&empty, "mathcad/_rels/header.xml.rels").is_none());
}
