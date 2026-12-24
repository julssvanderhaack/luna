use super::*;
use std::io::Write;

fn zipped(dir: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let path = dir.join(name);
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    for (entry, content) in files {
        zip.start_file(*entry, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

/// Cada pieza, como «dónde: texto».
fn lines(path: &Path) -> Vec<String> {
    let pieces = read(path, &Cancel::default()).unwrap_or_else(|| panic!("no se lee {path:?}"));
    pieces
        .iter()
        .map(|p| match &p.place {
            Place::Page(n) => format!("pág {n}: {}", p.text),
            Place::Paragraph(n) => format!("§{n}: {}", p.text),
            Place::Row { sheet, row } => format!("{sheet}!{row}: {}", p.text),
            Place::Slide(n) => format!("diap {n}: {}", p.text),
        })
        .collect()
}

/// Un PDF con esas páginas (lo que se dibuja en cada una), en Helvetica.
fn pdf_of(dir: &Path, pages: &[&str]) -> PathBuf {
    let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string()];
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    objects.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into());
    for (i, content) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", 5 + 2 * i));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let xref = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    offsets.iter().for_each(|o| out += &format!("{o:010} 00000 n \n"));
    out += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    let path = dir.join("hojas.pdf");
    std::fs::write(&path, out).unwrap();
    path
}

#[test]
fn pdf_por_lineas_y_paginas() {
    let d = tempfile::tempdir().unwrap();
    // Sin espacios dibujados (un hueco los hace), con un ajuste pequeño entre letras, con
    // tildes, en dos renglones; y la segunda página, con texto invisible y girado.
    let p = pdf_of(
        d.path(),
        &[
            "BT /F1 12 Tf 72 770 Td [(Factura) -600 (de la lu) -40 (z)] TJ 0 -20 Td (canci\\363n del verano) Tj ET",
            "BT /F1 12 Tf 3 Tr 72 700 Td (escaneado) Tj ET BT /F1 12 Tf 0 1 -1 0 300 100 Tm (de lado) Tj ET",
        ],
    );
    assert_eq!(lines(&p), ["pág 1: Factura de la luz", "pág 1: canción del verano", "pág 2: escaneado", "pág 2: de lado"]);
}

#[test]
fn word_con_cuadros_y_pie() {
    let d = tempfile::tempdir().unwrap();
    let w = r#"xmlns:w="w" xmlns:mc="mc""#;
    let body = format!(
        r#"<w:document {w}><w:body><w:p><w:r><w:t>Hola, </w:t></w:r><w:r><w:t>Ana.</w:t></w:r></w:p><w:p/>
        <w:p><w:r><mc:AlternateContent><mc:Choice><w:p><w:t>En un cuadro</w:t></w:p></mc:Choice><mc:Fallback><w:p><w:t>En un cuadro</w:t></w:p></mc:Fallback></mc:AlternateContent></w:r></w:p>
        <w:p><w:r><w:t>uno</w:t><w:tab/><w:t>dos</w:t><w:instrText>PAGE</w:instrText></w:r></w:p></w:body></w:document>"#
    );
    let foot = format!(r#"<w:ftr {w}><w:p><w:t>Pie de página</w:t></w:p></w:ftr>"#);
    let p = zipped(d.path(), "carta.docx", &[("word/document.xml", &body), ("word/footer1.xml", &foot)]);
    assert_eq!(lines(&p), ["§1: Hola, Ana.", "§2: En un cuadro", "§3: uno dos", "§0: Pie de página"]);
}

#[test]
fn powerpoint_y_libreoffice() {
    let d = tempfile::tempdir().unwrap();
    let slide = |t: &str| format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>"#);
    let p = zipped(d.path(), "charla.pptx", &[("ppt/slides/slide10.xml", &slide("última")), ("ppt/slides/slide2.xml", &slide("segunda"))]);
    assert_eq!(lines(&p), ["diap 2: segunda", "diap 10: última"]);

    let ns = r#"xmlns:office="o" xmlns:text="t" xmlns:draw="d""#;
    let text = format!(r#"<office:document-content {ns}><office:body><text:h>Título</text:h><text:p>Con <text:span>negrita</text:span><text:s/>y más</text:p></office:body></office:document-content>"#);
    let p = zipped(d.path(), "nota.odt", &[("content.xml", &text)]);
    assert_eq!(lines(&p), ["§1: Título", "§2: Con negrita y más"]);

    let deck = format!(r#"<office:document-content {ns}><draw:page><text:p>Portada</text:p></draw:page><draw:page><text:p>Fin</text:p></draw:page></office:document-content>"#);
    let p = zipped(d.path(), "charla.odp", &[("content.xml", &deck)]);
    assert_eq!(lines(&p), ["diap 1: Portada", "diap 2: Fin"]);

    // Las que se abren ya proyectándose, las plantillas y la del antiguo OpenOffice.
    for name in ["charla.ppsx", "charla.ppsm", "charla.pptm", "charla.potx", "charla.potm"] {
        assert_eq!(lines(&zipped(d.path(), name, &[("ppt/slides/slide1.xml", &slide("hola"))])), ["diap 1: hola"], "{name}");
    }
    let old = format!(r#"<!DOCTYPE office:document-content PUBLIC "-//OpenOffice.org//DTD OfficeDocument 1.0//EN" "office.dtd">{deck}"#);
    for name in ["charla.otp", "charla.sxi", "charla.sti"] {
        assert_eq!(lines(&zipped(d.path(), name, &[("content.xml", &old)])), ["diap 1: Portada", "diap 2: Fin"], "{name}");
    }
    // Las planas son el XML, sin zip.
    std::fs::write(d.path().join("charla.fodp"), &deck).unwrap();
    std::fs::write(d.path().join("nota.fodt"), &text).unwrap();
    assert_eq!(lines(&d.path().join("charla.fodp")), ["diap 1: Portada", "diap 2: Fin"]);
    assert_eq!(lines(&d.path().join("nota.fodt")), ["§1: Título", "§2: Con negrita y más"]);
}

#[test]
fn excel_por_filas() {
    let d = tempfile::tempdir().unwrap();
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let text = |at: &str, t: &str| format!(r#"<c r="{at}" t="inlineStr"><is><t>{t}</t></is></c>"#);
    let sheet = |rows: &str| format!(r#"<worksheet xmlns="{main}"><sheetData>{rows}</sheetData></worksheet>"#);
    let first = sheet(&format!(r#"<row r="1">{}{}</row><row r="3">{}<c r="B3"><v>45.2</v></c><c r="C3"><v>1200</v></c></row>"#, text("A1", "Concepto"), text("B1", "Importe"), text("A3", "Luz")));
    let second = sheet(&format!(r#"<row r="2">{}</row>"#, text("B2", "pendiente")));
    let book = format!(r#"<workbook xmlns="{main}" xmlns:r="{rel}"><sheets><sheet name="Gastos" sheetId="1" r:id="rId1"/><sheet name="Notas" sheetId="2" r:id="rId2"/></sheets></workbook>"#);
    let target = |i: u32| format!(r#"<Relationship Id="rId{i}" Type="{rel}/worksheet" Target="worksheets/sheet{i}.xml"/>"#);
    let rels = format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}{}</Relationships>"#, target(1), target(2));
    let p = zipped(d.path(), "cuentas.xlsx", &[("xl/workbook.xml", &book), ("xl/_rels/workbook.xml.rels", &rels), ("xl/worksheets/sheet1.xml", &first), ("xl/worksheets/sheet2.xml", &second)]);
    assert_eq!(lines(&p), ["Gastos!1: Concepto · Importe", "Gastos!3: Luz · 45,2 · 1200", "Notas!2: pendiente"]);

    // La de LibreOffice, con una sola hoja: sin nombre.
    let ns = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0""#;
    let content = format!(
        r#"<office:document-content {ns}><office:body><office:spreadsheet><table:table table:name="Hoja1"><table:table-row><table:table-cell office:value-type="string"><text:p>Agua</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="12.5"><text:p>12,50</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#
    );
    let p = zipped(d.path(), "cuentas.ods", &[("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("META-INF/manifest.xml", "<manifest:manifest xmlns:manifest=\"m\"/>"), ("content.xml", &content)]);
    assert_eq!(lines(&p), ["!1: Agua · 12,5"]);
}

#[test]
fn doc_de_los_de_antes() {
    let d = tempfile::tempdir().unwrap();
    let narrow: &[u8] = b"Hola se\xf1or\r\x13 HYPERLINK x \x14enlace\x15\r";
    let wide: Vec<u8> = "Fin € ya\r".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut word = vec![0u8; 0x800];
    word[0..2].copy_from_slice(&0xa5ecu16.to_le_bytes());
    // La tabla es «1Table».
    word[0x0a..0x0c].copy_from_slice(&0x0200u16.to_le_bytes());
    // El cuerpo son las dos primeras líneas; lo demás, como el pie.
    let body = narrow.len() as u32;
    word[0x4c..0x50].copy_from_slice(&body.to_le_bytes());
    let narrow_at = word.len() as u32;
    word.extend_from_slice(narrow);
    let wide_at = word.len() as u32;
    word.extend_from_slice(&wide);
    // Un formato que se salta y la tabla de trozos.
    let mut clx = vec![1u8, 2, 0, 9, 9, 2];
    let ends = [0u32, narrow.len() as u32, narrow.len() as u32 + wide.len() as u32 / 2];
    clx.extend((ends.len() as u32 * 4 + 2 * 8).to_le_bytes());
    ends.iter().for_each(|e| clx.extend(e.to_le_bytes()));
    for place in [(narrow_at * 2) | 0x4000_0000, wide_at] {
        clx.extend([0, 0]);
        clx.extend(place.to_le_bytes());
        clx.extend([0, 0]);
    }
    word[0x01a6..0x01aa].copy_from_slice(&(clx.len() as u32).to_le_bytes());
    let path = d.path().join("antiguo.doc");
    let mut file = cfb::create(&path).unwrap();
    file.create_stream("/WordDocument").unwrap().write_all(&word).unwrap();
    file.create_stream("/1Table").unwrap().write_all(&clx).unwrap();
    file.flush().unwrap();
    drop(file);
    assert_eq!(lines(&path), ["§1: Hola señor", "§2: enlace", "§0: Fin € ya"]);
}

#[test]
fn lo_que_no_se_puede_leer_no_rompe_nada() {
    let d = tempfile::tempdir().unwrap();
    for name in ["roto.pdf", "roto.docx", "roto.xlsx", "roto.xls", "roto.doc", "roto.odt", "roto.pptx", "roto.fodp", "roto.sxi"] {
        let p = d.path().join(name);
        std::fs::write(&p, b"esto no es lo que dice el nombre").unwrap();
        assert!(is_document(&p) && read(&p, &Cancel::default()).is_none(), "{name}");
    }
    assert!(!is_document(Path::new("notas.txt")) && !is_document(Path::new("grafo.dot")));
}

#[test]
fn lo_leido_se_guarda_y_se_puede_parar() {
    let d = tempfile::tempdir().unwrap();
    let p = pdf_of(d.path(), &["BT /F1 12 Tf 72 770 Td (uno) Tj ET"]);
    let cancel = Cancel::default();
    cancel.cancel();
    assert!(read(&p, &cancel).is_none());
    let first = read(&p, &Cancel::default()).unwrap();
    assert!(Arc::ptr_eq(&first, &read(&p, &Cancel::default()).unwrap()));
    // Si el archivo cambia, se vuelve a leer.
    pdf_of(d.path(), &["BT /F1 12 Tf 72 770 Td (dos o tres) Tj ET"]);
    assert_eq!(lines(&p), ["pág 1: dos o tres"]);
}

/// Con documentos hechos por Word, Excel, PowerPoint y Windows:
/// `LUNA_DOCS=<carpeta> cargo test -p luna-integrations de_verdad -- --ignored --nocapture`
#[test]
#[ignore = "lee los documentos de la carpeta LUNA_DOCS"]
fn documentos_de_verdad() {
    let dir = PathBuf::from(std::env::var_os("LUNA_DOCS").expect("falta LUNA_DOCS"));
    let mut bad = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| is_document(p)).collect();
    files.sort();
    for path in files {
        let start = std::time::Instant::now();
        let found = read(&path, &Cancel::default());
        println!("== {} ({:?})", path.file_name().unwrap().to_string_lossy(), start.elapsed());
        match found {
            Some(_) => lines(&path).iter().for_each(|l| println!("   {l}")),
            None => println!("   NO SE LEE"),
        }
        if !found_has(&path, "murciélago") {
            bad.push(path);
        }
    }
    assert!(bad.is_empty(), "sin «murciélago»: {bad:?}");
}

fn found_has(path: &Path, word: &str) -> bool {
    read(path, &Cancel::default()).is_some_and(|d| d.iter().any(|p| p.text.contains(word)))
}
