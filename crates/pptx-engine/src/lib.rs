//! Editable PPTX from a lesson: real text boxes, shapes, connectors and speaker notes.
use ai_core::{Diagram, Lesson};
use std::io::{self, Cursor, Write};
use zip::{write::SimpleFileOptions, ZipWriter};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = "application/vnd.openxmlformats-officedocument.presentationml";
const DECL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const TREE: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const CLRMAP: &str = r#"bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink""#;

fn esc(s: &str) -> String {
    s.chars()
        .filter(|c| matches!(c, '\t' | '\n') || *c >= ' ' && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn rels(list: &[(&str, String)]) -> String {
    let body: String = list
        .iter()
        .enumerate()
        .map(|(i, (kind, target))| {
            format!(
                r#"<Relationship Id="rId{}" Type="{REL}/{kind}" Target="{target}"/>"#,
                i + 1
            )
        })
        .collect();
    format!(
        r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}</Relationships>"#
    )
}

fn xfrm(x: i64, y: i64, w: i64, h: i64, flips: &str) -> String {
    format!(r#"<a:xfrm{flips}><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#)
}

fn paragraphs(lines: &[String], size: u32, bullet: bool) -> String {
    let pr = if bullet {
        r#"<a:pPr marL="285750" indent="-285750"><a:buChar char="•"/></a:pPr>"#
    } else {
        ""
    };
    lines
        .iter()
        .map(|l| {
            format!(
                r#"<a:p>{pr}<a:r><a:rPr lang="en-US" sz="{size}"/><a:t>{}</a:t></a:r></a:p>"#,
                esc(l)
            )
        })
        .collect()
}

/// A shape. `ph` marks placeholders so titles show up in outline view.
fn shape(id: usize, ph: &str, place: &str, fill: &str, paras: &str) -> String {
    let anchor = if ph.is_empty() {
        r#" anchor="ctr""#
    } else {
        ""
    };
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{place}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}</p:spPr><p:txBody><a:bodyPr wrap="square"{anchor}><a:normAutofit/></a:bodyPr><a:lstStyle/>{paras}</p:txBody></p:sp>"#
    )
}

