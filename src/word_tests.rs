use crate::{
    Document, View,
    cfb::fixture::{cfb, directory, set},
    cfb::{END, LOCKED},
    package,
    word::{Kind, Word},
};
use std::io::{Cursor, Write};
use windows::Win32::{Graphics::DirectWrite::*, UI::Input::KeyboardAndMouse::*};
use zip::{ZipWriter, write::SimpleFileOptions};

// An 8 x 8 red square.
pub(crate) const PNG:&[u8]=b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x08\x00\x00\x00\x08\x08\x02\x00\x00\x00\x4b\x6d\x29\xdc\x00\x00\x00\x12\x49\x44\x41\x54\x78\x9c\x63\xf8\xcf\xc0\x80\x15\x61\x17\x1d\xb4\x12\x00\x28\xff\x3f\xc1\x6e\xec\xdf\x61\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";
// Two-by-two RGB PNG, red above blue.
pub(crate) const TWO_COLOR:&[u8]=b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x02\x00\x00\x00\x02\x08\x02\x00\x00\x00\xfd\xd4\x9a\x73\x00\x00\x00\x11\x49\x44\x41\x54\x78\x9c\x63\xf8\xcf\xc0\xf0\x9f\x01\x04\x40\x0c\x00\x1b\xf2\x03\xfd\x4d\x3f\x3a\xff\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";
fn docx(body: &str) -> Vec<u8> {
    with_image(body, PNG)
}
fn with_image(body: &str, picture: &[u8]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut put = |path: &str, data: &[u8]| {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    };
    put("_rels/.rels",br#"<Relationships><Relationship Id="root" Type="x/officeDocument" Target="word/document.xml"/></Relationships>"#);
    put(
        "word/_rels/document.xml.rels",
        br#"<Relationships>
        <Relationship Id="s" Type="x/styles" Target="styles.xml"/>
        <Relationship Id="im" Type="x/image" Target="media/pic.png"/>
        <Relationship Id="out" Type="x/image" TargetMode="External" Target="media/pic.png"/>
        <Relationship Id="bad" Type="x/image" Target="media/broken.png"/>
        </Relationships>"#,
    );
    put("word/styles.xml",br#"<w:styles><w:style w:styleId="custom"><w:basedOn w:val="parent"/></w:style><w:style w:styleId="parent"><w:name w:val="heading 2"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:sz w:val="33"/></w:rPr></w:style><w:style w:styleId="hidden"><w:rPr><w:vanish/></w:rPr></w:style><w:style w:styleId="child"><w:basedOn w:val="hidden"/></w:style><w:style w:styleId="blue"><w:pPr><w:shd w:fill="EFEFEF"/></w:pPr><w:rPr><w:color w:val="0000FF"/></w:rPr></w:style></w:styles>"#);
    put("word/media/pic.png", picture);
    put("word/media/broken.png", &PNG[..20]);
    put(
        "word/document.xml",
        format!(r#"<w:document xmlns:w="x"><w:body>{body}</w:body></w:document>"#).as_bytes(),
    );
    zip.finish().unwrap().into_inner()
}
fn parse(data: Vec<u8>) -> Word {
    let Document::Word(mut doc) = package::parse(Cursor::new(data)).unwrap() else {
        panic!()
    };
    doc.prepare().unwrap();
    doc
}
#[test]
fn docx_styles_lists_tables_images_and_revisions() {
    let doc = parse(crate::tests::fixture(
        "table.docx",
        docx(
            r#"<w:p><w:pPr><w:pStyle w:val="custom"/></w:pPr><w:r><w:t>会議 &amp; </w:t></w:r><w:r><w:t>記録</w:t></w:r></w:p>
        <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>資料</w:t><w:br/><w:t>提出</w:t></w:r></w:p>
        <w:tbl><w:tr><w:tc><w:p><w:r><w:t>項目</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>金額</w:t></w:r></w:p><w:p><w:r><w:t>税込</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        <w:p><w:del><w:r><w:t>旧</w:t></w:r></w:del><w:ins><w:r><w:t>新</w:t></w:r></w:ins></w:p>
        <w:p><w:r><w:drawing><a:blip r:embed="im"/></w:drawing></w:r></w:p>
        <w:p><w:r><w:pict><v:imagedata r:id="im"/></w:pict></w:r></w:p>"#,
        ),
    ));
    assert!(!doc.omitted);
    assert_eq!(doc.rows.len(), 6);
    assert!(matches!(doc.rows[0].kind, Kind::Heading(2)));
    assert_eq!(doc.rows[0].cells, ["会議 & 記録"]);
    assert_eq!(doc.rows[1].cells, ["　• 資料\n提出"]);
    assert_eq!(doc.rows[2].cells, ["項目", "金額\n税込"]);
    assert_eq!(doc.rows[3].cells, ["新"]);
    assert!(doc.rows[1].height > doc.rows[3].height);
    assert_eq!(doc.pictures.len(), 1);
    assert_eq!(&doc.pictures[0].pixels[..4], &[0, 0, 255, 255]);
    assert!(matches!(doc.rows[5].kind, Kind::Image(0)));
}
#[test]
fn docx_bad_and_external_images_are_not_loaded() {
    let doc = parse(docx(
        r#"<w:p><w:drawing><a:blip r:embed="out"/></w:drawing><w:drawing><a:blip r:embed="bad"/></w:drawing></w:p><w:p><w:r><w:t>本文</w:t></w:r></w:p>"#,
    ));
    assert!(doc.omitted && doc.pictures.is_empty());
    assert_eq!(doc.rows[2].cells, ["本文"]);
    for body in [
        "<w:p>",
        "<!DOCTYPE test>",
        "<w:p><w:t>&unknown;</w:t></w:p>",
    ] {
        assert!(package::parse(Cursor::new(docx(body))).is_err());
    }
}
#[test]
fn word_selection_search_zoom_and_copy() {
    let mut doc = parse(docx(
        "<p><t>ABC</t></p><p><t>本文</t></p><tbl><tr><tc><p><t>abc</t></p></tc><tc><p><t>3</t></p></tc></tr></tbl>",
    ));
    let mut v = View {
        width: 600.,
        height: 65.,
        zoom: 1.,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    doc.find(&mut v, "abc", false);
    assert_eq!(doc.selection, Some((0, 0)));
    doc.find(&mut v, "ABC", false);
    assert!(v.y.offset > 0.);
    assert_eq!(String::from_utf16(&doc.copy().unwrap()).unwrap(), "abc\t3");
    doc.find(&mut v, "abc", true);
    assert_eq!(v.y.offset, 0.);
    let height = v.y.total();
    v.zoom(0.5);
    doc.rescale(&mut v);
    assert_eq!(v.y.total(), height * 1.5);
    doc.key(&mut v, VK_A, true);
    assert_eq!(
        String::from_utf16(&doc.copy().unwrap()).unwrap(),
        "ABC\r\n本文\r\nabc\t3"
    );
    doc.key(&mut v, VK_ESCAPE, false);
    assert!(doc.copy().is_err());
    doc.mouse(&mut v, 80., 8., true);
    doc.mouse(&mut v, 80., 60., false);
    assert_eq!(doc.selection, Some((0, 1)));
}

fn legacy(text: &str, which: usize) -> Vec<u8> {
    let mut data = vec![0; 4096];
    set(&mut data, 0, 0xc1a5ec);
    set(&mut data, 10, which << 9);
    set(&mut data, 32, 14);
    set(&mut data, 62, 22);
    set(&mut data, 152, 93);
    let units: Vec<_> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let count = 3 + units.len() / 2;
    set(&mut data, 76, count);
    data[1200..1203].copy_from_slice(b"A\x96B");
    data[1024..1024 + units.len()].copy_from_slice(&units);
    let mut table = vec![0; 4096];
    set(&mut data, 418, 80);
    set(&mut data, 422, 37);
    table[80..85].copy_from_slice(&[1, 1, 0, 0, 2]);
    set(&mut table, 85, 28);
    set(&mut table, 93, 3);
    set(&mut table, 97, count);
    set(&mut table, 103, 0x40000000 + 2400);
    set(&mut table, 111, 1024);
    let mut file = cfb(&data, false, 512, "WordDocument");
    set(&mut file, 1024 + 128 + 72, 2);
    directory(
        &mut file[1024 + 256..],
        if which == 0 { "0Table" } else { "1Table" },
        2,
        10,
        4096,
    );
    for id in 10..18 {
        set(&mut file, 512 + id * 4, if id == 17 { END } else { id + 1 })
    }
    file.extend(table);
    file
}
#[test]
fn doc_reads_both_table_streams_and_skips_field_instructions() {
    for which in [0, 1] {
        let doc = parse(legacy(
            " 見積書\r\u{13}HYPERLINK test\u{14}表示名\u{15}\r品名\u{7}数量\u{7}\u{7}",
            which,
        ));
        assert_eq!(doc.rows[0].cells, ["A–B 見積書"]);
        assert_eq!(doc.rows[1].cells, ["表示名"]);
        assert_eq!(doc.rows[2].cells, ["品名", "数量"]);
    }
}
#[test]
fn doc_rejects_encryption_truncation_and_bad_offsets() {
    let mut file = legacy("日本語\r", 0);
    let base = 1536;
    set(&mut file, base + 10, 0x100);
    assert_eq!(package::parse(Cursor::new(&file)).err().unwrap(), LOCKED);
    set(&mut file, base + 10, 0);
    for pos in [
        base + 76,
        base + 418,
        base + 422,
        base + 4096 + 85,
        base + 4096 + 111,
    ] {
        let mut bad = file.clone();
        set(&mut bad, pos, 0xffff_ffff);
        assert!(package::parse(Cursor::new(&bad)).is_err())
    }
    file.pop();
    assert!(package::parse(Cursor::new(&file)).is_err());
}

#[test]
fn offscreen_word_page() {
    let doc = std::thread::spawn(||parse(docx(
        r#"<p><pPr><pStyle val="Heading1"/></pPr><r><t>第3回　まちの読書会</t></r></p>
    <p><r><t>12月の読書会では、それぞれがおすすめの一冊を持ち寄ります。初めて参加する方は、当日受付でお名前をお知らせください。</t></r></p>
    <p><pPr><pStyle val="Heading2"/></pPr><r><t>当日の予定</t></r></p>
    <tbl><tr><tc><p><t>13時30分</t></p></tc><tc><p><t>受付開始</t></p></tc></tr>
    <tr><tc><p><t>14時00分</t></p></tc><tc><p><t>本の紹介と感想の交換</t></p></tc></tr></tbl>
    <p><pPr><numPr><numId val="1"/></numPr></pPr><t>飲み物はご持参ください。</t></p>
    <p><drawing><blip embed="im"/></drawing></p>"#,
    ))).join().unwrap();
    let mut v = View {
        width: 800.,
        height: 360.,
        zoom: 1.,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    let pixels = crate::render::offscreen(&doc, &v).unwrap();
    assert!(pixels.chunks_exact(4).any(|p| p == [0, 0, 255, 255]));
    assert!(
        pixels
            .chunks_exact(4)
            .filter(|p| p[0] < 200 && p[1] < 150 && p[2] < 150)
            .count()
            > 500
    );
}

fn add_test_picture(file: &mut Vec<u8>) {
    set(file, 1024 + 256 + 72, 3);
    directory(&mut file[1024 + 384..], "Data", 2, 18, 4096);
    for id in 18..26 {
        set(file, 512 + id * 4, if id == 25 { END } else { id + 1 })
    }
    let mut pic = vec![0; 4096];
    set(&mut pic, 0, 101 + PNG.len());
    set(&mut pic, 4, 68 + (0x64 << 16));
    set(&mut pic, 28, 1800 + (900 << 16));
    set(&mut pic, 32, 500 + (1000 << 16));
    set(&mut pic, 68, 0xf004000f);
    set(&mut pic, 76, 0xf01e6e00);
    set(&mut pic, 80, 17 + PNG.len());
    pic[101..101 + PNG.len()].copy_from_slice(PNG);
    file.extend(pic);
}
#[test]
fn doc_formatting_runs_and_inline_picture() {
    let mut file = legacy("\r項目\r\u{1}\r", 1);
    let base = 1536;
    let table = base + 4096;
    for (index, pos, page) in [(12, 200, 4), (13, 220, 5)] {
        set(&mut file, base + 154 + 8 * index, pos);
        set(&mut file, base + 158 + 8 * index, 12);
        set(&mut file, table + pos, 1024);
        set(&mut file, table + pos + 4, 1036);
        set(&mut file, table + pos + 8, page);
    }
    let pap = base + 5 * 512;
    set(&mut file, pap, 1024);
    set(&mut file, pap + 4, 1026);
    set(&mut file, pap + 8, 1032);
    file[pap + 511] = 2;
    file[pap + 12] = 100;
    file[pap + 25] = 110;
    file[pap + 200..pap + 204].copy_from_slice(&[0, 1, 1, 0]);
    file[pap + 220..pap + 228].copy_from_slice(&[0, 3, 0, 0, 0x0b, 0x46, 1, 0]);
    let chp = base + 4 * 512;
    set(&mut file, chp, 1032);
    set(&mut file, chp + 4, 1034);
    file[chp + 511] = 1;
    file[chp + 8] = 100;
    file[chp + 200..chp + 207].copy_from_slice(&[6, 3, 0x6a, 0, 0, 0, 0]);
    add_test_picture(&mut file);
    let doc = parse(file);
    assert!(matches!(doc.rows[0].kind, Kind::Heading(1)));
    assert_eq!(doc.rows[1].cells, ["• 項目"]);
    assert!(matches!(doc.rows[2].kind, Kind::Image(0)));
    assert_eq!(doc.pictures[0].size(), (8., 8.));
    assert_eq!(doc.rows[2].formats[0].image, Some((60., 60.)));
}

#[test]
fn long_paragraph_and_wide_table_reveal_matches() {
    let mut doc = parse(docx(&format!(
        "<p/><p><t>{}末尾</t></p><tbl><tr>{}<tc><p><t>最終列</t></p></tc></tr></tbl>",
        "本文".repeat(500),
        "<tc><p/></tc>".repeat(15)
    )));
    let mut v = View {
        width: 400.,
        height: 180.,
        zoom: 1.,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    doc.find(&mut v, "末尾", false);
    assert!(v.y.offset > v.y.page);
    doc.find(&mut v, "最終列", false);
    assert!(v.x.offset > 500.);
    doc.key(&mut v, VK_A, true);
    assert!(
        String::from_utf16(&doc.copy().unwrap())
            .unwrap()
            .starts_with("\r\n本文")
    );
}
#[test]
fn word_limits_and_switch_back_to_excel() {
    assert!(
        package::parse(Cursor::new(docx(&format!(
            "<p><t>{}</t></p>",
            "a".repeat(65537)
        ))))
        .is_err()
    );
    assert!(
        package::parse(Cursor::new(docx(&format!(
            "<tbl><tr>{}</tr></tbl>",
            "<tc/>".repeat(129)
        ))))
        .is_err()
    );
    let mut v = View {
        width: 640.,
        height: 300.,
        zoom: 1.5,
        ..Default::default()
    };
    let mut doc = Document::Word(parse(docx("<p><t>一</t></p><p><t>二</t></p>")));
    doc.start(&mut v);
    doc.mouse(&mut v, 100., 8., true);
    assert!(v.drag);
    assert!(v.x.extent > 0.);
    let sheet = crate::xlsx::Sheet {
        size: (1, 1),
        width: 10.,
        height: 15.,
        ..Default::default()
    };
    let mut excel = Document::Excel(vec![sheet].into());
    excel.start(&mut v);
    assert!(!v.drag);
    assert_eq!(v.x.extent, 0.);
    assert_eq!(v.y.edges[1], 30.);
    doc.start(&mut v);
    assert!(v.x.edges.is_empty());
    assert_eq!(v.y.edges.len(), 3);
}

#[test]
fn docx_inherits_alignment_and_keeps_utf16_run_boundaries() {
    let doc = parse(docx(
        r#"<p><pPr><pStyle val="custom"/><ind left="300"/><spacing before="180" after="90"/></pPr>
    <r><t>📝A</t></r><r><rPr><b val="0"/><i/><sz val="18"/><u val="single"/></rPr><t>日&amp;本</t></r><r><t>語</t></r></p>"#,
    ));
    let row = &doc.rows[0];
    let layout = row.layouts[0].as_ref().unwrap();
    assert_eq!(row.formats[0].left(), 25.);
    assert_eq!(row.formats[0].top(), 12.);
    assert_eq!(row.cells[0], "📝A日&本語");
    unsafe {
        assert_eq!(layout.GetTextAlignment(), DWRITE_TEXT_ALIGNMENT_CENTER);
        for (pos, expected, bold) in [
            (2, 22., true),
            (3, 12., false),
            (5, 12., false),
            (6, 22., true),
        ] {
            let mut size = 0.;
            let mut weight = DWRITE_FONT_WEIGHT_NORMAL;
            let mut underline = windows::core::BOOL::default();
            layout.GetFontSize(pos, &mut size, None).unwrap();
            layout.GetFontWeight(pos, &mut weight, None).unwrap();
            layout.GetUnderline(pos, &mut underline, None).unwrap();
            assert_eq!(size, expected);
            assert_eq!(weight == DWRITE_FONT_WEIGHT_BOLD, bold);
            assert_ne!(underline.as_bool(), bold);
        }
    }
}
#[test]
fn docx_grid_spans_and_reused_picture_sizes() {
    let doc = parse(docx(
        r#"<tbl><tblGrid><gridCol w="1500"/><gridCol w="3000"/><gridCol w="1500"/></tblGrid>
    <tr><tc><tcPr><gridSpan val="2"/><shd fill="EACAEA"/></tcPr><p><t>表</t></p></tc><tc><p><t>右</t></p></tc></tr>
    <tr><tc/><tc/><tc/></tr></tbl>
    <p><pPr><jc val="right"/></pPr><drawing><extent cx="952500" cy="476250"/><blip embed="im"/></drawing></p>
    <p><drawing><extent cx="1905000" cy="952500"/><blip embed="im"/></drawing></p>"#,
    ));
    let first = &doc.rows[0].formats;
    let next = &doc.rows[1].formats;
    assert_eq!(first[0].fill, Some(0xeacaea));
    assert_eq!(first[0].width, 3. * first[1].width);
    assert_eq!(first[1].x, next[2].x);
    assert_eq!(doc.pictures.len(), 1);
    assert_eq!(doc.rows[2].formats[0].image, Some((100., 50.)));
    assert_eq!(doc.rows[2].formats[0].x, doc.rows[2].width - 100.);
    assert_eq!(doc.rows[3].formats[0].image, Some((200., 100.)));
}
#[test]
fn page_boundaries_search_and_copy() {
    let mut doc = parse(docx(
        r#"<p><r><rPr><b/></rPr><t>前半</t><br type="page"/><t>後半</t></r></p>
    <p><pPr><pageBreakBefore/></pPr><r><t>最後</t></r></p>
    <sectPr><pgSz w="12000" h="15000"/><pgMar left="1500" right="1200" top="750" bottom="750"/></sectPr>"#,
    ));
    assert_eq!(doc.rows[0].width, 620.);
    assert_eq!(doc.rows[0].top, 50.);
    assert_eq!(doc.rows[1].top, 1066.);
    assert_eq!(doc.rows[2].top, 2082.);
    let mut v = View {
        width: 800.,
        height: 480.,
        zoom: 1.5,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    doc.mouse(&mut v, 80., 300., true);
    assert!(doc.selection.is_none());
    doc.find(&mut v, "後半", false);
    assert_eq!(doc.selection, Some((1, 1)));
    assert_eq!(v.y.offset, 1066. * 1.5);
    doc.key(&mut v, VK_A, true);
    assert_eq!(
        String::from_utf16(&doc.copy().unwrap()).unwrap(),
        "前半\r\n後半\r\n最後"
    );
}
#[test]
fn doc_page_and_character_properties() {
    let mut file = legacy("明細\r", 0);
    let base = 1536;
    let table = base + 4096;
    set(&mut file, base + 202, 300);
    set(&mut file, base + 206, 20);
    set(&mut file, table + 304, 6);
    set(&mut file, table + 310, 1800);
    let section = [
        0xb01fu16, 12000, 0xb020, 15000, 0xb021, 1500, 0xb022, 1500, 0x9023, 750, 0x9024, 750,
    ];
    let bytes: Vec<_> = section.into_iter().flat_map(u16::to_le_bytes).collect();
    set(&mut file, base + 1800, bytes.len());
    file[base + 1802..base + 1802 + bytes.len()].copy_from_slice(&bytes);
    for (idx, offset, page) in [(12, 200, 4), (13, 220, 5)] {
        set(&mut file, base + 154 + idx * 8, offset);
        set(&mut file, base + 158 + idx * 8, 12);
        set(&mut file, table + offset, 1024);
        set(&mut file, table + offset + 4, 1030);
        set(&mut file, table + offset + 8, page);
        let pos = base + page * 512;
        set(&mut file, pos, 1024);
        set(&mut file, pos + 4, 1030);
        file[pos + 8] = 100;
        file[pos + 511] = 1;
    }
    let chp = base + 4 * 512 + 200;
    file[chp..chp + 8].copy_from_slice(&[7, 0x35, 8, 1, 0x43, 0x4a, 30, 0]);
    let pap = base + 5 * 512 + 200;
    file[pap..pap + 6].copy_from_slice(&[3, 0, 0, 0x61, 0x24, 2]);
    let doc = parse(file);
    assert_eq!(doc.rows[0].width, 600.);
    assert_eq!(doc.rows[0].top, 50.);
    let layout = doc.rows[0].layouts[0].as_ref().unwrap();
    unsafe {
        let mut weight = DWRITE_FONT_WEIGHT_NORMAL;
        let mut size = 0.;
        layout.GetFontWeight(3, &mut weight, None).unwrap();
        layout.GetFontSize(3, &mut size, None).unwrap();
        assert_eq!(size, 20.);
        assert_eq!(weight, DWRITE_FONT_WEIGHT_BOLD);
        assert_eq!(layout.GetTextAlignment(), DWRITE_TEXT_ALIGNMENT_TRAILING);
    }
}

#[test]
fn text_color_and_font_survive_redrawing() {
    let doc = parse(docx(
        r#"<p><r><rPr><rFonts ascii="Arial"/><color val="FF0000"/><sz val="44"/></rPr><t>ABC</t></r><r><t> next</t></r></p>"#,
    ));
    let mut v = View {
        width: 800.,
        height: 120.,
        zoom: 1.,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    let mut name = [0; 32];
    unsafe {
        doc.rows[0].layouts[0]
            .as_ref()
            .unwrap()
            .GetFontFamilyName(0, &mut name, None)
            .unwrap();
    }
    assert_eq!(&name[..6], crate::wide_null("Arial"));
    for _ in 0..2 {
        let pixels = crate::render::offscreen(&doc, &v).unwrap();
        assert!(
            pixels
                .chunks_exact(4)
                .filter(|p| p[2] > 220 && p[1] < 80 && p[0] < 80)
                .count()
                > 25
        );
    }
}
#[test]
fn automatic_page_break_repeats_margins_and_preserves_all_text() {
    let mut doc = parse(docx(&format!(
        r#"{}<sectPr><pgSz w="9000" h="3600"/><pgMar top="450" bottom="450"/></sectPr>"#,
        "<p><t>文章</t></p>".repeat(18)
    )));
    assert!(doc.breaks.len() >= 2);
    for cut in &doc.breaks {
        assert!(
            doc.rows
                .iter()
                .any(|r| r.top == cut + crate::word::GAP + 30.)
        );
        assert!(
            doc.rows
                .iter()
                .all(|r| r.top >= cut + crate::word::GAP || r.top + r.height <= cut - 30.)
        );
    }
    doc.selection = Some((0, 17));
    assert_eq!(
        String::from_utf16(&doc.copy().unwrap())
            .unwrap()
            .lines()
            .count(),
        18
    );
}

#[test]
fn page_splits_are_lines_with_one_searchable_paragraph() {
    let text = format!("{}末尾です", "小さな本棚を見つけた。📚".repeat(84));
    let mut doc = parse(docx(&format!(
        r#"<p><r><t>{text}</t></r></p>
    <sectPr><pgSz w="5400" h="3600"/><pgMar top="450" bottom="450"/></sectPr>"#
    )));
    assert!(doc.breaks.len() >= 3);
    assert_eq!(doc.rows.len(), 1);
    assert_eq!(doc.rows[0].layouts.len(), 1);
    assert_eq!(doc.pieces.len(), doc.breaks.len() + 1);
    let mut cursor = 0;
    let units: Vec<_> = text.encode_utf16().collect();
    for (n, p) in doc.pieces.iter().enumerate() {
        assert_eq!(p.start, cursor);
        assert!(p.end > p.start);
        assert!(String::from_utf16(&units[p.start as usize..p.end as usize]).is_ok());
        assert!((p.y - (n as f64 * (240. + crate::word::GAP) + 30.)).abs() < 0.01);
        assert!(p.height <= 185.);
        cursor = p.end;
    }
    assert_eq!(cursor as usize, units.len());
    let mut v = View {
        width: 420.,
        height: 175.,
        zoom: 1.,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    doc.find(&mut v, "末尾", false);
    assert!(v.y.offset > *doc.breaks.last().unwrap());
    assert_eq!(doc.copy().unwrap(), units);
    assert_eq!(doc.visible(&v).last().unwrap().end, cursor);
}
#[test]
fn columns_share_y_and_keep_reading_order() {
    let mut doc = parse(docx(
        r#"<p><r><t>左段</t><br type="column"/><t>中段</t><br type="column"/><t>右段</t></r></p>
    <p><pPr><pageBreakBefore/></pPr><t>次頁</t></p>
    <sectPr><pgSz w="10800" h="5400"/><pgMar left="450" right="450" top="300" bottom="300"/><cols num="3" space="450"/></sectPr>"#,
    ));
    assert_eq!(doc.breaks, [360.]);
    for (i, p) in doc.pieces[..3].iter().enumerate() {
        assert_eq!((p.x, p.y, p.width), (30. + 230. * i as f64, 20., 200.));
    }
    assert_eq!(doc.pieces[3].x, 30.);
    let mut v = View {
        width: 960.,
        height: 300.,
        zoom: 1.25,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    doc.mouse(&mut v, 370., 34., true);
    assert_eq!(doc.selection, Some((1, 1)));
    doc.mouse(&mut v, 660., 34., false);
    assert_eq!(
        String::from_utf16(&doc.copy().unwrap()).unwrap(),
        "中段\r\n右段"
    );
}
#[test]
fn short_article_balances_after_full_width_title() {
    let text = "段ごとの文章。".repeat(15);
    let doc = parse(docx(&format!(
        r#"<p><pPr><sectPr><pgSz w="9900" h="9900"/></sectPr></pPr><t>今月のお知らせ</t></p>
        <p><r><t>{text}</t></r></p><sectPr><type val="continuous"/><pgSz w="9900" h="9900"/><cols><col space="540"/><col/></cols></sectPr>"#
    )));
    assert!(doc.breaks.is_empty());
    assert_eq!(doc.pieces.len(), 3);
    let (title, a, b) = (&doc.pieces[0], &doc.pieces[1], &doc.pieces[2]);
    assert!(a.y >= title.y + title.height);
    assert_eq!(a.y, b.y);
    assert_eq!(a.x + a.width + 36., b.x);
    assert!((a.height - b.height).abs() < 32.);
    assert_eq!(
        (a.start, a.end, b.end),
        (0, b.start, text.encode_utf16().count() as u32)
    );
}
#[test]
fn docx_strict_and_transitional_directions_match_for_sections_and_table_cells() {
    let down = DWRITE_READING_DIRECTION_TOP_TO_BOTTOM;
    let across = DWRITE_READING_DIRECTION_LEFT_TO_RIGHT;
    let up = DWRITE_READING_DIRECTION_BOTTOM_TO_TOP;
    for (modes, read, flow) in [
        (["tbRl", "rl"], down, DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT),
        (["tbRlV", "rlV"], down, DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT),
        (["lrTb", "tb"], across, DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM),
        (
            ["lrTbV", "tbV"],
            across,
            DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM,
        ),
        (["btLr", "lr"], up, DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT),
        (["tbLrV", "lrV"], down, DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT),
    ] {
        for mode in modes {
            let doc = parse(docx(&format!(
                r#"<p><t>本文</t></p>
                <tbl><tr><tc><tcPr><w:textDirection w:val="{mode}"/></tcPr><p><t>項目</t></p></tc>
                  <tc><p><t>次の欄</t></p></tc></tr></tbl>
                <sectPr><w:textDirection w:val="{mode}"/></sectPr>"#
            )));
            let paragraph = doc.rows[0].layouts[0].as_ref().unwrap();
            let cell = doc.rows[1].layouts[0].as_ref().unwrap();
            let next = doc.rows[1].layouts[1].as_ref().unwrap();
            unsafe {
                let section = if flow == DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT {
                    down
                } else {
                    across
                };
                assert_eq!(paragraph.GetReadingDirection(), section, "section {mode}");
                assert_eq!(cell.GetReadingDirection(), read, "cell {mode}");
                assert_eq!(cell.GetFlowDirection(), flow, "cell {mode}");
                assert_eq!(next.GetReadingDirection(), across, "next cell after {mode}");
            }
        }
    }
}

#[test]
fn vertical_text_runs_down_then_left_and_breaks_at_page_margin() {
    let s = "「窓際の本棚」には、絵本と小説。".repeat(40);
    let doc = parse(docx(&format!(
        r#"<p><t>縦書き</t></p><p><t>{s}</t></p>
    <sectPr><pgSz w="4500" h="4500"/><pgMar left="450" right="450" top="450" bottom="450"/><textDirection val="tbRl"/></sectPr>"#
    )));
    let layout = doc.rows[1].layouts[0].as_ref().unwrap();
    unsafe {
        assert_eq!(
            layout.GetReadingDirection(),
            DWRITE_READING_DIRECTION_TOP_TO_BOTTOM
        );
        assert_eq!(
            layout.GetFlowDirection(),
            DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT
        );
    }
    let a = &doc.pieces[0];
    let b = &doc.pieces[1];
    assert!(a.x > b.x && b.y == a.y && b.height == 240.);
    assert!(doc.breaks.len() >= 2);
    assert!(
        doc.pieces
            .iter()
            .all(|p| p.x >= 25. && p.x + p.width <= 270.01)
    );
    assert_eq!(
        doc.pieces.last().unwrap().end,
        s.encode_utf16().count() as u32
    );
}
#[test]
fn square_and_top_bottom_anchors_restore_full_width() {
    for (align, wrap) in [
        ("right", "wrapSquare"),
        ("left", "wrapSquare"),
        ("right", "wrapTopAndBottom"),
    ] {
        let text = "庭の木陰に椅子を並べ、好きな本を読んだ。".repeat(12);
        let doc = parse(docx(&format!(
            r#"<p><r><drawing><anchor distL="95250" distR="95250" distB="95250">
        <positionH relativeFrom="column"><align>{align}</align></positionH><extent cx="1143000" cy="952500"/>
        <{wrap} wrapText="bothSides"/><blip embed="im"/></anchor></drawing><t>絵本の時間</t></r></p>
        <p><r><rPr><color val="B91122"/></rPr><t>{text}</t></r></p>
        <sectPr><pgSz w="7200" h="13500"/><pgMar left="600" right="600"/></sectPr>"#
        )));
        let pic = &doc.pieces[0];
        assert_eq!((pic.width, pic.height), (120., 100.));
        assert_eq!(pic.x, if align == "right" { 320. } else { 40. });
        let a = &doc.pieces[1];
        if wrap == "wrapSquare" {
            assert_eq!((a.y, a.width), (pic.y, 270.));
            assert!(a.x + a.width <= pic.x - 10. || a.x >= pic.x + pic.width + 10.);
            let b = &doc.pieces[2];
            let c = &doc.pieces[3];
            assert_eq!(b.width, a.width);
            assert_eq!(b.end, c.base);
            assert_eq!(c.end, text.encode_utf16().count() as u32);
            assert!(c.y >= 110. && c.width == 400.);
        } else {
            assert!(a.y >= 110. && a.width == 400.)
        }
    }
}

fn legacy_section(text: &str, props: &[u16]) -> Vec<u8> {
    let mut f = legacy(text, 0);
    let base = 1536;
    let table = base + 4096;
    set(&mut f, base + 202, 300);
    set(&mut f, base + 206, 20);
    set(&mut f, table + 304, 3 + text.encode_utf16().count());
    set(&mut f, table + 310, 1800);
    let bytes: Vec<_> = props.iter().flat_map(|v| v.to_le_bytes()).collect();
    set(&mut f, base + 1800, bytes.len());
    f[base + 1802..base + 1802 + bytes.len()].copy_from_slice(&bytes);
    f
}
#[test]
fn doc_columns_vertical_and_section_breaks() {
    let mut f = legacy_section(
        "上段\u{e}下段\u{c}横書き\r",
        &[0x500b, 1, 0x900c, 450, 0x5033, 1, 0xb020, 9450],
    );
    let base = 1536;
    let table = base + 4096;
    set(&mut f, base + 206, 36);
    set(&mut f, table + 304, 9);
    set(&mut f, table + 308, 13);
    set(&mut f, table + 314, 1800);
    set(&mut f, table + 326, 0xffffffff);
    let doc = parse(f);
    assert_eq!(doc.breaks.len(), 1);
    assert_eq!(doc.pieces.len(), 3);
    let (a, b, c) = (&doc.pieces[0], &doc.pieces[1], &doc.pieces[2]);
    assert_eq!(a.height, 300.);
    assert_eq!(b.y, a.y + 330.);
    assert!(a.x > 600. && b.x > 600.);
    assert_eq!(c.y, 630. + crate::word::GAP);
    assert_eq!(doc.rows[2].cells, ["横書き"]);
}
#[test]
fn doc_floating_image_joins_anchor_to_embedded_picture() {
    fn record(tag: u16, instance: u16, body: &[u8]) -> Vec<u8> {
        [
            &instance.to_le_bytes()[..],
            &tag.to_le_bytes(),
            &(body.len() as u32).to_le_bytes(),
            body,
        ]
        .concat()
    }
    let mut file = legacy("\u{8}画像の右に本文\r", 1);
    let base = 1536;
    let table = base + 4096;
    set(&mut file, base + 474, 200);
    set(&mut file, base + 478, 34);
    set(&mut file, table + 200, 3);
    set(&mut file, table + 204, 4);
    set(&mut file, table + 208, 1025);
    set(&mut file, table + 220, 1800);
    set(&mut file, table + 224, 1200);
    set(&mut file, table + 228, 2 << 5 | 2 << 9);
    let mut fbse = [0; 36];
    set(&mut fbse, 28, 2048);
    let group = record(0xf000, 15, &record(0xf001, 31, &record(0xf007, 98, &fbse)));
    let shape = record(
        0xf004,
        15,
        &[
            record(0xf00a, 2, &[1, 4, 0, 0, 0, 0, 0, 0]),
            record(0xf00b, 35, &[0, 1, 0, 128, 0, 0, 4, 0x41, 1, 0, 0, 0]),
        ]
        .concat(),
    );
    let art = [
        group,
        vec![0],
        record(0xf002, 15, &record(0xf003, 15, &shape)),
    ]
    .concat();
    set(&mut file, base + 554, 400);
    set(&mut file, base + 558, art.len());
    file[table + 400..table + 400 + art.len()].copy_from_slice(&art);
    let pic = record(0xf01e, 0x6e00, &[&[0; 17][..], TWO_COLOR].concat());
    file[base + 2048..base + 2048 + pic.len()].copy_from_slice(&pic);
    let doc = parse(file.clone());
    assert_eq!(doc.pictures.len(), 1);
    assert_eq!(doc.pieces.len(), 2);
    let (p, t) = (&doc.pieces[0], &doc.pieces[1]);
    assert_eq!((p.width, p.height), (120., 80.));
    assert_eq!(doc.rows[0].formats[0].crop, [0., 0.5, 0., 0.]);
    assert_eq!(doc.pictures.expected, 1);
    assert!(t.x > p.x + p.width && t.y == p.y);
    set(&mut file, base + 2048 + 4, 0xffffffff);
    let invalid = parse(file);
    assert!(invalid.pictures.is_empty() && invalid.omitted);
    assert!(invalid.rows[0].cells[0].contains("画像の右に本文"));
}

#[test]
fn three_columns_flow_across_pages_without_repeating_ink_in_margins() {
    let text = "本棚の前で。".repeat(168);
    let doc = parse(docx(&format!(
        r#"<p><r><rPr><color val="AB1327"/></rPr><t>{text}</t></r></p>
    <sectPr><pgSz w="9000" h="3900"/><pgMar left="450" right="450" top="450" bottom="450"/><cols num="3" space="450"/></sectPr>"#
    )));
    assert!(doc.breaks.len() >= 2);
    assert_eq!(doc.rows[0].layouts.len(), 1);
    assert_eq!(doc.pieces[0].start, 0);
    assert_eq!(
        doc.pieces.last().unwrap().end,
        text.encode_utf16().count() as u32
    );
    for pair in doc.pieces.windows(2) {
        assert_eq!(pair[0].end, pair[1].start);
    }
    let mut v = View {
        width: 600.,
        height: 576.,
        zoom: 1.,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    let pixels = crate::render::offscreen(&doc, &v).unwrap();
    let mut ink = [[0; 3]; 2];
    for (i, p) in pixels.chunks_exact(4).take(600 * 552).enumerate() {
        if p[2] > 140 && p[1] < 90 && p[0] < 90 {
            let (x, y) = (i % 600, i / 600);
            assert!((30..230).contains(&(y % 276)));
            assert!(x >= 30 && (x - 30) % 190 < 160 && x < 570);
            ink[y / 276][(x - 30) / 190] += 1;
        }
    }
    assert!(ink.into_iter().flatten().all(|n| n > 100));
}
#[test]
fn cell_direction_is_local_and_float_offsets_use_page_coordinates() {
    let doc = parse(docx(
        r#"<tbl><tr>
    <tc><tcPr><textDirection val="tbRl"/></tcPr><p><t>図書室</t></p></tc>
    <tc><p><t>横書き</t></p></tc></tr></tbl>
    <p><r><drawing><anchor><positionH relativeFrom="page"><posOffset>2857500</posOffset></positionH>
    <positionV relativeFrom="paragraph"><posOffset>95250</posOffset></positionV>
    <extent cx="952500" cy="762000"/><wrapSquare wrapText="left" distL="76200"/><blip embed="im"/></anchor></drawing>
    <t>画像の左側</t></r></p><sectPr><pgSz w="9000" h="10500"/><pgMar left="900" right="900"/></sectPr>"#,
    ));
    let row = &doc.rows[0];
    unsafe {
        assert_eq!(
            row.layouts[0].as_ref().unwrap().GetReadingDirection(),
            DWRITE_READING_DIRECTION_TOP_TO_BOTTOM
        );
        assert_eq!(
            row.layouts[1].as_ref().unwrap().GetReadingDirection(),
            DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
        );
    }
    assert_eq!(doc.pieces[1].x, 300.);
    assert_eq!(doc.pieces[2].x + doc.pieces[2].width, 292.);
}

#[test]
fn vertical_columns_keep_ink_in_every_balanced_piece() {
    for count in [2, 3] {
        let text = "縦書きの図書室へようこそ。".repeat(6);
        let doc = parse(crate::tests::fixture(
            &format!("vertical{count}.docx"),
            docx(&format!(
                r#"<p><r><rPr><color val="AB1327"/></rPr><t>{text}</t></r></p>
        <sectPr><pgSz w="9000" h="6000"/><pgMar left="450" right="450" top="450" bottom="450"/><cols num="{count}" space="300"/><textDirection val="tbRl"/></sectPr>"#
            )),
        ));
        let mut v = View {
            width: 600.,
            height: 460.,
            zoom: 1.,
            ..Default::default()
        };
        doc.resize(&mut v);
        doc.rescale(&mut v);
        let px = crate::render::offscreen(&doc, &v).unwrap();
        assert_eq!(doc.pieces.len(), count);
        for p in &doc.pieces {
            let ink = px
                .chunks_exact(600 * 4)
                .skip(p.y as usize)
                .take(p.height as usize)
                .flat_map(|row| {
                    row.chunks_exact(4)
                        .skip((p.x + doc.origin(&v)) as usize)
                        .take(p.width as usize)
                })
                .filter(|p| p[2] > 140 && p[1] < 90 && p[0] < 90)
                .count();
            assert!(
                ink > 100,
                "{count} columns: missing text in {}..{}",
                p.start,
                p.end
            );
        }
    }
}
fn table_with_two_paragraphs() -> Vec<u8> {
    let mut file = legacy("\r住所\u{7}東京\r品川\u{7}\u{7}", 0);
    let base = 1536;
    let table = base + 4096;
    let page = base + 5 * 512;
    set(&mut file, base + 154 + 13 * 8, 220);
    set(&mut file, base + 158 + 13 * 8, 12);
    set(&mut file, table + 220, 1026);
    set(&mut file, table + 224, 1046);
    set(&mut file, table + 228, 5);
    set(&mut file, page, 1026);
    set(&mut file, page + 4, 1044);
    set(&mut file, page + 8, 1046);
    file[page + 12] = 100;
    file[page + 25] = 106;
    file[page + 511] = 2;
    file[page + 212..page + 220].copy_from_slice(&[4, 0, 0, 0x17, 0x24, 1, 0, 0]);
    file[page + 200..page + 206].copy_from_slice(&[3, 0, 0, 0x16, 0x24, 1]);
    file
}
#[test]
fn doc_table_keeps_paragraphs_inside_their_cell() {
    let file = table_with_two_paragraphs();
    let mut d = parse(file);
    assert_eq!(d.rows.len(), 2);
    assert!(d.rows[1].kind == Kind::Table);
    assert_eq!(d.rows[1].cells, ["住所", "東京\n品川"]);
    d.key(&mut View::default(), VK_A, true);
    assert!(
        String::from_utf16(&d.copy().unwrap())
            .unwrap()
            .ends_with("住所\t東京\r\n品川")
    );
}

#[test]
fn doc_deleted_runs_are_excluded_from_layout_search_and_copy() {
    let mut file = legacy("旧価格新価格\r", 0);
    let base = 1536;
    let table = base + 4096;
    let page = base + 4 * 512;
    set(&mut file, base + 154 + 12 * 8, 200);
    set(&mut file, base + 158 + 12 * 8, 12);
    set(&mut file, table + 200, 1024);
    set(&mut file, table + 204, 1038);
    set(&mut file, table + 208, 4);
    set(&mut file, page, 1024);
    set(&mut file, page + 4, 1030);
    set(&mut file, page + 8, 1038);
    file[page + 12] = 100;
    file[page + 13] = 104;
    file[page + 511] = 2;
    file[page + 200..page + 204].copy_from_slice(&[3, 0, 8, 1]);
    file[page + 208..page + 212].copy_from_slice(&[3, 0x35, 8, 1]);
    let mut hidden = file.clone();
    hidden[page + 201] = 0x3c;
    let mut d = parse(hidden);
    assert_eq!(d.rows[0].cells, ["A–B新価格"]);
    let mut v = View::default();
    d.find(&mut v, "旧価格", false);
    assert!(d.selection.is_none());
    d.key(&mut v, VK_A, true);
    assert_eq!(String::from_utf16(&d.copy().unwrap()).unwrap(), "A–B新価格");
    let mut d = parse(crate::tests::fixture("changes.doc", file));
    assert_eq!(d.rows[0].cells, ["A–B新価格"]);
    let run = &d.rows[0].formats[0].runs[0];
    assert_eq!((run.start, run.len, run.font.bold), (3, 3, Some(true)));
    let mut v = View::default();
    d.find(&mut v, "旧価格", false);
    assert!(d.selection.is_none());
    d.key(&mut v, VK_A, true);
    assert_eq!(String::from_utf16(&d.copy().unwrap()).unwrap(), "A–B新価格");
}

#[test]
fn docx_white_text_uses_the_painted_background() {
    let run = r#"<r><rPr><color val="FFFFFF"/><sz val="44"/></rPr><t>白い文字の見出し</t></r>"#;
    let doc = parse(docx(&format!(
        r#"<p><pPr><shd val="clear" fill="04263B"/></pPr>{run}</p>
        <p>{run}</p><tbl><tr><tc><tcPr><shd fill="005555"/></tcPr><p>{run}</p></tc></tr></tbl>"#
    )));
    for (index, bg) in [Some(0x04263b), None, Some(0x005555)]
        .into_iter()
        .enumerate()
    {
        let f = &doc.rows[index].formats[0];
        assert_eq!(f.fill, bg);
        assert_eq!(f.runs[0].font.color, bg.map(|_| 0xffffff));
    }
    let mut v = View {
        width: 800.,
        height: 260.,
        zoom: 1.,
        ..Default::default()
    };
    doc.resize(&mut v);
    doc.rescale(&mut v);
    let pixels = crate::render::offscreen(&doc, &v).unwrap();
    for piece in &doc.pieces {
        let region = pixels
            .chunks_exact(800 * 4)
            .skip(piece.y.ceil() as usize + 2)
            .take(piece.height as usize - 5)
            .flat_map(|row| {
                row.chunks_exact(4)
                    .skip((piece.x + doc.origin(&v)) as usize + 8)
                    .take(240)
            });
        assert!(region.clone().filter(|p| p[2] < 120).count() > 100);
        assert!(region.filter(|p| p[2] > 220).count() > 100);
    }
}

#[test]
fn large_png_is_scaled_proportionally_without_upscaling_small_images() {
    // 3200 x 8 monochrome PNG.
    let wide=b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x0c\x80\x00\x00\x00\x08\x01\x00\x00\x00\x00\x13\xbc\x58\x14\x00\x00\x00\x1a\x49\x44\x41\x54\x78\x9c\xed\xc1\x31\x01\x00\x00\x00\xc2\xa0\xf5\x4f\x6d\x0b\x2f\xa0\x00\x00\x00\xbe\x06\x0c\x88\x00\x01\x24\xc6\x4c\xc3\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";
    let mut pics = crate::word::Pictures::default();
    let i = pics.add(wide).unwrap();
    let j = pics.add(PNG).unwrap();
    assert_eq!(
        (pics[i].width, pics[i].height, pics[i].pixels.len()),
        (1600, 4, 1600 * 4 * 4)
    );
    assert_eq!((pics[j].width, pics[j].height), (8, 8));
}

#[test]
fn doc_table_lists_are_per_paragraph_and_inline_images_keep_cell_text() {
    let mut file = table_with_two_paragraphs();
    let base = 1536;
    let page = base + 5 * 512;
    file[page + 200..page + 210].copy_from_slice(&[5, 0, 0, 0x16, 0x24, 1, 0x0b, 0x46, 1, 0]);
    let d = parse(file.clone());
    assert_eq!(d.rows[1].cells, ["• 住所", "• 東京\n• 品川"]);
    let table = base + 4096;
    set(&mut file, base + 154 + 8 * 12, 200);
    set(&mut file, base + 158 + 8 * 12, 12);
    set(&mut file, table + 200, 1038);
    set(&mut file, table + 204, 1040);
    set(&mut file, table + 208, 4);
    let chp = base + 4 * 512;
    set(&mut file, chp, 1038);
    set(&mut file, chp + 4, 1040);
    file[chp + 511] = 1;
    file[chp + 8] = 100;
    file[chp + 200..chp + 207].copy_from_slice(&[6, 3, 0x6a, 0, 0, 0, 0]);
    file[base + 1038..base + 1040].copy_from_slice(&1u16.to_le_bytes());
    add_test_picture(&mut file);
    let d = parse(file);
    assert_eq!(d.rows.len(), 3);
    assert!(matches!(d.rows[1].kind, Kind::Image(0)));
    assert!(matches!(d.rows[2].kind, Kind::Table));
    assert!(d.rows[1].formats[0].table_attachment);
    assert_eq!(d.rows[2].cells, ["• 住所", "• 東京\n• 川"]);
}
#[test]
fn docx_text_box_preserves_boundaries_and_outer_format() {
    let d = parse(docx(
        r#"<p><pPr><jc val="left"/></pPr><r><rPr><b/></rPr><t>始</t>
        <drawing><txbxContent><p><pPr><pStyle val="custom"/><jc val="center"/><numPr><numId val="1"/></numPr></pPr>
        <r><t>注意</t></r></p><p><r><t>重要</t></r></p></txbxContent></drawing>
        <t>本文</t></r></p>"#,
    ));
    let r = &d.rows[0];
    assert_eq!(r.cells, ["始\n注意\n重要\n本文"]);
    assert!(matches!(r.kind, Kind::Paragraph));
    let f = &r.formats[0];
    assert!(matches!(f.style.align, Some(crate::word::Align::Left)));
    assert_eq!(f.runs.len(), 2);
    assert_eq!(f.runs[1].start, 8);
    assert_eq!(f.runs[1].font.bold, Some(true));
}

#[test]
fn docx_crops_the_shared_picture_separately_for_each_use() {
    let d = parse(with_image(
        r#"<p><r><drawing><extent cx="952500" cy="952500"/><blipFill><blip r:embed="im"/><srcRect t="50%"/></blipFill></drawing>
    <drawing><extent cx="952500" cy="952500"/><blipFill><blip r:embed="im"/><srcRect b="50000"/></blipFill></drawing></r></p>"#,
        TWO_COLOR,
    ));
    assert_eq!(d.pictures.len(), 1);
    let mut v = View {
        width: 800.,
        height: 630.,
        zoom: 1.,
        ..Default::default()
    };
    d.resize(&mut v);
    d.rescale(&mut v);
    let pixels = crate::render::offscreen(&d, &v).unwrap();
    assert_eq!(d.pieces.len(), 2);
    for (i, p) in d.pieces.iter().enumerate() {
        let y = p.y + p.height * if i == 0 { 0.25 } else { 0.75 };
        let x = d.origin(&v) + p.x + p.width * 0.5;
        let j = (800 * y as usize + x as usize) * 4;
        assert!(
            pixels[j + 2 * i] > 150 && pixels[j + 2 - 2 * i] < 100,
            "{i} {:?}",
            &pixels[j..j + 4]
        );
    }
}

#[test]
fn docx_continuous_section_moves_a_tall_picture_without_shrinking_it() {
    let d = parse(docx(
        r#"<p><pPr><spacing before="4500"/><sectPr><pgSz w="9000" h="9000"/></sectPr></pPr><r><t>表題</t></r></p>
     <p><r><drawing><extent cx="1905000" cy="3810000"/><blip r:embed="im"/></drawing></r></p>
     <sectPr><type val="continuous"/><pgSz w="9000" h="9000"/><cols num="2"/></sectPr>"#,
    ));
    assert_eq!(d.breaks.len(), 1);
    assert!(d.pieces[1].y > 600.);
    assert_eq!(d.pieces[1].height, 400.);
}
#[test]
fn doc_binary_continuous_break_starts_the_incoming_section() {
    let mut f = legacy("甲\u{c}乙\u{c}丙\r", 0);
    let base = 1536;
    let table = base + 4096;
    set(&mut f, base + 202, 300);
    set(&mut f, base + 206, 52);
    for (i, end) in [5, 7, 9].into_iter().enumerate() {
        set(&mut f, table + 304 + i * 4, end);
        set(&mut f, table + 318 + i * 12, 1800 + i * 8);
        let off = base + 1800 + i * 8;
        f[off..off + 5].copy_from_slice(&[3, 0, 9, 0x30, if i == 1 { 0 } else { 2 }]);
    }
    let d = parse(f);
    assert_eq!(d.rows.len(), 3);
    assert!(!d.sections[0].1.continuous);
    assert!(d.sections[1].1.continuous);
    assert!(!d.page.continuous);
    assert_eq!(d.breaks.len(), 1);
    assert!(d.pieces[1].y < d.breaks[0] && d.pieces[2].y > d.breaks[0]);
}

#[test]
fn doc_list_on_row_end_never_adds_a_cell_or_discards_column_widths() {
    let mut file = table_with_two_paragraphs();
    let off = 1536 + 5 * 512 + 212;
    // Two cells with boundaries at 0, 1500 and 4500 twips.
    let sprms = [
        11, 0, 0, 0x17, 0x24, 1, 0x0b, 0x46, 1, 0, 0x08, 0xd6, 8, 0, 2, 0, 0, 0xdc, 5, 0x94, 17, 0,
    ];
    file[off..off + sprms.len()].copy_from_slice(&sprms);
    let Document::Word(d) = package::parse(Cursor::new(file)).unwrap() else {
        panic!()
    };
    let r = &d.rows[1];
    assert_eq!(r.cells, ["住所", "東京\n品川"]);
    assert_eq!((r.formats[0].width, r.formats[1].width), (100., 200.));
}
#[test]
fn doc_inline_picture_after_a_break_uses_the_new_page_once_and_keeps_crop() {
    for mark in ['\u{c}', '\r', '\u{e}'] {
        let mut file = legacy(&format!("{mark}\u{1}\r続き\r"), 1);
        let base = 1536;
        let table = base + 4096;
        for (index, pos, page) in [(12, 200, 4), (13, 220, 5)] {
            let off = base + 512 * page;
            set(&mut file, base + 154 + 8 * index, pos);
            set(&mut file, base + 158 + 8 * index, 12);
            set(&mut file, table + pos, 1026);
            set(&mut file, table + pos + 4, 1030);
            set(&mut file, table + pos + 8, page);
            set(&mut file, off, 1026);
            set(&mut file, off + 4, 1030);
            file[off + 8] = 100;
            file[off + 511] = 1;
            if page == 4 {
                file[off + 200..off + 207].copy_from_slice(&[6, 3, 0x6a, 0, 0, 0, 0]);
            } else {
                file[off + 200..off + 206].copy_from_slice(&[
                    3,
                    0,
                    0,
                    7,
                    0x24,
                    u8::from(mark == '\r'),
                ]);
            }
        }
        let off = file.len();
        add_test_picture(&mut file);
        let data = &mut file[off..];
        set(data, 0, 115 + TWO_COLOR.len());
        set(data, 72, 14);
        set(data, 76, 0xf00b0013);
        set(data, 80, 6);
        data[84..90].copy_from_slice(&[1, 1, 0, 128, 0, 0]);
        set(data, 90, 0xf01e6e00);
        set(data, 94, 17 + TWO_COLOR.len());
        data[115..115 + TWO_COLOR.len()].copy_from_slice(TWO_COLOR);
        let d = parse(file);
        assert_eq!(d.rows.len(), 3);
        assert_eq!(d.breaks.len(), 1);
        assert!(matches!(d.rows[1].kind, Kind::Image(0)));
        assert!(d.pieces[1].y > d.breaks[0]);
        assert_eq!(d.rows[1].formats[0].crop, [0., 0., 0., 0.5]);
        assert_eq!(d.rows[2].cells, ["続き"]);
    }
}
#[test]
fn doc_counts_images_in_both_encodings_before_sizing_the_first_photo() {
    let mut file = legacy(&format!("{}\u{301}終\r", "\u{1}\u{8}".repeat(9)), 1);
    file[1536 + 1200..1536 + 1202].copy_from_slice(&[1, 8]);
    let d = parse(file);
    assert_eq!(d.pictures.expected, 20);
}

#[test]
fn docx_vanish_is_resolved_before_layout_search_and_copy() {
    let mut d = parse(docx(
        r#"<p>
        <r><t>公開</t></r>
        <r><rPr><vanish/></rPr><t>非表示</t><br type="page"/><tab/><drawing><blip r:embed="im"/></drawing></r>
        <r><rPr><rStyle val="child"/></rPr><t>継承で非表示</t></r>
        <r><rPr><rStyle val="child"/><vanish val="0"/></rPr><t>解除</t></r></p>
        <p><pPr><pStyle val="hidden"/></pPr><r><t>非表示</t></r>
        <r><rPr><vanish val="false"/></rPr><t>確認</t></r></p>
        <p><r><drawing><txbxContent><p><r><rPr><rStyle val="child"/></rPr><t>非表示</t></r>
        <r><t>注釈</t></r></p></txbxContent></drawing></r></p>"#,
    ));
    assert_eq!(d.rows[0].cells, ["公開解除"]);
    assert_eq!(d.rows[1].cells, ["確認"]);
    assert_eq!(d.rows[2].cells, ["注釈\n"]);
    assert!(d.breaks.is_empty() && d.pictures.is_empty());
    let mut v = View::default();
    d.find(&mut v, "非表示", false);
    assert!(d.selection.is_none());
    d.key(&mut v, VK_A, true);
    let copy = String::from_utf16(&d.copy().unwrap()).unwrap();
    assert!(copy.contains("公開解除") && !copy.contains("非表示"));
}
#[test]
fn docx_photo_alpha_is_attached_to_the_image_not_the_shared_bitmap() {
    let d = parse(docx(
        r#"<p><r><drawing><blip r:embed="im"><alphaModFix amt="50%"/></blip></drawing></r>
        <r><drawing><blip r:embed="im"/></drawing></r></p>"#,
    ));
    assert_eq!(d.pictures.len(), 1);
    assert_eq!(d.rows[0].formats[0].image_transparency, 0.5);
    assert_eq!(d.rows[1].formats[0].image_transparency, 0.);
}

#[test]
fn docx_page_break_before_first_paragraph_in_a_continuous_section() {
    let d = parse(docx(
        r#"<p><pPr><sectPr/></pPr><r><t>表題</t></r></p>
        <p><pPr><pageBreakBefore/></pPr><r><t>本文</t></r></p>
        <sectPr><type val="continuous"/></sectPr>"#,
    ));
    assert_eq!(d.breaks.len(), 1);
    assert!(d.pieces[0].y < d.breaks[0] && d.pieces[1].y > d.breaks[0]);
}
#[test]
fn doc_three_continuous_sections_do_not_add_page_breaks() {
    // Same sequence of section properties as the continuous-sections.doc
    // interoperability fixture. Default on the first section, continuous afterward.
    let mut f = legacy("甲\u{c}乙\u{c}丙\r", 0);
    let base = 1536;
    let table = base + 4096;
    set(&mut f, base + 202, 300);
    set(&mut f, base + 206, 52);
    for (i, end) in [5, 7, 9].into_iter().enumerate() {
        set(&mut f, table + 304 + i * 4, end);
        set(&mut f, table + 318 + i * 12, 1800 + i * 8);
        let off = base + 1800 + i * 8;
        if i != 0 {
            f[off..off + 5].copy_from_slice(&[3, 0, 9, 0x30, 0]);
        }
    }
    let d = parse(f);
    assert_eq!(d.rows.len(), 3);
    assert!(d.breaks.is_empty());
}

#[test]
fn doc_wide_table_recovers_row_boundaries_from_large_paragraph_properties() {
    let mut file = legacy(
        &format!("\r{}", format!("{}\u{7}", "値\u{7}".repeat(33)).repeat(5)),
        0,
    );
    let base = 1536;
    let table = base + 4096;
    set(&mut file, table + 103, 0x40000000 + 3600);
    file[base + 1800..base + 1803].copy_from_slice(b"A\x96B");
    set(&mut file, base + 154 + 13 * 8, 220);
    set(&mut file, base + 158 + 13 * 8, 12);
    set(&mut file, table + 220, 1026);
    set(&mut file, table + 224, 1026 + 134 * 5);
    set(&mut file, table + 228, 5);
    let page = base + 512 * 5;
    file[page + 511] = 10;
    for i in 0..5 {
        set(&mut file, page + i * 8, 1026 + i * 134);
        set(&mut file, page + i * 8 + 4, 1026 + i * 134 + 132);
        set(&mut file, page + i * 8 + 8, 1026 + (i + 1) * 134);
        file[page + 44 + i * 26] = 110;
        file[page + 57 + i * 26] = 120;
    }
    file[page + 220..page + 226].copy_from_slice(&[3, 0, 0, 0x16, 0x24, 1]);
    file[page + 240..page + 250].copy_from_slice(&[5, 0, 0, 0x46, 0x66, 0, 0, 0, 0, 0]);
    let off = file.len();
    add_test_picture(&mut file);
    let mut sprms = vec![0x17, 0x24, 1, 8, 0xd6, 70, 0, 33];
    for i in 0..34u16 {
        sprms.extend((i * 400).to_le_bytes());
    }
    file[off..off + 2].copy_from_slice(&(sprms.len() as u16).to_le_bytes());
    file[off + 2..off + 2 + sprms.len()].copy_from_slice(&sprms);
    let d = parse(file.clone());
    assert_eq!(d.rows.len(), 6);
    for r in &d.rows[1..] {
        assert_eq!(r.cells, ["値"; 33]);
        assert!(r.formats[0].width > 0.);
    }
    file[page + 243] = 0x45;
    let older = parse(file.clone());
    assert_eq!(older.rows.len(), 6);
    assert!(older.rows[1..].iter().all(|row| row.cells.len() == 33));
    set(&mut file, page + 245, 0xffffffff);
    assert!(parse(file).omitted);
}

#[test]
fn word_fields_preserve_plain_overstrikes_or_cached_results_and_flag_complex_equations() {
    let enclosed = r#" EQ \o\ac(○,印) "#;
    let ruby = r#" EQ \* jc2 \o\ad(\s\up 9(とうきょう),東京) "#;
    let legacy_field = |code: &str| format!("\u{13}{code}\u{15}");
    let d = parse(legacy(
        &format!(
            "\r{}{}{}\r",
            legacy_field(enclosed),
            legacy_field(ruby),
            legacy_field(&format!("{enclosed}\u{14}済"))
        ),
        1,
    ));
    assert_eq!(d.rows[1].cells, ["印東京済"]);
    assert!(!d.omitted);
    let field = |rest: &str| {
        format!(
            r#"<r><fldChar fldCharType="begin"/></r><r><instrText> E</instrText></r><r><instrText>Q {rest}</instrText></r>
       <r><fldChar fldCharType="end"/></r>"#
        )
    };
    let d = parse(docx(&format!(
        r#"<p>{}{}<fldSimple instr="{enclosed}"><r><t>済</t></r></fldSimple></p>"#,
        field(&enclosed[3..]),
        field(&ruby[3..])
    )));
    assert_eq!(d.rows[0].cells, ["印東京済"]);
    assert!(!d.omitted);
    let d = parse(docx(&format!(
        r#"<p><r><t>式</t></r>{}</p>"#,
        field(r"\f(1,2)")
    )));
    assert!(d.omitted);
    assert_eq!(d.rows[0].cells, ["式"]);
}

#[test]
fn docx_ruby_keeps_the_base_text_contiguous_for_search_and_copy() {
    let mut d = parse(docx(
        r#"<p><r><ruby><rt><r><t>とう</t></r></rt><rubyBase><r><t>東</t></r></rubyBase></ruby></r>
    <r><ruby><rt><r><t>きょう</t></r></rt><rubyBase><r><t>京</t></r></rubyBase></ruby></r></p>"#,
    ));
    assert_eq!(d.rows[0].cells, ["東京"]);
    let mut v = View::default();
    d.find(&mut v, "東京", false);
    assert_eq!(String::from_utf16(&d.copy().unwrap()).unwrap(), "東京");
    assert!(!d.omitted);
}

#[test]
fn docx_uses_visible_cell_properties_and_explicit_automatic_colors() {
    let d = parse(docx(
        r#"<p><pPr><pStyle val="blue"/><shd fill="auto"/></pPr>
        <r><t>青</t></r><r><rPr><color val="auto"/></rPr><t>自動</t></r></p>
        <tbl><tblGrid><gridCol w="1200"/><gridCol w="1200"/><gridCol w="2400"/>
        <tblGridChange><tblGrid><gridCol w="300"/></tblGrid></tblGridChange></tblGrid>
        <tr><tc><tcPr><shd fill="112233"/><gridSpan val="2"/>
        <tcPrChange><tcPr><shd fill="FFFFFF"/><gridSpan val="1"/><textDirection val="tbRl"/></tcPr></tcPrChange>
        </tcPr><p><r><t>左</t></r></p></tc><tc><p><r><t>右</t></r></p></tc></tr></tbl>"#,
    ));
    let f = &d.rows[0].formats[0];
    assert_eq!(f.style.font.color, Some(0xff));
    assert_eq!(f.fill, None);
    assert!(f.runs[0].font.auto_color);
    let cells = &d.rows[1].formats;
    assert!(cells[0].cell_flow == crate::word::CellFlow::Horizontal);
    assert_eq!(cells[0].fill, Some(0x112233));
    assert_eq!(cells[0].width, cells[1].width);
    let mut v = View {
        width: 800.,
        height: 500.,
        zoom: 1.,
        ..Default::default()
    };
    d.resize(&mut v);
    d.rescale(&mut v);
    let pixels = crate::render::offscreen(&d, &v).unwrap();
    let p = &d.pieces[0];
    let x = (d.origin(&v) + p.x) as usize;
    let region = || {
        pixels
            .chunks_exact(800 * 4)
            .skip(p.y as usize)
            .take(p.height as usize)
            .flat_map(|row| row[x * 4..(x + 150) * 4].chunks_exact(4))
    };
    assert!(region().any(|p| p[0] > 210 && p[2] < 90));
    assert!(region().any(|p| p[0] < 130 && p[2] < 90));
}

#[test]
fn docx_grouped_photo_frames_and_vml_ids_are_independent() {
    let pic = r#"<pic:pic><pic:blipFill><a:blip r:embed="im"/></pic:blipFill><pic:spPr><a:xfrm><a:ext cx="476250" cy="476250"/></a:xfrm></pic:spPr></pic:pic>"#;
    let d = parse(docx(&format!(
        r#"<p><r><drawing><wp:extent cx="1905000" cy="952500"/>
       <wpg:wgp><wpg:grpSpPr><a:xfrm><a:ext cx="1905000" cy="952500"/><a:chExt cx="952500" cy="476250"/></a:xfrm></wpg:grpSpPr>
       {pic}{pic}</wpg:wgp></drawing></r></p>
       <p><r><pict><v:imagedata id="other" r:id="im"/></pict></r></p>"#
    )));
    assert_eq!(d.rows.len(), 3);
    assert_eq!(d.pictures.len(), 1);
    for r in &d.rows[0..2] {
        assert_eq!(r.formats[0].image, Some((100., 100.)));
    }
    assert!(matches!(d.rows[2].kind, Kind::Image(0)));
    for canvas in ["wpc:wpc", "lc:lockedCanvas"] {
        let doc = parse(docx(&format!(
            r#"<p><r><drawing><wp:extent cx="3810000" cy="1905000"/>
          <{canvas}>{pic}{pic}</{canvas}></drawing></r></p>"#
        )));
        assert_eq!(doc.rows.len(), 2);
        for row in &doc.rows {
            assert_eq!(row.formats[0].image, Some((50., 50.)));
        }
    }
}

#[test]
fn doc_symbol_marker_does_not_become_a_parenthesis() {
    let mut file = legacy("((記号)\r", 0);
    let base = 1536;
    let table = base + 4096;
    let chp = base + 2048;
    set(&mut file, base + 154 + 8 * 12, 200);
    set(&mut file, base + 158 + 8 * 12, 12);
    set(&mut file, table + 200, 1024);
    set(&mut file, table + 204, 1026);
    set(&mut file, table + 208, 4);
    set(&mut file, chp, 1024);
    set(&mut file, chp + 4, 1026);
    file[chp + 511] = 1;
    file[chp + 8] = 100;
    file[chp + 200..chp + 207].copy_from_slice(&[6, 9, 0x6a, 1, 0, 0xfc, 0xf0]);
    let d = parse(file);
    assert_eq!(d.rows[0].cells, ["A–B�(記号)"]);
    assert!(d.omitted);
}

fn split_paragraph(text: &str, pap: &[u8]) -> Vec<u8> {
    let mut file = legacy(&format!("\r{text}\r"), 0);
    let base = 1536;
    let table = base + 4096;
    let at = 1026 + 2 * text.encode_utf16().take_while(|&u| u != 1).count();
    let end = 1028 + 2 * text.encode_utf16().count();
    for (index, pos, page, start, end) in [(12, 200, 4, at, at + 2), (13, 220, 5, 1026, end)] {
        if page == 4 && !text.contains('\u{1}') {
            continue;
        }
        let off = base + 512 * page;
        set(&mut file, base + 154 + 8 * index, pos);
        set(&mut file, base + 158 + 8 * index, 12);
        set(&mut file, table + pos, start);
        set(&mut file, table + pos + 4, end);
        set(&mut file, table + pos + 8, page);
        set(&mut file, off, start);
        set(&mut file, off + 4, end);
        file[off + 8] = 100;
        file[off + 511] = 1;
        if page == 4 {
            file[off + 200..off + 207].copy_from_slice(&[6, 3, 0x6a, 0, 0, 0, 0]);
        } else {
            file[off + 200..off + 200 + pap.len()].copy_from_slice(pap);
        }
    }
    add_test_picture(&mut file);
    file
}

#[test]
fn doc_page_break_before_applies_once_to_the_first_fragment() {
    let props = [3, 0, 0, 7, 0x24, 1];
    for body in [
        "章\u{c}次",
        "章\u{e}次",
        "章\u{1}\u{e}次",
        "章\u{e}\u{1}次",
        "\u{1}\u{e}次",
    ] {
        let d = parse(split_paragraph(body, &props));
        assert!(d.rows[1].formats[0].new_page);
        let next = &d.rows[2 + usize::from(body.starts_with("章\u{1}"))].formats[0];
        assert_eq!(next.new_column, body.contains('\u{e}'));
        assert_eq!(next.new_page, body.contains('\u{c}'));
        let pages = d.rows.iter().filter(|r| r.formats[0].new_page).count();
        assert_eq!(pages, 1 + usize::from(body.contains('\u{c}')));
    }

    let mut f = split_paragraph("章\u{c}次", &props);
    let base = 1536;
    let table = base + 4096;
    set(&mut f, base + 206, 36);
    set(&mut f, base + 202, 300);
    set(&mut f, table + 304, 6);
    set(&mut f, table + 308, 8);
    set(&mut f, table + 314, 0xffffffff);
    set(&mut f, table + 326, 0xffffffff);
    let d = parse(f);
    assert_eq!(d.sections.len(), 1);
    assert_eq!(d.sections[0].0, 2);
    assert!(d.rows[1].formats[0].new_page);
}

#[test]
fn doc_lists_and_headings_keep_the_first_text_before_an_image_or_break() {
    for list in [true, false] {
        for (text, mark) in [
            ("手順1", '\u{1}'),
            ("", '\u{1}'),
            ("手順1", '\u{c}'),
            ("手順1", '\u{e}'),
        ] {
            let props = [0, 3, u8::from(!list), 0, 0x0b, 0x46, u8::from(list), 0];
            let d = parse(split_paragraph(&format!("{text}{mark}"), &props));
            assert!(d.rows.iter().all(|r| r.cells[0] != "• "));
            if !text.is_empty() {
                assert_eq!(d.rows[1].cells, [if list { "• 手順1" } else { "手順1" }]);
                assert!(
                    d.rows[1].kind
                        == if list {
                            Kind::Paragraph
                        } else {
                            Kind::Heading(1)
                        }
                );
            }
            if mark == '\u{1}' {
                assert!(matches!(d.rows.last().unwrap().kind, Kind::Image(0)));
            }
        }
    }
}

#[test]
fn docx_break_before_unavailable_images_is_consumed_by_the_first_notice() {
    for id in ["bad", "out"] {
        for (br, column) in [
            (r#"<r><br type="page"/></r>"#, false),
            (r#"<pPr><pageBreakBefore/></pPr>"#, false),
            (r#"<r><br type="column"/></r>"#, true),
        ] {
            let image = format!(r#"<r><drawing><a:blip r:embed="{id}"/></drawing></r>"#);
            let d = parse(docx(&format!(
                r#"<p><r><t>本文</t></r></p><p>{br}{image}{image}</p><sectPr><cols num="2"/></sectPr>"#
            )));
            assert_eq!(d.rows.len(), 3);
            assert!(d.rows[1].kind == Kind::Notice && d.rows[2].kind == Kind::Notice);
            assert_eq!(d.breaks.len(), usize::from(!column));
            assert_eq!(d.rows[1].formats[0].new_column, column);
            assert_eq!(d.rows[1].formats[0].new_page, !column);
            assert!(!d.rows[2].formats[0].new_column && !d.rows[2].formats[0].new_page);
            if column {
                assert!(d.pieces[1].x > d.pieces[0].x);
            } else {
                assert!(d.pieces[0].y < d.breaks[0] && d.pieces[1].y > d.breaks[0]);
            }
        }
    }
}

#[test]
fn docx_table_first_paragraph_keeps_its_page_break_before() {
    for content in [
        r#"<pPr><pageBreakBefore/></pPr><r><t>見出し</t></r>"#,
        r#"<pPr><pageBreakBefore/></pPr><r><drawing><a:blip r:embed="bad"/></drawing></r>"#,
    ] {
        let d = parse(docx(&format!(
            "<p><r><t>表の前</t></r></p><tbl><tr><tc><p>{content}</p></tc><tc><p><r><t>Ｂ</t></r></p></tc></tr></tbl>"
        )));
        assert_eq!(d.breaks.len(), 1);
        assert!(d.rows.last().unwrap().kind == Kind::Table);
        assert!(d.pieces[0].y < d.breaks[0] && d.pieces.last().unwrap().y > d.breaks[0]);
    }
}

#[test]
fn docx_break_before_a_table_applies_to_all_its_images() {
    for id in ["im", "out"] {
        let img = format!(r#"<r><drawing><a:blip r:embed="{id}"/></drawing></r>"#);
        for join in ["", "</p><p>", "</p></tc><tc><p>"] {
            for (br, col) in [
                ("<pPr><pageBreakBefore/></pPr>", false),
                (r#"<r><br type="column"/></r>"#, true),
            ] {
                let d = parse(docx(&format!(
                    r#"<p><r><t>本文</t></r></p>
                    <tbl><tr><tc><p>{br}<r><t>見出し</t></r>{join}{img}{img}</p></tc></tr></tbl>
                    <sectPr><cols num="2"/></sectPr>"#
                )));
                assert_eq!(d.rows.len(), 4);
                assert!(d.rows[3].kind == Kind::Table);
                assert_eq!(d.breaks.len(), usize::from(!col));
                assert_eq!(d.rows[1].formats[0].new_column, col);
                assert!(!d.rows[3].formats[0].new_page && !d.rows[3].formats[0].new_column);
                for item in &d.pieces[1..] {
                    if col {
                        assert!(item.x > d.pieces[0].x);
                    } else {
                        assert!(item.y > d.breaks[0]);
                    }
                }
            }
        }
    }
}

#[test]
fn doc_break_before_a_row_precedes_pictures_in_later_cells() {
    let mut file = table_with_two_paragraphs();
    let base = 1536;
    let table = base + 4096;
    let pap = base + 5 * 512;
    file[pap + 200..pap + 210].copy_from_slice(&[0, 4, 0, 0, 0x16, 0x24, 1, 7, 0x24, 1]);
    // Replace the first character of the second paragraph of cell 2 with an image.
    file[base + 1038..base + 1040].copy_from_slice(&[1, 0]);
    let chp = base + 4 * 512;
    set(&mut file, base + 154 + 8 * 12, 200);
    set(&mut file, base + 158 + 8 * 12, 12);
    set(&mut file, table + 200, 1038);
    set(&mut file, table + 204, 1040);
    set(&mut file, table + 208, 4);
    set(&mut file, chp, 1038);
    set(&mut file, chp + 4, 1040);
    file[chp + 8] = 100;
    file[chp + 511] = 1;
    file[chp + 200..chp + 207].copy_from_slice(&[6, 3, 0x6a, 0, 0, 0, 0]);
    add_test_picture(&mut file);
    let d = parse(file);
    assert_eq!(d.breaks.len(), 1);
    assert!(d.rows[1].kind == Kind::Image(0) && d.rows[2].kind == Kind::Table);
    assert!(d.pieces[1].y > d.breaks[0] && d.pieces[2].y > d.breaks[0]);
}

#[test]
fn doc_manual_page_and_column_breaks_in_a_first_cell_paragraph_are_in_cell() {
    for br in ['\u{c}', '\u{e}'] {
        let mut file = table_with_two_paragraphs();
        let body = format!("A{br}B\u{7}C{br}DE\u{7}\u{7}");
        for (i, c) in body.encode_utf16().enumerate() {
            let off = 1536 + 1026 + 2 * i;
            file[off..off + 2].copy_from_slice(&c.to_le_bytes());
        }
        let mut d = parse(file);
        assert_eq!(d.rows.len(), 2);
        assert_eq!(d.rows[1].cells, ["A\nB", "C\nDE"]);
        d.key(&mut View::default(), VK_A, true);
        assert!(
            String::from_utf16(&d.copy().unwrap())
                .unwrap()
                .ends_with("A\r\nB\tC\r\nDE")
        );
    }
}

#[test]
fn vertical_sections_stack_table_rows_in_each_lane_and_respect_page_breaks() {
    let row = "<tr><tc><p><r><t>内容</t></r></p></tc></tr>";
    let build = |rows: &str, cols: usize| {
        parse(docx(&format!(
            r#"<p><t>前文</t></p><tbl>{rows}</tbl>
        <sectPr><pgSz w="9000" h="7500"/><pgMar left="450" right="450" top="450" bottom="450"/>
        <cols num="{cols}" space="300"/><textDirection val="rl"/></sectPr>"#
        )))
    };
    let d = build(&row.repeat(10), 1);
    assert!(d.breaks.is_empty());
    assert_eq!(d.pieces.len(), 11);
    let first = &d.pieces[1];
    assert!(first.x + first.width <= d.pieces[0].x + 0.01);
    for pair in d.pieces[1..].windows(2) {
        assert_eq!(pair[0].x, pair[1].x);
        assert_eq!(pair[0].y + pair[0].height, pair[1].y);
    }
    let many = build(&row.repeat(32), 2);
    assert!(!many.breaks.is_empty() && many.breaks.len() < 5);
    for pair in many.pieces[1..].windows(2) {
        assert!(pair[0].y + pair[0].height <= pair[1].y + 0.01);
        assert_eq!(pair[0].width, pair[1].width);
    }
    let after = row.replace("<p>", "<p><pPr><pageBreakBefore/></pPr>");
    let explicit = build(&format!("{row}{after}{row}"), 2);
    assert_eq!(explicit.breaks.len(), 1);
    assert!(explicit.pieces[2].y > explicit.breaks[0]);
    assert_eq!(explicit.pieces[2].x, explicit.pieces[3].x);
}

#[test]
fn docx_cell_paragraph_fonts_have_independent_ranges_and_direct_overrides() {
    let styled = r#"<p><pPr><pStyle val="custom"/></pPr><r><t>題</t></r><r><rPr><sz val="45"/></rPr><t>字</t></r></p>"#;
    let body = "<p><r><t>文</t></r></p>";
    let doc = parse(docx(&format!(
        "<tbl><tr><tc>{styled}{body}{styled}</tc><tc>{body}{styled}{body}</tc></tr></tbl>"
    )));
    for (i, positions) in [
        &[(0, 22.), (1, 30.), (3, 14.), (5, 22.), (6, 30.)][..],
        &[(0, 14.), (2, 22.), (3, 30.), (5, 14.)][..],
    ]
    .into_iter()
    .enumerate()
    {
        let layout = doc.rows[0].layouts[i].as_ref().unwrap();
        for &(pos, size) in positions {
            let mut actual = 0.;
            unsafe { layout.GetFontSize(pos, &mut actual, None).unwrap() };
            assert_eq!(actual, size, "cell {i} at UTF16 position {pos}");
        }
    }
}

#[test]
fn docx_nested_table_directions_stay_local_and_text_box_tabs_are_contents_only() {
    for (outer, inner, reading) in [
        ("tb", "rl", DWRITE_READING_DIRECTION_LEFT_TO_RIGHT),
        ("rl", "tb", DWRITE_READING_DIRECTION_TOP_TO_BOTTOM),
    ] {
        let doc = parse(docx(&format!(
            r#"<tbl><tr><tc><tcPr><textDirection val="{outer}"/></tcPr>
          <p><t>始</t></p><tbl><tr><tc><tcPr><textDirection val="{inner}"/></tcPr>
          <p><t>中</t></p></tc></tr></tbl><p><t>終</t></p></tc></tr></tbl>"#
        )));
        assert_eq!(doc.rows[0].cells, ["始\n中\n終"]);
        assert_eq!(
            unsafe {
                doc.rows[0].layouts[0]
                    .as_ref()
                    .unwrap()
                    .GetReadingDirection()
            },
            reading
        );
    }
    let doc = parse(docx(
        r#"<p><r><drawing><txbxContent><p><pPr><tabs><tab val="left" pos="720"/></tabs></pPr>
      <r><t>受付</t><tab/><t>03</t><noBreakHyphen/><t>1234</t></r></p></txbxContent></drawing></r></p>"#,
    ));
    assert_eq!(doc.rows[0].cells, ["受付\t03‑1234\n"]);
}

#[test]
fn docx_strict_physical_lengths_match_twips_and_half_points() {
    let normal = r#"<p><pPr><ind left="720"/><spacing before="120" after="240"/></pPr><r><rPr><sz val="24"/></rPr><t>本文</t></r></p>
    <tbl><tblGrid><gridCol w="2000"/><gridCol w="4000"/></tblGrid><tr><tc><p><t>左</t></p></tc><tc><p><t>右</t></p></tc></tr></tbl>
    <sectPr><pgSz w="12240" h="15840"/><pgMar left="1440" right="1440" top="1440" bottom="1440"/></sectPr>"#;
    let strict = normal
        .replace("720", "36pt")
        .replace("\"120\"", "\"6pt\"")
        .replace("\"240\"", "\"12pt\"")
        .replace("\"24\"", "\"12pt\"")
        .replace("2000", "100pt")
        .replace("4000", "200pt")
        .replace("12240", "8.5in")
        .replace("15840", "792pt");
    for unit in ["1440", "1in", "2.54cm", "25.4mm", "6pc", "6pi"] {
        let d = parse(docx(&if unit == "1440" {
            normal.into()
        } else {
            strict.replace("1440", unit)
        }));
        assert_eq!((d.page.width, d.page.height), (816., 1056.));
        for v in [d.page.left, d.page.right, d.page.top, d.page.bottom] {
            assert!((v - 96.).abs() < 0.001, "{unit}");
        }
        let f = &d.rows[0].formats[0];
        assert_eq!(
            (f.style.left, f.style.before, f.style.after),
            (Some(48.), Some(8.), Some(16.))
        );
        assert_eq!(f.runs[0].font.size, Some(16.));
        let cols = &d.rows[1].formats;
        assert!((2. * cols[0].width - cols[1].width).abs() < 0.001);
    }
    let bad = parse(docx(
        &strict.replace("36pt", "9999in").replace("12pt", "1e20pt"),
    ));
    let f = &bad.rows[0].formats[0];
    assert_eq!(f.style.left, None);
    assert!(f.runs.iter().all(|r| r.font.size.is_none()));
}

#[test]
fn mixed_paragraph_shading_in_a_table_keeps_both_lines_legible() {
    let dark = r#"<p><pPr><shd fill="000000"/></pPr><r><rPr><color val="FFFFFF"/><sz val="44"/></rPr><t>暗い背景</t></r></p>"#;
    let light = r#"<p><r><rPr><color val="000000"/><sz val="44"/></rPr><t>次の文字</t></r></p>"#;
    let d = parse(docx(&format!(
        "<tbl><tr><tc>{dark}{light}</tc></tr><tr><tc>{light}{dark}</tc></tr><tr><tc>{dark}{dark}</tc></tr></tbl>"
    )));
    let mut v = View {
        width: 800.,
        height: 420.,
        zoom: 1.,
        ..Default::default()
    };
    d.resize(&mut v);
    d.rescale(&mut v);
    let pixels = crate::render::offscreen(&d, &v).unwrap();
    for (i, p) in d.pieces.iter().enumerate() {
        assert_eq!(d.rows[i].formats[0].fill, (i == 2).then_some(0));
        for half in 0..2 {
            let y = (p.y + half as f64 * p.height * 0.5).ceil() as usize;
            let region = pixels
                .chunks_exact(800 * 4)
                .skip(y + 4)
                .take((p.height * 0.5) as usize - 8)
                .flat_map(|r| {
                    r.chunks_exact(4)
                        .skip((p.x + d.origin(&v)) as usize + 10)
                        .take(170)
                });
            assert!(
                region.clone().filter(|b| b[2] < 100).count() > 60,
                "{i}/{half}"
            );
            assert!(region.filter(|b| b[2] > 220).count() > 60, "{i}/{half}");
        }
    }
}

#[test]
fn vertical_table_pictures_stack_with_their_rows() {
    let row =
        r#"<tr><tc><p><r><drawing><a:blip r:embed="im"/></drawing><t>内容</t></r></p></tc></tr>"#;
    let build = |rows: &str| {
        parse(docx(&format!(
            r#"<tbl>{rows}</tbl>
        <sectPr><pgSz w="9000" h="7500"/><pgMar left="450" right="450" top="450" bottom="450"/>
        <textDirection val="rl"/></sectPr>"#
        )))
    };
    let d = build(&row.repeat(10));
    assert_eq!(d.pieces.len(), 20);
    assert!(d.breaks.is_empty());
    for pair in d.pieces.windows(2) {
        assert_eq!(pair[0].y + pair[0].height, pair[1].y);
    }
    for pair in d.pieces.chunks_exact(2) {
        assert!(matches!(d.rows[pair[0].row].kind, Kind::Image(0)));
        assert_eq!(pair[0].height, 8.);
        assert!(matches!(d.rows[pair[1].row].kind, Kind::Table));
    }
    let notice = build(&row.replace("\"im\"", "\"out\"").repeat(2));
    assert!(notice.breaks.is_empty());
    assert!(matches!(notice.rows[0].kind, Kind::Notice));
    assert!(notice.pieces[0].height > 0.);
}

#[test]
fn oversized_vertical_table_starts_a_new_page_before_the_next_column() {
    let body = "<p><r><t>表の中</t></r></p>".repeat(14);
    for after in [
        "<p><r><t>次の段落</t></r></p>",
        r#"<p><r><drawing><blip embed="im"/></drawing></r></p>"#,
        r#"<tbl><tr><tc><p><r><br type="column"/><t>次の表</t></r></p></tc></tr></tbl>"#,
    ] {
        let d = parse(docx(&format!(
            r#"<tbl><tr><tc>{body}</tc></tr></tbl>{after}
        <sectPr><pgSz w="9000" h="7500"/><pgMar left="450" right="450" top="450" bottom="450"/>
        <cols num="2" space="300"/><textDirection val="rl"/></sectPr>"#
        )));
        let row = &d.pieces[0];
        assert!(row.height > 230.);
        assert_eq!(d.breaks.len(), 1, "{after}");
        assert!(d.pieces[1].y > row.y + row.height);
        assert!(d.pieces[1].y > d.breaks[0]);
    }
}
