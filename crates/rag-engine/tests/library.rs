use rag_engine::{Error, Library};
use std::io::{Cursor, Write};

fn archive(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn pdf(line: &str) -> Vec<u8> {
    let stream = format!("BT /F1 12 Tf 72 720 Td ({line}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".into(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let xref = out.len();
    out += "xref\n0 6\n0000000000 65535 f \n";
    for o in offsets {
        out += &format!("{o:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF");
    out.into_bytes()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("avt-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn every_format_is_searchable_with_a_location_and_survives_reopen() {
    let dir = temp("formats");
    let lib = Library::open(&dir).unwrap();
    lib.add("a.pdf", &pdf("Mitochondria release energy"))
        .unwrap();
    lib.add(
        "b.docx",
        &archive(&[(
            "word/document.xml",
            "<w:d><w:p><w:t>Osmosis &amp; diffusion move water</w:t></w:p></w:d>",
        )]),
    )
    .unwrap();
    lib.add(
        "c.pptx",
        &archive(&[(
            "ppt/slides/slide2.xml",
            "<s><a:p><a:t>Volcanoes erupt magma</a:t></a:p></s>",
        )]),
    )
    .unwrap();
    lib.add("d.md", b"Glaciers carve valleys.").unwrap();
    drop(lib);

    let lib = Library::open(&dir).unwrap();
    assert_eq!(lib.list().len(), 4);
    let first = |q: &str| lib.search(q, 4).unwrap().remove(0);
    assert_eq!(first("what do mitochondria do?").location, "page 1");
    assert!(first("osmosis").text.contains("Osmosis & diffusion"));
    assert_eq!(first("volcano").location, "slide file 2");
    assert_eq!(first("glacier valley").document, "d.md");
    assert!(lib.search("what is the", 4).unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn duplicates_removal_and_bad_input() {
    let dir = temp("edits");
    let lib = Library::open(&dir).unwrap();
    let text = "photosynthesis ".repeat(400);
    let a = lib.add("x.txt", text.as_bytes()).unwrap();
    assert!(a.chunks > 1);
    assert_eq!(lib.add("copy.txt", text.as_bytes()).unwrap().id, a.id);
    assert!(matches!(
        lib.add("x.exe", b"MZ"),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        lib.add("x.pdf", b"not a pdf"),
        Err(Error::Unreadable(_))
    ));
    lib.remove(&a.id).unwrap();
    assert!(lib.search("photosynthesis", 4).unwrap().is_empty());
    assert!(matches!(lib.remove(&a.id), Err(Error::NotFound)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn semantic_hits_fuse_with_keyword_hits_and_are_removed_with_the_document() {
    let dir = temp("vectors");
    let lib = Library::open(&dir).unwrap();
    let a = lib.add("a.txt", b"Cats purr.").unwrap();
    let b = lib.add("b.txt", b"Felines vocalise softly.").unwrap();
    for (d, v) in [(&a, vec![1.0, 0.0]), (&b, vec![0.9, 0.1])] {
        assert!(lib.needs_vectors(&d.id));
        lib.store_vectors(&d.id, lib.chunk_list(&d.id).unwrap(), vec![v])
            .unwrap();
    }
    let semantic = lib.semantic_search(&[1.0, 0.0], 0.5, 4).unwrap();
    assert_eq!(semantic.len(), 2);
    let fused = rag_engine::fuse(lib.search("felines", 4).unwrap(), semantic, 4);
    assert_eq!(
        (fused[0].document.as_str(), fused[0].number, fused.len()),
        ("b.txt", 1, 2)
    );
    lib.remove(&b.id).unwrap();
    assert_eq!(lib.semantic_search(&[1.0, 0.0], 0.5, 4).unwrap().len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}
