//! Text extraction. Each section keeps the location used in citations.
use crate::Error;
use quick_xml::{events::Event, Reader};
use std::io::{Cursor, Read};

pub struct Section {
    pub location: String,
    pub text: String,
}

/// Cap on decompressed XML, so a small archive cannot exhaust memory.
const MAX_XML: u64 = 8 * 1024 * 1024;

pub fn extract(name: &str, bytes: &[u8]) -> Result<Vec<Section>, Error> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let sections = match ext.as_str() {
        "txt" | "md" => vec![Section {
            location: "text".into(),
            text: String::from_utf8(bytes.to_vec())
                .map_err(|_| Error::Unreadable("not UTF-8 text".into()))?,
        }],
        "pdf" => pdf_extract::extract_text_from_mem_by_pages(bytes)
            .map_err(|e| Error::Unreadable(e.to_string()))?
            .into_iter()
            .enumerate()
            .map(|(i, text)| Section {
                location: format!("page {}", i + 1),
                text,
            })
            .collect(),
        "docx" => vec![Section {
            location: "body".into(),
            text: xml_text(&mut open(bytes)?, "word/document.xml")?,
        }],
        "pptx" => slides(bytes)?,
        _ => return Err(Error::Unsupported(ext)),
    };
    if sections.iter().all(|s| s.text.trim().is_empty()) {
        return Err(Error::Unreadable(
            "no text found (scanned pages need OCR, which is not built)".into(),
        ));
    }
    Ok(sections)
}

type Archive<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

fn open(bytes: &[u8]) -> Result<Archive<'_>, Error> {
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| Error::Unreadable(e.to_string()))
}

/// Slides are numbered by file name, which can differ from display order after reordering.
fn slides(bytes: &[u8]) -> Result<Vec<Section>, Error> {
    let mut zip = open(bytes)?;
    let mut numbers: Vec<u32> = zip
        .file_names()
        .filter_map(|n| {
            n.ok()?
                .strip_prefix("ppt/slides/slide")?
                .strip_suffix(".xml")?
                .parse()
                .ok()
        })
        .collect();
    numbers.sort_unstable();
    if numbers.len() > 500 {
        return Err(Error::Unreadable("more than 500 slides".into()));
    }
    let mut total = 0;
    numbers
        .into_iter()
        .map(|n| {
            let text = xml_text(&mut zip, &format!("ppt/slides/slide{n}.xml"))?;
            total += text.len() as u64;
            if total > MAX_XML {
                return Err(Error::Unreadable("too much text".into()));
            }
            Ok(Section {
                location: format!("slide file {n}"),
                text,
            })
        })
        .collect()
}

/// Collects `w:t` / `a:t` runs, one line per paragraph.
fn xml_text(zip: &mut Archive<'_>, entry: &str) -> Result<String, Error> {
    let bad = |e: &dyn std::fmt::Display| Error::Unreadable(e.to_string());
    let mut xml = String::new();
    let file = zip.by_name(entry).map_err(|e| bad(&e))?;
    file.take(MAX_XML + 1)
        .read_to_string(&mut xml)
        .map_err(|e| bad(&e))?;
    if xml.len() as u64 > MAX_XML {
        return Err(Error::Unreadable("document XML is too large".into()));
    }
    let mut reader = Reader::from_str(&xml);
    let (mut out, mut in_text) = (String::new(), false);
    loop {
        match reader.read_event().map_err(|e| bad(&e))? {
            Event::Start(e) if e.local_name().as_ref() == "t" => in_text = true,
            Event::End(e) if e.local_name().as_ref() == "t" => in_text = false,
            Event::End(e) if e.local_name().as_ref() == "p" => out.push('\n'),
            Event::Empty(e) if matches!(e.local_name().as_ref(), "tab" | "br") => out.push(' '),
            Event::Text(t) if in_text => out.push_str(&t),
            // quick-xml reports &amp; and friends as separate events.
            Event::GeneralRef(r) if in_text => {
                let name: &str = &r;
                if let Some(c) = r.resolve_char_ref().map_err(|e| bad(&e))? {
                    out.push(c);
                } else if let Some(s) = quick_xml::escape::resolve_xml_entity(name) {
                    out.push_str(s);
                }
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}
