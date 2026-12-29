use ai_core::{Diagram, DiagramKind, Lesson, Slide, Source};
use std::io::{Cursor, Read};

#[test]
fn package_has_slides_notes_shapes_and_escaped_text() {
    let slide = |kind| Slide {
        heading: "Water & <ice>".into(),
        points: vec!["one".into(), "two\u{1}".into()],
        narration: "Spoken words".into(),
        diagram: Diagram {
            kind,
            nodes: vec!["Sea".into(), "Cloud".into(), "Rain".into()],
        },
    };
    let lesson = Lesson {
        id: "1".into(),
        title: "Water".into(),
        slides: vec![slide(DiagramKind::Cycle), slide(DiagramKind::None)],
        sources: vec![Source {
            number: 1,
            document: "a.pdf".into(),
            location: "page 2".into(),
            text: "t".into(),
        }],
        model_id: "test".into(),
    };
    let bytes = pptx_engine::export(&lesson).unwrap();
    if let Ok(path) = std::env::var("AVT_PPTX_OUT") {
        std::fs::write(path, &bytes).unwrap();
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut read = |n: &str| {
        let mut s = String::new();
        zip.by_name(n).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let second = read("ppt/slides/slide2.xml");
    assert!(second.contains("Water &amp; &lt;ice&gt;") && !second.contains('\u{1}'));
    assert_eq!(second.matches("<p:cxnSp>").count(), 3);
    assert!(read("ppt/notesSlides/notesSlide2.xml").contains("Spoken words"));
    assert!(read("ppt/slides/slide4.xml").contains("a.pdf, page 2"));
}