/// Scale the shared layout into the area starting at (left, top).
fn diagram(d: &Diagram, mut id: usize, left: i64, top: i64, max_w: f64, max_h: f64) -> String {
    let Some(l) = visual_engine::layout(d) else {
        return String::new();
    };
    let k = (max_w / l.width).min(max_h / l.height);
    let emu = |v: f64| (v * k) as i64;
    let first = id;
    let mut out = String::new();
    for ((x, y), label) in l.at.iter().zip(&d.nodes) {
        let place = xfrm(
            left + emu(x - visual_engine::BOX_W / 2.0),
            top + emu(y - visual_engine::BOX_H / 2.0),
            emu(visual_engine::BOX_W),
            emu(visual_engine::BOX_H),
            "",
        );
        let fill = r#"<a:solidFill><a:schemeClr val="accent1"><a:lumMod val="20000"/><a:lumOff val="80000"/></a:schemeClr></a:solidFill><a:ln w="12700"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#;
        out += &shape(
            id,
            "",
            &place,
            fill,
            &paragraphs(std::slice::from_ref(label), 1200, false)
                .replace("<a:p>", r#"<a:p><a:pPr algn="ctr"/>"#),
        );
        id += 1;
    }
    for (a, b) in &l.links {
        // Connect side midpoints, so the drawn line matches the glued connection sites.
        let (from, to) = (l.at[*a], l.at[*b]);
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        // Rectangle sites: 0 top, 1 left, 2 bottom, 3 right.
        let (s1, s2) = if dx.abs() / visual_engine::BOX_W > dy.abs() / visual_engine::BOX_H {
            if dx > 0.0 {
                (3, 1)
            } else {
                (1, 3)
            }
        } else if dy > 0.0 {
            (2, 0)
        } else {
            (0, 2)
        };
        let site = |(x, y): (f64, f64), side: u8| match side {
            0 => (x, y - visual_engine::BOX_H / 2.0),
            1 => (x - visual_engine::BOX_W / 2.0, y),
            2 => (x, y + visual_engine::BOX_H / 2.0),
            _ => (x + visual_engine::BOX_W / 2.0, y),
        };
        let ((x1, y1), (x2, y2)) = (site(from, s1), site(to, s2));
        let flips = format!(
            "{}{}",
            if x2 < x1 { r#" flipH="1""# } else { "" },
            if y2 < y1 { r#" flipV="1""# } else { "" }
        );
        let place = xfrm(
            left + emu(x1.min(x2)),
            top + emu(y1.min(y2)),
            emu((x2 - x1).abs()),
            emu((y2 - y1).abs()),
            &flips,
        );
        let tail = if l.arrows {
            r#"<a:tailEnd type="triangle"/>"#
        } else {
            ""
        };
        out += &format!(
            r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="Link {id}"/><p:cNvCxnSpPr><a:stCxn id="{}" idx="{}"/><a:endCxn id="{}" idx="{}"/></p:cNvCxnSpPr><p:nvPr/></p:nvCxnSpPr><p:spPr>{place}<a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="19050"><a:solidFill><a:schemeClr val="dk2"/></a:solidFill>{tail}</a:ln></p:spPr></p:cxnSp>"#,
            first + a,
            s1,
            first + b,
            s2
        );
        id += 1;
    }
    out
}

fn slide_xml(shapes: &str) -> String {
    format!(
        r#"{DECL}<p:sld {NS}><p:cSld><p:spTree>{TREE}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    )
}

fn title(text: &str, y: i64, h: i64, size: u32) -> String {
    shape(
        2,
        r#"<p:ph type="title"/>"#,
        &xfrm(457_200, y, 11_277_600, h, ""),
        "",
        &paragraphs(&[text.into()], size, false),
    )
}

fn theme() -> String {
    let colour = |n: &str, v: &str| format!(r#"<a:{n}><a:srgbClr val="{v}"/></a:{n}>"#);
    let colours: String = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "14213A"),
        ("lt2", "EEF3FB"),
        ("accent1", "3A5FA8"),
        ("accent2", "FFB703"),
        ("accent3", "2A9D8F"),
        ("accent4", "8E6BBF"),
        ("accent5", "D1495B"),
        ("accent6", "6C757D"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ]
    .iter()
    .map(|(n, v)| colour(n, v))
    .collect();
    let font = r#"<a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/>"#;
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#.repeat(3);
    let line =
        r#"<a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#.repeat(3);
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    format!(
        r#"{DECL}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="AVT"><a:themeElements><a:clrScheme name="AVT">{colours}</a:clrScheme><a:fontScheme name="AVT"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="AVT"><a:fillStyleLst>{fill}</a:fillStyleLst><a:lnStyleLst>{line}</a:lnStyleLst><a:effectStyleLst>{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
    )
}

/// Title slide, one slide per lesson slide, and a sources slide when there are passages.
pub fn export(lesson: &Lesson) -> io::Result<Vec<u8>> {
    // (shapes, speaker notes)
    let mut slides = vec![(
        title(&lesson.title, 2_286_000, 1_600_000, 4400),
        String::new(),
    )];
    for s in &lesson.slides {
        let has = visual_engine::layout(&s.diagram).is_some();
        let width = if has { 5_300_000 } else { 11_277_600 };
        let mut shapes = title(&s.heading, 320_000, 900_000, 3200);
        shapes += &shape(
            3,
            r#"<p:ph type="body" idx="1"/>"#,
            &xfrm(457_200, 1_500_000, width, 4_900_000, ""),
            "",
            &paragraphs(&s.points, 2000, true),
        );
        shapes += &diagram(
            &s.diagram,
            4,
            6_000_000,
            1_500_000,
            5_700_000.0,
            4_900_000.0,
        );
        slides.push((shapes, s.narration.clone()));
    }
    if !lesson.sources.is_empty() {
        let lines: Vec<String> = lesson
            .sources
            .iter()
            .map(|s| format!("[{}] {}, {}", s.number, s.document, s.location))
            .collect();
        let mut shapes = title("Sources", 320_000, 900_000, 3200);
        shapes += &shape(
            3,
            r#"<p:ph type="body" idx="1"/>"#,
            &xfrm(457_200, 1_500_000, 11_277_600, 4_900_000, ""),
            "",
            &paragraphs(&lines, 1800, false),
        );
        slides.push((shapes, String::new()));
    }

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut put = |path: &str, body: String| -> io::Result<()> {
        zip.start_file(path, SimpleFileOptions::default())?;
        zip.write_all(body.as_bytes())
    };
    let over = |part: &str, kind: &str| {
        format!(r#"<Override PartName="/{part}" ContentType="{kind}+xml"/>"#)
    };
    let mut types = over("ppt/presentation.xml", &format!("{CT}.presentation.main"))
        + &over(
            "ppt/slideMasters/slideMaster1.xml",
            &format!("{CT}.slideMaster"),
        )
        + &over(
            "ppt/slideLayouts/slideLayout1.xml",
            &format!("{CT}.slideLayout"),
        )
        + &over(
            "ppt/notesMasters/notesMaster1.xml",
            &format!("{CT}.notesMaster"),
        )
        + &over(
            "ppt/theme/theme1.xml",
            "application/vnd.openxmlformats-officedocument.theme",
        )
        + &over(
            "ppt/theme/theme2.xml",
            "application/vnd.openxmlformats-officedocument.theme",
        );
    let mut pres_rels = vec![
        ("slideMaster", "slideMasters/slideMaster1.xml".to_string()),
        ("notesMaster", "notesMasters/notesMaster1.xml".to_string()),
        ("theme", "theme/theme1.xml".to_string()),
    ];
    let mut ids = String::new();
    for (i, (shapes, notes)) in slides.iter().enumerate() {
        let n = i + 1;
        types += &over(&format!("ppt/slides/slide{n}.xml"), &format!("{CT}.slide"));
        pres_rels.push(("slide", format!("slides/slide{n}.xml")));
        ids += &format!(
            r#"<p:sldId id="{}" r:id="rId{}"/>"#,
            255 + n,
            pres_rels.len()
        );
        put(&format!("ppt/slides/slide{n}.xml"), slide_xml(shapes))?;
        let mut links = vec![(
            "slideLayout",
            "../slideLayouts/slideLayout1.xml".to_string(),
        )];
        if !notes.is_empty() {
            links.push(("notesSlide", format!("../notesSlides/notesSlide{n}.xml")));
            types += &over(
                &format!("ppt/notesSlides/notesSlide{n}.xml"),
                &format!("{CT}.notesSlide"),
            );
            let body = shape(
                2,
                r#"<p:ph type="body" idx="1"/>"#,
                "",
                "",
                &paragraphs(std::slice::from_ref(notes), 1200, false),
            );
            put(
                &format!("ppt/notesSlides/notesSlide{n}.xml"),
                format!(
                    r#"{DECL}<p:notes {NS}><p:cSld><p:spTree>{TREE}{body}</p:spTree></p:cSld></p:notes>"#
                ),
            )?;
            put(
                &format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"),
                rels(&[
                    ("notesMaster", "../notesMasters/notesMaster1.xml".into()),
                    ("slide", format!("../slides/slide{n}.xml")),
                ]),
            )?;
        }
        put(&format!("ppt/slides/_rels/slide{n}.xml.rels"), rels(&links))?;
    }
    put(
        "[Content_Types].xml",
        format!(
            r#"{DECL}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{types}</Types>"#
        ),
    )?;
    put(
        "_rels/.rels",
        rels(&[("officeDocument", "ppt/presentation.xml".into())]),
    )?;
    put(
        "ppt/presentation.xml",
        format!(
            r#"{DECL}<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id="rId2"/></p:notesMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#
        ),
    )?;
    put("ppt/_rels/presentation.xml.rels", rels(&pres_rels))?;
    put(
        "ppt/slideMasters/slideMaster1.xml",
        format!(
            r#"{DECL}<p:sldMaster {NS}><p:cSld><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMap {CLRMAP}/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
        ),
    )?;
    put(
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        rels(&[
            ("slideLayout", "../slideLayouts/slideLayout1.xml".into()),
            ("theme", "../theme/theme1.xml".into()),
        ]),
    )?;
    put(
        "ppt/slideLayouts/slideLayout1.xml",
        format!(
            r#"{DECL}<p:sldLayout {NS} type="obj"><p:cSld name="Content"><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#
        ),
    )?;
    put(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        rels(&[("slideMaster", "../slideMasters/slideMaster1.xml".into())]),
    )?;
    put(
        "ppt/notesMasters/notesMaster1.xml",
        format!(
            r#"{DECL}<p:notesMaster {NS}><p:cSld><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMap {CLRMAP}/></p:notesMaster>"#
        ),
    )?;
    put(
        "ppt/notesMasters/_rels/notesMaster1.xml.rels",
        rels(&[("theme", "../theme/theme2.xml".into())]),
    )?;
    put("ppt/theme/theme1.xml", theme())?;
    put("ppt/theme/theme2.xml", theme())?;
    Ok(zip.finish()?.into_inner())
}
