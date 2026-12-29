use crate::{
    Document, View,
    cfb::{
        END, LOCKED,
        fixture::{cfb, directory, l, set, w, words},
    },
    package, render,
    slides::Deck,
    word_tests::PNG,
};
use std::io::{Cursor, Write};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use zip::{ZipWriter, write::SimpleFileOptions};

fn parse(bytes: Vec<u8>) -> Deck {
    let Document::Slides(mut deck) = package::parse(Cursor::new(bytes)).unwrap() else {
        panic!()
    };
    deck.prepare().unwrap();
    deck
}
fn view(deck: &Deck) -> View {
    let mut v = View {
        width: 840.,
        height: 510.,
        zoom: 1.,
        ..Default::default()
    };
    deck.rescale(&mut v);
    deck.resize(&mut v);
    v
}

const FIRST: &str = r#"<p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
<p:txBody><a:p><a:r><a:rPr sz="2700" b="1"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:rPr>
<a:t>図書室 &amp; 本棚</a:t></a:r></a:p></p:txBody></p:sp>
<p:grpSp><p:grpSpPr><a:xfrm><a:off x="952500" y="1428750"/><a:ext cx="1905000" cy="1905000"/>
<a:chOff x="0" y="0"/><a:chExt cx="952500" cy="952500"/></a:xfrm></p:grpSpPr>
<p:pic><p:blipFill><a:blip r:embed="pic"/></p:blipFill><p:spPr><a:xfrm><a:off x="95250" y="95250"/>
<a:ext cx="476250" cy="476250"/></a:xfrm></p:spPr></p:pic></p:grpSp>
<p:sp><p:spPr><a:xfrm><a:off x="2857500" y="1428750"/><a:ext cx="3810000" cy="1905000"/></a:xfrm>
<a:solidFill><a:srgbClr val="DDEEEE"/></a:solidFill></p:spPr>
<p:txBody><a:p><a:r><a:t>受付</a:t></a:r><a:br/><a:r><a:t>13時</a:t></a:r></a:p></p:txBody></p:sp>"#;

fn pptx(first: &str) -> Vec<u8> {
    presentation(first, "", "", "", "")
}
fn presentation(first: &str, chart: &str, data: &str, layout: &str, timing: &str) -> Vec<u8> {
    with_parts(first, chart, data, layout, timing, &[])
}
fn with_parts(
    first: &str,
    chart: &str,
    data: &str,
    layout: &str,
    timing: &str,
    parts: &[(&str, &str)],
) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |file: &str, b: &[u8]| {
        zip.start_file(file, SimpleFileOptions::default()).unwrap();
        let b = parts
            .iter()
            .find(|(path, _)| *path == file)
            .map_or(b, |(_, xml)| xml.as_bytes());
        zip.write_all(b).unwrap()
    };
    add("_rels/.rels",br#"<Relationships><Relationship Id="doc" Type="x/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#);
    add("ppt/presentation.xml",br#"<p:presentation><p:sldIdLst><p:sldId id="258" r:id="first"/><p:sldId r:id="next" id="257"/></p:sldIdLst><p:sldSz cx="7620000" cy="4286250"/></p:presentation>"#);
    add(
        "ppt/_rels/presentation.xml.rels",
        br#"<Relationships>
        <Relationship Id="next" Type="x/slide" Target="slides/slide1.xml"/>
        <Relationship Id="first" Type="x/slide" Target="slides/slide3.xml"/>
        <Relationship Id="removed" Type="x/slide" Target="slides/slide2.xml"/></Relationships>"#,
    );
    add(
        "ppt/slides/slide3.xml",
        format!("<p:sld><p:cSld><p:spTree>{first}</p:spTree></p:cSld>{timing}</p:sld>").as_bytes(),
    );
    add("ppt/slides/slide1.xml",r#"<p:sld><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:style><a:fontRef idx="minor"><a:schemeClr val="tx2"/></a:fontRef></p:style><p:txBody><a:p><a:r><a:t>図書室　閉館時刻</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#.as_bytes());
    add(
        "ppt/slides/slide2.xml",
        r#"<sld><t>削除済み</t></sld>"#.as_bytes(),
    );
    for n in [1, 3] {
        add(&format!("ppt/slides/_rels/slide{n}.xml.rels"),br#"<Relationships>
          <Relationship Id="layout" Type="x/slideLayout" Target="../slideLayouts/one.xml"/>
          <Relationship Id="pic" Type="x/image" Target="../media/a.png"/>
          <Relationship Id="graph" Type="x/chart" Target="../charts/1.xml"/>
          <Relationship Id="dm" Type="x/diagramData" Target="../diagrams/data.xml"/>
          <Relationship Id="lo" Type="x/diagramLayout" Target="../diagrams/layout.xml"/>
          <Relationship Id="remote" TargetMode="External" Type="x/chart" Target="../charts/1.xml"/>
          <Relationship Id="out" TargetMode="External" Type="x/image" Target="../media/a.png"/></Relationships>"#);
    }
    add("ppt/slideLayouts/one.xml",br#"<sldLayout><spTree><sp><ph type="title"/><spPr><xfrm><off x="381000" y="190500"/><ext cx="6858000" cy="952500"/></xfrm></spPr></sp><sp><ph idx="1" type="body"/></sp>
        <sp><ph idx="7"/><spPr><solidFill><schemeClr val="accent1"><alpha val="85%"/></schemeClr></solidFill></spPr></sp>
        </spTree><clrMapOvr><overrideClrMapping tx2="dk2"/></clrMapOvr></sldLayout>"#);
    add("ppt/slideLayouts/_rels/one.xml.rels",br#"<Relationships><Relationship Id="m" Type="x/slideMaster" Target="../slideMasters/m.xml"/></Relationships>"#);
    add("ppt/slideMasters/m.xml",br#"<sldMaster><cSld><bg><bgPr><solidFill><schemeClr val="bg1"/></solidFill></bgPr></bg><spTree><sp><ph idx="1" type="body"/><spPr><xfrm><off x="476250" y="1428750"/><ext cx="6667500" cy="2286000"/></xfrm></spPr></sp></spTree></cSld><clrMap tx2="accent2"/><txStyles><bodyStyle><lvl1pPr><buChar char="*"/><defRPr sz="2250"/></lvl1pPr></bodyStyle></txStyles></sldMaster>"#);
    add("ppt/slideMasters/_rels/m.xml.rels",br#"<Relationships><Relationship Id="t" Type="x/theme" Target="../theme/default.xml"/></Relationships>"#);
    add("ppt/theme/default.xml",br#"<theme><themeElements><clrScheme><lt1><srgbClr val="FFFAEF"/></lt1><accent1><srgbClr val="176375"/></accent1></clrScheme><fmtScheme><lnStyleLst><ln w="28575"/></lnStyleLst></fmtScheme></themeElements></theme>"#);
    add("ppt/theme/slide.xml", b"");
    add("ppt/theme/layout.xml", b"");
    add("ppt/media/a.png", PNG);
    add("ppt/charts/1.xml", chart.as_bytes());
    add("ppt/diagrams/data.xml", data.as_bytes());
    add("ppt/diagrams/layout.xml", layout.as_bytes());
    zip.finish().unwrap().into_inner()
}

#[test]
fn pptx_uses_relationship_order_layout_theme_and_group_transform() {
    let deck = parse(pptx(FIRST));
    assert_eq!((deck.w, deck.h), (800., 450.));
    assert_eq!(deck.pages.len(), 2);
    assert_eq!(deck.templates.len(), 2);
    let page = &deck.pages[0];
    assert!(!page.omitted);
    assert_eq!(page.bg, Some(0xfffaef));
    let title = &page.items[0];
    assert_eq!(title.text, "図書室 & 本棚");
    assert_eq!((title.rect.x, title.rect.y, title.rect.w), (40., 20., 720.));
    assert_eq!(title.fmt.runs[0].font.color, Some(0x176375));
    assert_eq!(title.fmt.runs[0].font.size, Some(36.));
    let pic = page.items[1].rect;
    assert_eq!((pic.x, pic.y, pic.w, pic.h), (120., 170., 100., 100.));
    let pixels = render::offscreen_slides(&deck, &view(&deck)).unwrap();
    let pixel = |x: usize, y: usize| &pixels[(840 * y + x) * 4..(840 * y + x) * 4 + 4];
    assert_eq!(pixel(170, 215), [0, 0, 255, 255]);
    assert_eq!(pixel(400, 320), [238, 238, 221, 255]);
    assert_eq!(pixel(800, 430), [239, 250, 255, 255]);
}
#[test]
fn slides_search_in_both_directions_select_copy_zoom_and_resize() {
    let mut deck = parse(pptx(FIRST));
    let mut v = view(&deck);
    deck.mouse(&mut v, 90., 60., true);
    assert_eq!(deck.selection, Some(((0, 0), (0, 0))));
    deck.mouse(&mut v, 430., 210., false);
    assert_eq!(
        String::from_utf16(&deck.copy().unwrap()).unwrap(),
        "図書室 & 本棚\r\n受付\r\n13時"
    );
    deck.find(&mut v, "図書室", false);
    assert_eq!(deck.selection, Some(((1, 0), (1, 0))));
    assert!(v.y.offset > 400.);
    deck.find(&mut v, "図書室", true);
    assert_eq!(v.y.offset, 0.);
    v.width = 436.;
    deck.resize(&mut v);
    assert_eq!(deck.scale(&v), 0.5);
    v.zoom(0.5);
    deck.rescale(&mut v);
    assert_eq!(deck.scale(&v), 0.75);
    deck.key(&mut v, VK_A, true);
    let text = String::from_utf16(&deck.copy().unwrap()).unwrap();
    assert!(text.ends_with("図書室　閉館時刻") && !text.contains("削除済み"));
    deck.key(&mut v, VK_ESCAPE, false);
    assert!(deck.copy().is_err());
}
#[test]
fn pptx_notices_unavailable_media_charts_and_diagrams() {
    let deck = parse(pptx(
        r#"<pic><blip embed="out"/></pic><graphicFrame><chart/></graphicFrame><graphicFrame><relIds/></graphicFrame>"#,
    ));
    let page = &deck.pages[0];
    assert!(deck.pictures.is_empty() && page.omitted);
    assert!(page.items[0].text.contains("画像"));
    assert!(page.items[1].text.contains("グラフ"));
    assert!(page.items[2].text.contains("SmartArt"));
}
#[test]
fn pptx_rejects_broken_markup_huge_coordinates_and_long_strings() {
    for xml in ["<sp>".to_string(),"<sp><txBody><p><r><t>&bad;</t></r></p></txBody></sp>".into(),r#"<sp><spPr><xfrm><ext cx="9223372036854775807" cy="120000"/></xfrm><solidFill><srgbClr val="FFFFFF"/></solidFill></spPr></sp>"#.into(), format!("<sp><txBody><p><r><t>{}</t></r></p></txBody></sp>","a".repeat(65537))]{
        assert!(package::parse(Cursor::new(pptx(&xml))).is_err());
    }
}

fn rec(head: usize, kind: usize, data: &[u8]) -> Vec<u8> {
    [&w(head)[..], &w(kind), &l(data.len()), data].concat()
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
fn binary_slide(b: &[u8]) -> Vec<u8> {
    rec(
        15,
        0x3ee,
        &rec(15, 0x40c, &rec(15, 0xf002, &rec(15, 0xf003, b))),
    )
}
fn binary_box(text: &[u8]) -> Vec<u8> {
    rec(
        15,
        0xf004,
        &[
            rec(202 * 16 + 2, 0xf00a, &[0; 8]),
            rec(0, 0xf010, &words(&[240, 480, 4320, 840])),
            rec(0, 0xf00d, text),
        ]
        .concat(),
    )
}
fn user_edit(data: &mut Vec<u8>, prev: usize, first: usize, offsets: &[usize]) -> usize {
    let pos = data.len();
    let mut dir = l(first + (offsets.len() << 20)).to_vec();
    for off in offsets {
        dir.extend(l(*off))
    }
    data.extend(rec(0, 0x1772, &dir));
    let edit = data.len();
    let mut atom = [0; 28];
    set(&mut atom, 8, prev);
    set(&mut atom, 12, pos);
    set(&mut atom, 16, 1);
    set(&mut atom, 20, 4);
    data.extend(rec(0, 0xff5, &atom));
    edit
}
// Actual CFB mini stream for Current User, plus two 4096-byte streams.
// The newest edit replaces slide 2. The obsolete record must not be read.
fn ppt() -> (Vec<u8>, usize) {
    binary_presentation(false)
}
fn binary_presentation(animated_fill: bool) -> (Vec<u8>, usize) {
    binary_with_shapes(animated_fill, &[])
}
fn binary_with_shapes(animated_fill: bool, extra: &[u8]) -> (Vec<u8>, usize) {
    binary_pages(animated_fill, extra, &rec(0, 0xfa8, b"OPEN\r13:00"), 1)
}
fn binary_pages(
    animated_fill: bool,
    extra: &[u8],
    latest_text: &[u8],
    first_number: usize,
) -> (Vec<u8>, usize) {
    let persist = |id| {
        let mut p = [0; 20];
        set(&mut p, 0, id);
        rec(0, 0x3f3, &p)
    };
    let order = rec(
        15,
        0xff0,
        &[
            persist(3),
            rec(0, 0xf9f, &l(0)),
            rec(0, 0xfa0, &utf16("図書室のご案内")),
            persist(2),
        ]
        .concat(),
    );
    let size = rec(
        1,
        0x3e9,
        &[&l(4800)[..], &l(2700), &[0; 24], &w(first_number), &[0; 6]].concat(),
    );
    let mut bse = [0; 36];
    set(&mut bse, 28, 32);
    let group = rec(
        15,
        0x40b,
        &rec(15, 0xf000, &rec(31, 0xf001, &rec(98, 0xf007, &bse))),
    );
    let mut data = rec(15, 0x3e8, &[size, group, order].concat());
    let old = data.len();
    data.extend(binary_slide(&binary_box(&rec(0, 0xfa8, b"obsolete"))));
    let first = data.len();
    let mut atom = [0; 28];
    atom[20] = 1;
    atom[21] = 6;
    atom[23] = 2;
    let client = if animated_fill {
        rec(
            0,
            0xf011,
            &[
                rec(15, 0x1014, &rec(1, 0xff1, &atom)),
                rec(0, 0xbc1, &l(42)),
            ]
            .concat(),
        )
    } else {
        Vec::new()
    };
    let image = if animated_fill { 0x4186 } else { 0x4104 };
    let picture = rec(
        15,
        0xf004,
        &[
            rec(75 * 16 + 2, 0xf00a, &[l(35), l(0)].concat()),
            rec(0, 0xf010, &words(&[1200, 600, 1200, 1800])),
            rec(19, 0xf00b, &[&w(image)[..], &l(1)].concat()),
            client,
        ]
        .concat(),
    );
    data.extend(binary_slide(
        &[binary_box(&rec(0, 0xf9e, &l(0))), picture, extra.to_vec()].concat(),
    ));
    let prev = user_edit(&mut data, 0, 1, &[0, old, first]);
    let new = data.len();
    data.extend(binary_slide(&binary_box(
        &[&rec(0, 0xf9f, &l(4))[..], latest_text].concat(),
    )));
    let latest = user_edit(&mut data, prev, 2, &[new]);
    let mut user = [0; 24];
    set(&mut user, 0, 20);
    set(&mut user, 4, 0xe391c05f);
    set(&mut user, 8, latest);
    let mut file = cfb(&rec(0, 0xff6, &user), true, 512, "Current User");
    let mut pictures = vec![0; 32];
    pictures.extend(rec(0x6e00, 0xf01e, &[&[0; 17][..], PNG].concat()));
    for (entry, id, name, mut stream) in [
        (2, 4, "PowerPoint Document", data),
        (3, 12, "Pictures", pictures),
    ] {
        set(&mut file, 1024 + 128 * (entry - 1) + 72, entry);
        directory(&mut file[1024 + 128 * entry..], name, 2, id, 4096);
        for j in 0..8 {
            set(
                &mut file,
                512 + 4 * (id + j),
                if j == 7 { END } else { id + j + 1 },
            );
        }
        assert!(stream.len() <= 4096);
        stream.resize(4096, 0);
        file.extend(stream);
    }
    (file, latest)
}
#[test]
fn ppt_follows_latest_edit_and_resolves_outline_and_embedded_image() {
    let mut d = parse(crate::tests::fixture("slides.ppt", ppt().0));
    assert_eq!(d.pages.len(), 2);
    assert_eq!((d.w, d.h), (800., 450.));
    assert_eq!(d.pages[0].items[0].text, "図書室のご案内");
    let r = d.pages[0].items[0].rect;
    assert_eq!((r.x, r.y, r.w, r.h), (80., 40., 640., 100.));
    assert_eq!(d.pages[1].items[0].text, "OPEN\n13:00");
    assert_eq!(d.pictures.len(), 1);
    let mut v = view(&d);
    let pixels = render::offscreen_slides(&d, &v).unwrap();
    let pos = (840 * 250 + 150) * 4;
    assert_eq!(&pixels[pos..pos + 4], &[0, 0, 255, 255]);
    d.key(&mut v, VK_A, true);
    assert_eq!(
        String::from_utf16(&d.copy().unwrap()).unwrap(),
        "図書室のご案内\r\nOPEN\r\n13:00"
    );
}
#[test]
fn ppt_rejects_encryption_cycles_truncation_and_invalid_offsets() {
    let (f, edit) = ppt();
    let user = 2048;
    let base = 2560;
    let mut locked = f.clone();
    set(&mut locked, user + 12, 0xf3d1c4df);
    assert_eq!(package::parse(Cursor::new(locked)).err().unwrap(), LOCKED);
    for (p, value) in [
        (user + 16, 0xffffffff),
        (base + edit + 16, edit),
        (base + edit + 20, 0xffffffff),
        (base + edit + 24, 30),
        (base + 4, 0xfffffffe),
        (base + edit - 4, edit + 50),
    ] {
        let mut broken = f.clone();
        set(&mut broken, p, value);
        assert!(package::parse(Cursor::new(broken)).is_err());
    }
    assert!(package::parse(Cursor::new(&f[..f.len() - 100])).is_err());
}

#[test]
fn pptx_explicit_fill_beats_theme_and_single_line_fits() {
    let d = parse(pptx(
        r#"<sp><spPr><xfrm><off x="95250" y="95250"/><ext cx="6096000" cy="476250"/></xfrm>
        <solidFill><srgbClr val="195447"/></solidFill></spPr>
        <style><fillRef idx="3"><schemeClr val="accent1"/></fillRef></style>
        <txBody><p><r><rPr sz="5400"/><t>冬の読書会</t></r></p></txBody></sp>"#,
    ));
    assert_eq!(d.pages[0].items[0].fmt.fill, Some(0x195447));
    assert!(!d.pages[0].omitted);
}

#[test]
fn pptx_body_inherits_master_list_with_paragraph_override() {
    let deck = parse(pptx(
        r#"<sp><ph idx="1"/><txBody><p><r><t>本を選ぶ</t></r></p>
        <p><pPr><buNone/></pPr><r><t>自由参加</t></r></p></txBody></sp>"#,
    ));
    let body = &deck.pages[0].items[0];
    assert_eq!(body.text, "• 本を選ぶ\n自由参加");
    assert_eq!((body.rect.x, body.rect.y), (50., 150.));
    assert_eq!(body.fmt.style.font.size, Some(30.));
}

fn frame(content: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="9"/></p:nvGraphicFramePr>
      <p:xfrm><a:off x="952500" y="476250"/><a:ext cx="5715000" cy="3333750"/></p:xfrm>
      <a:graphic><a:graphicData>{content}</a:graphicData></a:graphic></p:graphicFrame>"#
    )
}
const GRAPH: &str = r#"<c:chart r:id="graph"/>"#;
const SMART: &str = r#"<dgm:relIds r:dm="dm" r:lo="lo"/>"#;
fn chart(kind: &str, extra: &str) -> String {
    format!(
        r#"<chartSpace><chart><title><tx><rich><p><r><t>月別の貸出</t></r></p></rich></tx></title>
      <plotArea><{kind}>{extra}<ser><tx><v>今年</v></tx>
      <cat><strRef><strCache><pt idx="1"><v>二月</v></pt><pt idx="0"><v>一月</v></pt></strCache></strRef></cat>
      <val><numRef><f>Sheet1!B1:B2</f><numCache><ptCount val="2"/><pt idx="1"><v>-10</v></pt><pt idx="0"><v>20</v></pt></numCache></numRef></val>
      </ser></{kind}></plotArea><legend/></chart></chartSpace>"#
    )
}

#[test]
fn columns_use_signed_cached_values_and_keep_labels_searchable() {
    let xml = chart("barChart", r#"<barDir val="col"/>"#);
    let mut d = parse(presentation(&frame(GRAPH), &xml, "", "", ""));
    let page = &d.pages[0];
    assert!(!page.omitted && page.items.iter().all(|s| s.object == 9));
    let bars = page
        .items
        .iter()
        .filter(|s| s.fmt.fill == Some(0x176375) && s.rect.w > 40.)
        .collect::<Vec<_>>();
    assert_eq!(bars.len(), 2);
    let (a, b) = (bars[0].rect, bars[1].rect);
    assert!(a.x < b.x && (a.y + a.h - b.y).abs() < 0.01 && (a.h - 2. * b.h).abs() < 0.01);
    let mut v = view(&d);
    d.find(&mut v, "二月", false);
    assert_eq!(String::from_utf16(&d.copy().unwrap()).unwrap(), "二月");
    d.key(&mut v, VK_A, true);
    let text = String::from_utf16(&d.copy().unwrap()).unwrap();
    assert!(text.contains("月別の貸出") && text.contains("今年") && !text.contains("Sheet1"));
}

#[test]
fn horizontal_bars_and_multiple_series_keep_their_own_colors() {
    let xml=chart("barChart",r#"<barDir val="bar"/>"#).replace("</barChart>",r#"<ser>
    <spPr><solidFill><srgbClr val="775599"/></solidFill></spPr>
    <val><numLit><pt idx="0"><v>15</v></pt><pt idx="1"><v>30</v></pt></numLit></val></ser></barChart>"#);
    let d = parse(presentation(&frame(GRAPH), &xml, "", "", ""));
    let bars = d.pages[0]
        .items
        .iter()
        .filter(|s| s.fmt.fill == Some(0x775599) && s.rect.h > 20.)
        .collect::<Vec<_>>();
    assert_eq!(bars.len(), 2);
    assert!(bars[0].rect.y > bars[1].rect.y && (bars[0].rect.w * 2. - bars[1].rect.w).abs() < 0.01);
}

#[test]
fn lines_areas_and_pies_paint_geometry_on_the_native_target() {
    for (kind, count) in [("lineChart", 1), ("areaChart", 1), ("pieChart", 2)] {
        let d = parse(presentation(&frame(GRAPH), &chart(kind, ""), "", "", ""));
        let paths = d.pages[0]
            .items
            .iter()
            .filter(|s| !s.path.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(paths.len(), count);
        assert_eq!(paths[0].stroke.is_some(), kind == "lineChart");
        let pixels = render::offscreen_slides(&d, &view(&d)).unwrap();
        let painted = pixels
            .chunks_exact(4)
            .filter(|p| p[..3] == [0x75, 0x63, 0x17])
            .count();
        assert!(
            painted > if kind == "lineChart" { 300 } else { 5000 },
            "{kind} {painted}"
        );
    }
}
#[test]
fn unsupported_missing_external_and_oversize_charts_preserve_the_rest() {
    let xml = chart("barChart", "");
    for (content, data) in [
        (r#"<chart r:id="remote"/>"#, xml.clone()),
        (GRAPH, chart("scatterChart", "")),
        (GRAPH, xml.replace(r#"idx="1""#, r#"idx="99999999""#)),
        (GRAPH, xml.replace("<numCache>", "<numCache><bad>")),
        (GRAPH, xml.replace("20", "NaN").replace("-10", "inf")),
    ] {
        let d = parse(presentation(&frame(content), &data, "", "", ""));
        assert!(d.pages[0].omitted && d.pages[0].items[0].text.contains("グラフ"));
        assert_eq!(d.pages[1].items[0].text, "図書室　閉館時刻");
    }
}

const DATA: &str = r#"<dgm:dataModel><dgm:ptLst>
  <pt modelId="2"><t><p><r><t>広報</t></r></p></t></pt>
  <pt modelId="1"><t><p><r><t>代表</t></r></p></t></pt>
  <pt modelId="3" type="node"><t><p><r><t>受付</t></r></p></t></pt>
  <pt modelId="4" type="pres"><t><p><r><t>duplicate</t></r></p></t></pt>
  </dgm:ptLst><cxnLst><cxn type="parOf" srcId="1" destId="2" srcOrd="1"/>
  <cxn srcId="1" destId="3" srcOrd="0"/></cxnLst></dgm:dataModel>"#;

#[test]
fn smartart_uses_hierarchy_and_sibling_order_without_presentation_duplicates() {
    let mut d = parse(crate::tests::fixture(
        "org.pptx",
        presentation(
            &frame(SMART),
            "",
            DATA,
            r#"<layoutDef uniqueId="urn:orgChart"/>"#,
            "",
        ),
    ));
    let items = &d.pages[0].items;
    assert_eq!(items.len(), 5);
    assert!(items[0].path.len() == 4 && items[1].path.len() == 4);
    assert!(items[2].rect.y < items[3].rect.y && items[3].rect.x < items[4].rect.x);
    let mut v = view(&d);
    d.key(&mut v, VK_A, true);
    assert!(
        String::from_utf16(&d.copy().unwrap())
            .unwrap()
            .starts_with("代表\r\n受付\r\n広報\r\n図書室")
    );
}
#[test]
fn process_list_and_cyclic_smartart_are_distinguished() {
    for (layout, n) in [("BasicProcess", 5), ("BasicBlockList", 3)] {
        let xml = format!(r#"<layoutDef uniqueId="{layout}"/>"#);
        let d = parse(presentation(&frame(SMART), "", DATA, &xml, ""));
        let items = &d.pages[0].items;
        assert_eq!(items.len(), n);
        assert_eq!(items[n - 1].rect.y == items[n - 2].rect.y, n == 5);
    }
    let cycle = DATA.replace("</cxnLst>", r#"<cxn srcId="3" destId="1"/></cxnLst>"#);
    let d = parse(presentation(&frame(SMART), "", &cycle, "", ""));
    assert!(d.pages[0].omitted && d.pages[0].items[0].text.contains("SmartArt"));
}

const RED: &str = r#"<sp><nvSpPr><cNvPr id="7"/></nvSpPr><spPr>
    <xfrm><off x="952500" y="952500"/><ext cx="952500" cy="952500"/></xfrm>
    <solidFill><srgbClr val="FF0000"/></solidFill></spPr></sp>"#;
fn animated(effects: &str) -> Deck {
    parse(animated_file(effects))
}
fn animated_file(effects: &str) -> Vec<u8> {
    let xml = format!(
        "<p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:childTnLst>{effects}</p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
    );
    presentation(RED, "", "", "", &xml)
}
fn pixel(d: &Deck, v: &View, x: usize, y: usize) -> [u8; 3] {
    let pixels = render::offscreen_slides(d, v).unwrap();
    let i = 4 * (840 * y + x);
    pixels[i..i + 3].try_into().unwrap()
}
#[test]
fn animation_is_opt_in_and_fade_uses_one_preset_including_the_helper_set() {
    let mut d = parse(crate::tests::fixture(
        "fade.pptx",
        animated_file(
            r#"<p:par><p:cTn presetClass="entr" presetID="10" nodeType="clickEffect">
      <stCondLst><cond delay="30"/></stCondLst><childTnLst>
      <set><cBhvr><cTn dur="1"/><tgtEl><spTgt spid="7"/></tgtEl></cBhvr><to><strVal val="visible"/></to></set>
      <animEffect transition="in" filter="fade"><cBhvr><cTn dur="600"/><tgtEl><spTgt spid="7"/></tgtEl></cBhvr></animEffect>
      </childTnLst></p:cTn></p:par>
      <set><cBhvr><cTn dur="1"/><tgtEl><spTgt spid="7"/></tgtEl></cBhvr><to><strVal val="hidden"/></to></set>"#,
        ),
    ));
    let mut v = view(&d);
    assert!(d.playback.is_none() && !d.tick());
    let fx = &d.pages[0].effects;
    assert_eq!((fx.len(), fx[0].start, fx[0].duration), (2, 190, 600));
    assert_eq!(pixel(&d, &v, 160, 160), [0, 0, 255]);
    assert!(d.play(&mut v));
    assert_eq!(pixel(&d, &v, 160, 160), [239, 250, 255]);
    d.playback.as_mut().unwrap().ms = 490;
    let [b, g, r] = pixel(&d, &v, 160, 160);
    assert!((115..=124).contains(&b) && (120..=130).contains(&g) && r == 255);
    d.playback.as_mut().unwrap().ms = 800;
    assert_eq!(pixel(&d, &v, 160, 160), [0, 0, 255]);
    let p = d.playback.as_mut().unwrap();
    p.ms = p.end;
    assert_eq!(pixel(&d, &v, 160, 160), [239, 250, 255]);
    d.key(&mut v, VK_ESCAPE, false);
    assert!(d.playback.is_none());
    assert_eq!(pixel(&d, &v, 160, 160), [0, 0, 255]);
    v.y.offset = v.y.edges[1];
    assert!(!d.play(&mut v));
}

#[test]
fn straight_motion_translates_the_image_and_ignores_unsupported_paths() {
    let mut d = animated(
        r#"<animMotion path="M 0 0 L 0.5 0 E"><cBhvr><cTn dur="500"/><tgtEl><spTgt spid="7"/></tgtEl></cBhvr></animMotion>
     <animMotion path="M 0 0 C 0 0 1 0 1 1 E"><spTgt spid="7"/></animMotion>
     <animMotion path="M 0 0 L inf 0 E"><spTgt spid="7"/></animMotion><animEffect filter="fade"><spTgt spid="99"/></animEffect>"#,
    );
    assert_eq!(d.pages[0].effects.len(), 1);
    let mut v = view(&d);
    assert!(d.play(&mut v));
    d.playback.as_mut().unwrap().ms = 410;
    assert_eq!(pixel(&d, &v, 160, 160), [239, 250, 255]);
    assert_eq!(pixel(&d, &v, 360, 160), [0, 0, 255]);
    d.find(&mut v, "図書室", false);
    assert!(d.playback.is_none() && !d.tick());
}
#[test]
fn fly_appear_disappear_and_effect_limits() {
    let d = animated(
        r#"<cTn presetClass="entr" presetID="2" presetSubtype="8"><anim><cBhvr><cTn dur="600"/><spTgt spid="7"/></cBhvr></anim></cTn>
    <cTn presetClass="exit" presetID="1"><spTgt spid="7"/></cTn>
    <cTn presetClass="entr" presetID="1"><spTgt spid="7"/></cTn>"#,
    );
    let p = &d.pages[0];
    assert_eq!(p.frame(7, 460), (1., -0.5, 0.));
    assert_eq!(p.frame(7, 930).0, 0.);
    assert_eq!(p.frame(7, 1100).0, 1.);
    let d = animated(
        &r#"<animEffect filter="fade"><cTn dur="4294967295"/><spTgt spid="7"/></animEffect>"#
            .repeat(140),
    );
    assert_eq!(d.pages[0].effects.len(), 128);
    assert_eq!(d.pages[0].effects[0].duration, 10000);
}
#[test]
fn ppt_plays_legacy_animation_on_a_saved_picture_fill() {
    let mut d = parse(binary_presentation(true).0);
    let p = &d.pages[0];
    assert_eq!(p.effects.len(), 2);
    assert_eq!(p.frame(35, 385).0, 0.5);
    assert_eq!(p.frame(35, 1500).0, 0.);
    let mut v = view(&d);
    assert_eq!(pixel(&d, &v, 150, 250), [0, 0, 255]);
    assert!(d.play(&mut v));
    assert_ne!(pixel(&d, &v, 150, 250), [0, 0, 255]);
}

#[test]
fn ole_preview_follows_only_an_internal_picture_relationship() {
    let content = r#"<p:oleObj r:id="unsafe"><p:pic><a:blip r:embed="pic"/></p:pic></p:oleObj>"#;
    let d = parse(pptx(&frame(content)));
    assert_eq!(d.pictures.len(), 1);
    assert_eq!(pixel(&d, &view(&d), 160, 160), [0, 0, 255]);
    let d = parse(pptx(&frame(
        &content.replace(r#"embed="pic""#, r#"embed="out""#),
    )));
    assert!(d.pictures.is_empty() && d.pages[0].omitted);
}

fn connector(kind: &str, transform: &str, guides: &str, pen: &str) -> String {
    format!(
        r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="12"/></p:nvCxnSpPr><p:spPr>
        <a:xfrm {transform}><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/></a:xfrm>
        <a:prstGeom prst="{kind}"><a:avLst>{guides}</a:avLst></a:prstGeom>{pen}</p:spPr>
        <p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style></p:cxnSp>"#
    )
}
fn xy(pt: windows_numerics::Vector2) -> (f32, f32) {
    (pt.X, pt.Y)
}
#[test]
fn pptx_elbows_obey_guides_reflection_stroke_and_arrow_direction() {
    let xml = connector(
        "bentConnector3",
        r#"flipV="1""#,
        r#"<gd name="adj1" fmla="val 25000"/>"#,
        r#"<a:ln w="38100"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:prstDash val="dashDot"/>
        <a:headEnd type="oval"/><a:tailEnd type="stealth" w="lg" len="lg"/></a:ln>"#,
    );
    let d = parse(pptx(&xml));
    let line = &d.pages[0].items[0];
    assert_eq!(
        (line.weight, line.dash, line.stroke),
        (4., 8, Some(0xff0000))
    );
    assert_eq!(line.path.len(), 4);
    assert_eq!(xy(line.path[1]), (150., 200.));
    assert_eq!(xy(line.path[2]), (150., 100.));
    assert_eq!(line.markers.len(), 2);
    let oval = &line.markers[0].points;
    assert_eq!(oval.len(), 24);
    assert!(oval.iter().any(|p| xy(*p) == (100., 200.)));
    assert_eq!(xy(line.markers[1].points[0]), (300., 100.));
    assert_eq!(xy(line.markers[1].points[1]), (280., 90.));
    let v = view(&d);
    assert_eq!(pixel(&d, &v, 310, 118), [0, 0, 255]);
    assert_eq!(pixel(&d, &v, 220, 168), [239, 250, 255]);
}
#[test]
fn theme_strokes_zero_height_lines_and_hidden_lines() {
    let visible = connector(
        "line",
        r#"flipH="true""#,
        "",
        r#"<ln><tailEnd type="triangle"/></ln>"#,
    )
    .replace(r#"cy="952500""#, r#"cy="0""#);
    let hidden = connector(
        "straightConnector1",
        "",
        "",
        r#"<ln><noFill/><tailEnd type="triangle"/></ln>"#,
    );
    let d = parse(pptx(&(visible + &hidden)));
    assert_eq!(d.pages[0].items.len(), 1);
    let line = &d.pages[0].items[0];
    assert_eq!((line.stroke, line.weight), (Some(0x176375), 3.));
    assert_eq!(xy(line.path[0]), (300., 100.));
    assert_eq!(xy(line.markers[0].points[0]), (100., 100.));
    let v = view(&d);
    assert_eq!(pixel(&d, &v, 127, 120), [0x75, 0x63, 0x17]);
    assert_eq!(pixel(&d, &v, 218, 168), [239, 250, 255]);
}
#[test]
fn connector_curve_uses_cubic_controls_and_the_tangents_at_both_ends() {
    let xml = connector(
        "curvedConnector3",
        "",
        "",
        r#"<ln><headEnd type="arrow"/><tailEnd type="diamond"/></ln>"#,
    );
    let d = parse(pptx(&xml));
    let s = &d.pages[0].items[0];
    assert!(s.cubic && s.markers[0].open);
    assert_eq!(s.path.len(), 7);
    assert_eq!(xy(s.path[1]), (150., 100.));
    assert_eq!(xy(s.path[3]), (200., 150.));
    assert_eq!(xy(s.path[5]), (250., 200.));
    assert_eq!(xy(s.markers[0].points[1]), (100., 100.));
    assert_eq!(xy(s.markers[1].points[0]), (300., 200.));
    let v = view(&d);
    assert_eq!(pixel(&d, &v, 219, 167), [0x75, 0x63, 0x17]);
    assert_eq!(pixel(&d, &v, 168, 142), [239, 250, 255]);
}
#[test]
fn pptx_group_flip_scales_a_rotated_connector_and_preserves_the_tip() {
    let line = connector(
        "bentConnector2",
        r#"rot="5400000""#,
        "",
        r#"<ln><tailEnd type="triangle"/></ln>"#,
    );
    let d = parse(pptx(&format!(
        r#"<grpSp><grpSpPr><xfrm flipH="1">
        <off x="0" y="0"/><ext cx="7620000" cy="3810000"/>
        <chOff x="0" y="0"/><chExt cx="3810000" cy="3810000"/></xfrm></grpSpPr>{line}</grpSp>"#
    )));
    let item = &d.pages[0].items[0];
    assert_eq!(xy(item.path[0]), (300., 50.));
    assert_eq!(xy(item.path[1]), (300., 250.));
    assert_eq!(xy(item.markers[0].points[0]), (500., 250.));
}
#[test]
fn pptx_connection_sites_resolve_forward_references_when_the_route_is_missing() {
    let mut xml = String::from(
        r#"<cxnSp><nvCxnSpPr><cNvCxnSpPr><stCxn id="10" idx="2"/><endCxn id="11" idx="2"/></cNvCxnSpPr></nvCxnSpPr>
        <spPr><prstGeom prst="bentConnector2"/><ln><tailEnd type="triangle"/></ln></spPr></cxnSp>"#,
    );
    for (id, kind, x, y) in [(10, "rect", 100, 50), (11, "ellipse", 350, 250)] {
        xml.push_str(&format!(r#"<sp><cNvPr id="{id}"/><spPr><xfrm><off x="{}" y="{}"/><ext cx="952500" cy="952500"/></xfrm>
        <prstGeom prst="{kind}"/><solidFill><srgbClr val="AAEEFF"/></solidFill></spPr></sp>"#,x*9525,y*9525));
    }
    let d = parse(pptx(&xml));
    let s = &d.pages[0].items[0];
    assert_eq!(xy(s.path[0]), (150., 150.));
    assert_eq!(xy(s.path[1]), (150., 300.));
    assert_eq!(xy(s.markers[0].points[0]), (350., 300.));
    let missing = parse(pptx(&xml.replace(r#"endCxn id="11""#, r#"endCxn id="99""#)));
    assert!(missing.pages[0].omitted && missing.pages[0].items[0].path.is_empty());
}
#[test]
fn pptx_arrows_and_flowchart_shapes_have_distinct_outlines_and_selectable_text() {
    for (name, count) in [
        ("flowChartDecision", 4),
        ("rtTriangle", 3),
        ("rightArrow", 7),
        ("leftRightArrow", 10),
        ("chevron", 6),
        ("hexagon", 6),
        ("star5", 10),
        ("roundRect", 36),
    ] {
        let xml = RED
            .replace(
                "<solidFill>",
                &format!(r#"<prstGeom prst="{name}"/><solidFill>"#),
            )
            .replace("</sp>", "<txBody><p><r><t>次</t></r></p></txBody></sp>");
        let mut d = parse(pptx(&xml));
        assert_eq!(d.pages[0].items[0].path.len(), count, "{name}");
        let mut v = view(&d);
        if name == "flowChartDecision" {
            assert_eq!(pixel(&d, &v, 125, 125), [239, 250, 255]);
            assert_eq!(pixel(&d, &v, 170, 147), [0, 0, 255]);
        }
        d.find(&mut v, "次", false);
        assert_eq!(String::from_utf16(&d.copy().unwrap()).unwrap(), "次");
    }
}
#[test]
fn pptx_multi_bend_connectors_and_bad_adjustments_stay_bounded() {
    for n in 2..=5 {
        for prefix in ["bent", "curved"] {
            let xml = connector(
                &format!("{prefix}Connector{n}"),
                "",
                r#"<gd name="adj1" fmla="val 25000"/><gd name="adj2" fmla="val -20000"/><gd name="adj3" fmla="val 75000"/>"#,
                "",
            );
            let d = parse(pptx(&xml));
            let s = &d.pages[0].items[0];
            assert_eq!(
                s.path.len(),
                if prefix == "bent" {
                    n + 1
                } else {
                    3 * (n - 1) + 1
                }
            );
            assert_eq!(xy(s.path[0]), (100., 100.));
            assert_eq!(xy(*s.path.last().unwrap()), (300., 200.));
        }
    }
    let xml = connector(
        "bentConnector3",
        "",
        "<gd name=\"adj1\" fmla=\"val 2147483647\"/>",
        "<ln w=\"9223372036854775807\"/>",
    );
    let d = parse(pptx(&xml));
    let s = &d.pages[0].items[0];
    assert!(s.weight <= 96. && s.path[1].X <= 12900.);
}

fn legacy_shape(kind: usize, flags: usize, props: &[(usize, usize)]) -> Vec<u8> {
    let mut opt = Vec::new();
    for &(id, value) in props {
        opt.extend(w(id));
        opt.extend(l(value));
    }
    rec(
        15,
        0xf004,
        &[
            rec(kind * 16 + 2, 0xf00a, &[l(60), l(flags)].concat()),
            rec(0, 0xf010, &words(&[1080, 1500, 3540, 2100])),
            rec(props.len() * 16 + 3, 0xf00b, &opt),
        ]
        .concat(),
    )
}
fn office_art_points(kind: usize, flags: usize, adjust: &[usize]) -> Vec<(f32, f32)> {
    let mut props = vec![(0x181, 0x112233)];
    props.extend(adjust.iter().enumerate().map(|(i, &a)| (0x147 + i, a)));
    let d = parse(binary_with_shapes(false, &legacy_shape(kind, flags, &props)).0);
    d.pages[0]
        .items
        .last()
        .unwrap()
        .path
        .iter()
        .map(|p| ((p.X - 250.) / 340., (p.Y - 180.) / 170.))
        .collect()
}
#[test]
fn pptx_short_side_adjustments_use_the_correct_limit_for_each_shape() {
    let points = |name: &str, value: Option<i32>, tall: bool| {
        let gd = value
            .map(|v| format!(r#"<avLst><gd name="adj" fmla="val {v}"/></avLst>"#))
            .unwrap_or_default();
        let geom = format!(r#"<prstGeom prst="{name}">{gd}</prstGeom></spPr>"#);
        let mut xml = BOX_LABEL.replace("</spPr>", &geom);
        if tall {
            xml = xml.replace(
                r#"cx="3810000" cy="1143000""#,
                r#"cx="1143000" cy="3810000""#,
            );
        }
        let d = parse(pptx(&xml));
        d.pages[0].items[0]
            .path
            .iter()
            .copied()
            .map(xy)
            .collect::<Vec<_>>()
    };
    let cross = points("plus", None, false);
    assert_eq!(cross[0], (130., 100.));
    assert_eq!(cross[2], (470., 130.));
    assert_eq!(points("plus", None, true)[2], (190., 130.));
    let wide = |name| points(name, Some(200000), false);
    assert_eq!(wide("chevron")[5], (340., 160.));
    assert_eq!(wide("homePlate")[1], (260., 100.));
    assert_eq!(wide("parallelogram")[0], (340., 100.));
    assert_eq!(wide("hexagon")[1], (300., 100.));
    assert_eq!(wide("trapezoid")[0], (300., 100.));
    assert_eq!(wide("octagon")[1], (160., 100.));
    assert_eq!(
        points("parallelogram", Some(500000), false)[0],
        (500., 100.)
    );
    assert_eq!(office_art_points(11, 0, &[5400])[2], (0.75, 0.25));
}
#[test]
fn flowchart_symbols_keep_their_fixed_outline_on_wide_slides() {
    for (name, idx, want) in [
        ("flowChartInputOutput", 0, 180.),
        ("flowChartPreparation", 1, 180.),
        ("flowChartTerminator", 0, 500. - 400. * 3475. / 21600.),
    ] {
        let xml = BOX_LABEL.replace("<spPr>", &format!(r#"<spPr><prstGeom prst="{name}"/>"#));
        let d = parse(pptx(&xml));
        assert!(
            (d.pages[0].items[0].path[idx].X - want).abs() < 0.001,
            "{name}"
        );
    }
    for (kind, idx, want) in [(111, 0, 4230.), (117, 1, 4350.), (116, 0, 18130.)] {
        assert!(
            (office_art_points(kind, 0, &[])[idx].0 - want / 21600.).abs() < 0.00001,
            "{kind}"
        );
    }
}

#[test]
fn ppt_officeart_trapezoid_has_the_wide_edge_on_top_before_flips() {
    assert_eq!(
        office_art_points(8, 0, &[]),
        [(0., 0.), (1., 0.), (0.75, 1.), (0.25, 1.)]
    );
    assert_eq!(
        office_art_points(8, 0x80, &[2700]),
        [(0., 1.), (1., 1.), (0.875, 0.), (0.125, 0.)]
    );
    let xml = BOX_LABEL.replace("<spPr>", r#"<spPr><prstGeom prst="trapezoid"/>"#);
    let d = parse(pptx(&xml));
    let p = &d.pages[0].items[0].path;
    assert_eq!(xy(p[0]), (130., 100.));
    assert_eq!(xy(p[2]), (500., 220.));
}
#[test]
fn ppt_officeart_adjustments_follow_each_arrow_and_polygon_coordinate_system() {
    for (kind, a, b, start, shoulder) in [
        (13, 16200, 2700, (0., 0.125), (0.75, 0.125)),
        (66, 5400, 2700, (1., 0.125), (0.25, 0.125)),
        (67, 16200, 2700, (0.125, 0.), (0.125, 0.75)),
        (68, 5400, 2700, (0.125, 1.), (0.125, 0.25)),
        (69, 2700, 5400, (0.125, 0.25), (0.875, 0.25)),
        (70, 5400, 2700, (0.25, 0.125), (0.25, 0.875)),
    ] {
        let p = office_art_points(kind, 0, &[a, b]);
        assert_eq!((p[0], p[1]), (start, shoulder), "kind {kind}");
    }
    assert_eq!(office_art_points(13, 0x40, &[])[1], (0.25, 0.25));
    assert_eq!(office_art_points(7, 0, &[8100])[0], (0.375, 0.));
    assert_eq!(office_art_points(9, 0, &[8100])[1], (0.375, 0.));
    assert_eq!(office_art_points(10, 0, &[8100])[0], (0., 0.375));
    assert_eq!(office_art_points(15, 0, &[13500])[1], (0.625, 0.));
    assert_eq!(office_art_points(55, 0, &[13500])[5], (0.375, 0.5));
}

#[test]
fn ppt_officeart_elbow_mirrors_both_axes_and_preserves_ends_and_line_style() {
    let shape = legacy_shape(
        34,
        0x1c0,
        &[
            (0x147, 5400),
            (0x1c0, 0x2277bb),
            (0x1cb, 38100),
            (0x1ce, 6),
            (0x1d0, 5),
            (0x1d1, 1),
            (0x1d4, 2),
            (0x1d5, 2),
        ],
    );
    let d = parse(binary_with_shapes(false, &shape).0);
    let s = d.pages[0].items.last().unwrap();
    assert_eq!((s.weight, s.dash, s.stroke), (4., 6, Some(0xbb7722)));
    assert_eq!(xy(s.path[0]), (590., 350.));
    assert_eq!(xy(s.path[1]), (505., 350.));
    assert_eq!(xy(s.path[2]), (505., 180.));
    assert!(s.markers[0].open);
    assert_eq!(xy(s.markers[1].points[0]), (250., 180.));
    assert_eq!(xy(s.markers[1].points[1]), (270., 190.));
    assert_eq!(pixel(&d, &view(&d), 282, 201), [0x22, 0x77, 0xbb]);
}
#[test]
fn ppt_palette_and_system_rgb_keep_colors_for_background_fill_and_connectors() {
    for flag in [0x02000000, 0x04000000] {
        let shapes = [
            legacy_shape(1, 0x400, &[(0x181, flag | 0x502814)]),
            legacy_shape(1, 0, &[(0x181, flag | 0x332211)]),
            legacy_shape(34, 0x100, &[(0x1c0, flag | 0x0000ff), (0x1cb, 38100)]),
        ]
        .concat();
        let d = parse(binary_with_shapes(false, &shapes).0);
        let p = &d.pages[0];
        assert_eq!(p.bg, Some(0x142850));
        assert_eq!(p.items[2].fmt.fill, Some(0x112233));
        assert_eq!(p.items[3].stroke, Some(0xff0000));
        let v = view(&d);
        assert_eq!(pixel(&d, &v, 610, 420), [0x50, 0x28, 0x14]);
        assert_eq!(pixel(&d, &v, 370, 255), [0x33, 0x22, 0x11]);
        assert_eq!(pixel(&d, &v, 440, 255), [0, 0, 255]);
    }
    for flag in [0x01000000, 0x10000000] {
        let shape = legacy_shape(1, 0, &[(0x181, flag | 1)]);
        let d = parse(binary_with_shapes(false, &shape).0);
        assert_eq!(d.pages[0].items.last().unwrap().fmt.fill, None);
    }
}

#[test]
fn ppt_officeart_curves_arrows_and_disabled_lines() {
    let shapes = [
        legacy_shape(38, 0x100, &[(0x1d1, 2)]),
        legacy_shape(66, 0, &[(0x181, 0x442211)]),
        legacy_shape(110, 0, &[(0x181, 0xffeecc)]),
        legacy_shape(20, 0, &[(0x1ff, 0x80000)]),
    ]
    .concat();
    let d = parse(binary_with_shapes(false, &shapes).0);
    let items = &d.pages[0].items;
    assert_eq!(items.len(), 5);
    assert!(items[2].cubic && items[2].path.len() == 7);
    assert_eq!(items[2].markers[0].points.len(), 4);
    assert_eq!(xy(items[3].path[3]), (250., 265.));
    assert_eq!(items[4].path.len(), 4);
    assert_eq!(pixel(&d, &view(&d), 440, 283), [0xff, 0xee, 0xcc]);
}

const BOX_LABEL: &str = r#"<sp><cNvPr id="9"/><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm>
        <solidFill><srgbClr val="FFFFFF"/></solidFill></spPr>
        <txBody><bodyPr anchor="ctr"/><p><pPr algn="ctr"/><r><rPr sz="2400"><solidFill><srgbClr val="182849"/></solidFill></rPr>
        <t>予約を受け付けました</t></r></p></txBody></sp>"#;
const BOX_FRONT: &str = r#"<sp><cNvPr id="2"/><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm>
        <solidFill><srgbClr val="FFFFFF"><alpha val="0"/></srgbClr></solidFill>
        <ln w="28575"><solidFill><srgbClr val="008080"/></solidFill></ln></spPr></sp>"#;

fn run_ink(d: &Deck, item: &crate::slides::Shape) -> Option<u32> {
    render::TextInk::slide(item, &d.pages[0]).explicit(item.fmt.runs[0].font.color)
}
fn box_ink(d: &Deck, v: &View) -> u8 {
    let pixels = render::offscreen_slides(d, v).unwrap();
    // Inset the measured rectangle so the foreground border is excluded.
    pixels
        .chunks_exact(840 * 4)
        .skip(124)
        .take(107)
        .flat_map(|row| row.chunks_exact(4).skip(124).take(392))
        .map(|px| px[2])
        .min()
        .unwrap()
}
#[test]
fn pptx_text_is_above_its_own_fill_and_occluded_only_by_visible_foreground_paint() {
    let (label, front) = (BOX_LABEL, BOX_FRONT);
    let darkest = |xml: &str| {
        let d = parse(pptx(xml));
        box_ink(&d, &view(&d))
    };
    let visible = darkest(label);
    assert!(visible < 60);
    let opaque = front.replace(r#"<alpha val="0"/>"#, "");
    assert_eq!(darkest(&format!("{opaque}{label}")), visible);
    assert_eq!(darkest(&format!("{label}{opaque}")), 255);
    assert_eq!(darkest(&format!("{label}{front}")), visible);
    let half = front.replace(r#"alpha val="0""#, r#"alpha val="50000""#);
    assert!((130..=160).contains(&darkest(&format!("{label}{half}"))));
    let hidden = opaque.replace(r#"id="2""#, r#"id="2" hidden="1""#);
    assert_eq!(darkest(&format!("{label}{hidden}")), visible);
}
#[test]
fn slide_single_selection_reveals_covered_text_without_reordering_the_slide() {
    // A white run on a dark shape must become readable on the selection background too.
    let label = BOX_LABEL
        .replace("FFFFFF", "142850")
        .replace("182849", "FFFFFF");
    let cover = BOX_FRONT.replace(r#"<alpha val="0"/>"#, "");
    let mut d = parse(pptx(&format!("{label}{cover}")));
    let mut v = view(&d);
    assert_eq!(box_ink(&d, &v), 255);
    d.mouse(&mut v, 320., 178., true);
    assert_eq!(
        String::from_utf16(&d.copy().unwrap()).unwrap(),
        "予約を受け付けました"
    );
    assert!(box_ink(&d, &v) < 60);
    d.key(&mut v, VK_ESCAPE, false);
    assert_eq!(box_ink(&d, &v), 255);
    d.find(&mut v, "予約", false);
    assert!(box_ink(&d, &v) < 60);
    d.key(&mut v, VK_A, true);
    assert_eq!(box_ink(&d, &v), 255);
    assert_eq!(d.pages[0].items[0].fmt.runs[0].font.color, Some(0xffffff));
}
#[test]
fn pptx_text_uses_adjusted_glyph_fill_and_ignores_white_decoration() {
    for (paint, color) in [
        (
            r#"<srgbClr val="FFFFFF"><lumMod val="15000"/></srgbClr>"#,
            0x262626,
        ),
        (
            r#"<schemeClr val="dk1"><lumMod val="0"/><lumOff val="20%"/></schemeClr>"#,
            0x333333,
        ),
        (
            r#"<srgbClr val="0080FF"><lumMod val="50000"/></srgbClr>"#,
            0x004080,
        ),
        (
            r#"<sysClr lastClr="ABCDEF"><shade val="0"/></sysClr>"#,
            0x000000,
        ),
    ] {
        let xml = BOX_LABEL
            .replace(r#"<srgbClr val="182849"/>"#, paint)
            .replace(
                "</rPr>",
                r#"<highlight><srgbClr val="FFFFFF"/></highlight>
                <uFill><solidFill><schemeClr val="lt1"/></solidFill></uFill></rPr>"#,
            );
        let d = parse(pptx(&xml));
        assert_eq!(d.pages[0].items[0].fmt.runs[0].font.color, Some(color));
        assert!(box_ink(&d, &view(&d)) < 80);
    }
}
#[test]
fn pptx_slide_color_map_applies_before_the_tree_and_does_not_leak() {
    let xml = BOX_LABEL.replace(r#"<srgbClr val="182849"/>"#, r#"<schemeClr val="tx2"/>"#);
    let mapped = parse(presentation(
        &xml,
        "",
        "",
        "",
        r#"<p:clrMapOvr><a:overrideClrMapping tx2="accent1" accent1="lt1"/></p:clrMapOvr>"#,
    ));
    let plain = parse(pptx(&xml));
    let master = parse(presentation(
        &xml,
        "",
        "",
        "",
        r#"<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"#,
    ));
    assert_eq!(
        master.pages[0].items[0].fmt.runs[0].font.color,
        Some(0xed7d31)
    );
    assert_eq!(
        mapped.pages[1].items[0].fmt.style.font.color,
        Some(0x15324c)
    );
    assert_eq!(
        mapped.pages[0].items[0].fmt.runs[0].font.color,
        Some(0x176375)
    );
    assert_eq!(
        plain.pages[0].items[0].fmt.runs[0].font.color,
        Some(0x15324c)
    );
}
#[test]
fn pptx_placeholder_inherits_dark_background_unless_the_slide_overrides_it() {
    for (fill, expected, alpha) in [
        ("", Some(0x176375), 0.15),
        ("<noFill/>", None, 0.),
        (
            r#"<solidFill><srgbClr val="301977"/></solidFill>"#,
            Some(0x301977),
            0.,
        ),
    ] {
        let xml = BOX_LABEL
            .replace(r#"<cNvPr id="9"/>"#, r#"<ph idx="7"/>"#)
            .replace(r#"<solidFill><srgbClr val="FFFFFF"/></solidFill>"#, fill)
            .replace("182849", "FFFFFF");
        let d = parse(pptx(&xml));
        let s = &d.pages[0].items[0];
        assert_eq!(s.fmt.fill, expected);
        assert!((s.fill_transparency - alpha).abs() < 0.001);
        assert_eq!(run_ink(&d, s), expected.map(|_| 0xffffff));
    }
}
#[test]
fn pptx_pale_ink_on_plain_white_uses_dark_fallback_but_keeps_white_on_dark_or_photo() {
    let white = BOX_LABEL.replace("182849", "FFFFFF");
    let inherited = BOX_LABEL
        .replace(r#"<solidFill><srgbClr val="182849"/></solidFill>"#, "")
        .replace(
            "<txBody>",
            r#"<style><fontRef idx="minor"><schemeClr val="lt1"/></fontRef></style><txBody>"#,
        );
    let clear = white.replacen(
        r#"<solidFill><srgbClr val="FFFFFF"/></solidFill>"#,
        "<noFill/>",
        1,
    );
    for xml in [&white, &inherited, &clear] {
        let d = parse(pptx(xml));
        assert!(box_ink(&d, &view(&d)) < 60);
    }
    let dark = white.replacen("FFFFFF", "123456", 1);
    let photo = r#"<pic><blipFill><blip r:embed="pic"/></blipFill><spPr><xfrm>
        <off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm></spPr></pic>"#;
    for xml in [format!("{dark}{clear}"), format!("{photo}{clear}"), dark] {
        let d = parse(pptx(&xml));
        let label = d.pages[0].items.last().unwrap();
        assert_eq!(label.fmt.runs[0].font.color, Some(0xffffff));
    }
}
#[test]
fn pptx_translucent_shapes_inside_groups_keep_their_borders_opaque() {
    for kind in ["rect", "ellipse", "diamond"] {
        let overlay = format!(
            r#"<sp><spPr><xfrm><off x="952500" y="952500"/><ext cx="952500" cy="952500"/></xfrm>
        <prstGeom prst="{kind}"/><solidFill><schemeClr val="accent1"><alpha val="50%"/><alphaMod val="50000"/><alphaOff val="25000"/></schemeClr></solidFill>
        <ln w="38100"><solidFill><srgbClr val="000000"/></solidFill></ln></spPr></sp>"#
        );
        let d = parse(pptx(&format!("<grpSp>{RED}{overlay}</grpSp>")));
        let v = view(&d);
        let [b, g, r] = pixel(&d, &v, 170, 168);
        assert!(
            (57..=60).contains(&b) && (48..=51).contains(&g) && (138..=141).contains(&r),
            "{kind}"
        );
        assert_eq!(pixel(&d, &v, 170, 118), [0, 0, 0]);
    }
}
#[test]
fn pptx_hidden_group_does_not_cover_visible_siblings_or_leak_into_copy() {
    let xml = format!(
        r#"<grpSp><grpSpPr><xfrm><off x="0" y="0"/><ext cx="3810000" cy="3810000"/><chOff x="0" y="0"/><chExt cx="3810000" cy="3810000"/></xfrm></grpSpPr>
       {RED}<grpSp><nvGrpSpPr><cNvPr hidden="true"/></nvGrpSpPr><grpSp>{}<sp><txBody><p><r><t>非表示</t></r></p></txBody></sp></grpSp></grpSp>
       <sp><txBody><p><r><t>表示中</t></r></p></txBody></sp></grpSp>"#,
        RED.replace("FF0000", "FFFFFF")
    );
    let mut d = parse(pptx(&xml));
    let mut v = view(&d);
    assert_eq!(d.pages[0].items.len(), 2);
    assert_eq!(pixel(&d, &v, 160, 170), [0, 0, 255]);
    d.key(&mut v, VK_A, true);
    let text = String::from_utf16(&d.copy().unwrap()).unwrap();
    assert!(text.contains("表示中") && !text.contains("非表示"));
}
#[test]
fn ppt_officeart_foreground_opacity_and_visibility_preserve_z_order() {
    for (opacity, visibility, expected) in [
        (0, 0, 0),
        (32768, 0, 128),
        (65536, 0, 255),
        (65536, 2, 255),
        (65536, 0x20002, 0),
    ] {
        let shapes = [
            legacy_shape(1, 0, &[(0x181, 0x0000ff)]),
            legacy_shape(
                1,
                0,
                &[(0x181, 0xffffff), (0x182, opacity), (0x3bf, visibility)],
            ),
        ]
        .concat();
        let d = parse(binary_with_shapes(false, &shapes).0);
        assert_eq!(pixel(&d, &view(&d), 390, 244), [expected, expected, 255]);
    }
}

#[test]
fn chart_category_dates_use_cached_format_and_date_system() {
    let cache = chart("barChart", r#"<barDir val="col"/>"#)
        .replace(
            "<strRef><strCache>",
            "<numRef><numCache><formatCode>yyyy/m/d</formatCode>",
        )
        .replace("</strCache></strRef>", "</numCache></numRef>")
        .replace("一月", "45292")
        .replace("二月", "45323");
    for (xml, want) in [
        (cache.clone(), "2024/1/1"),
        (
            cache
                .replace("<chartSpace>", r#"<chartSpace><date1904 val="1"/>"#)
                .replace("45292", "1"),
            "1904/1/2",
        ),
        (
            cache.replace(
                "</plotArea>",
                r#"<dateAx><numFmt formatCode="m/d" sourceLinked="0"/></dateAx><catAx><numFmt formatCode="yyyy" sourceLinked="0"/></catAx></plotArea>"#,
            ),
            "1/1",
        ),
    ] {
        let bytes = presentation(&frame(GRAPH), &xml, "", "", "");
        let d = parse(if want == "2024/1/1" {
            crate::tests::fixture("chart.pptx", bytes)
        } else {
            bytes
        });
        assert!(d.pages[0].items.iter().any(|s| s.text == want), "{want}");
    }
}

#[test]
fn paragraph_builds_keep_visible_lines_until_an_exit() {
    let step = |i, transition: &str| {
        format!(
            r#"<animEffect transition="{transition}" filter="fade"><cBhvr><cTn dur="600"/><tgtEl>
        <spTgt spid="7"><txEl><pRg st="{i}" end="{i}"/></txEl></spTgt></tgtEl></cBhvr></animEffect>"#
        )
    };
    let steps: String = (0..3).map(|i| step(i, "in")).collect();
    let d = animated(&steps);
    assert_eq!(d.pages[0].effects.len(), 1);
    assert_eq!(d.pages[0].frame(7, 920).0, 1.);
    let d = animated(&format!("{steps}{}{}", step(0, "out"), step(0, "in")));
    assert_eq!(d.pages[0].effects.len(), 3);
    assert!(d.pages[0].effects[1].out && !d.pages[0].effects[2].out);
}

const MASTER: &str = "ppt/slideMasters/m.xml";
const LAYOUT: &str = "ppt/slideLayouts/one.xml";
const SLIDE: &str = "ppt/slides/slide3.xml";
fn themed(parts: &[(&str, &str)]) -> Deck {
    parse(with_parts("", "", "", "", "", parts))
}

fn text_margins(s: &crate::slides::Shape) -> (f64, f64) {
    let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
    unsafe { s.layout.as_ref().unwrap().GetMetrics(&mut m).unwrap() };
    (s.dy, s.rect.h - s.dy - f64::from(m.height))
}

#[test]
fn pptx_center_title_respects_slide_layout_and_master_alignments() {
    use crate::word::Align;
    let master = r#"<sldMaster><spTree><sp><ph type="title"/></sp></spTree><txStyles><titleStyle><lvl1pPr algn="r"/></titleStyle></txStyles></sldMaster>"#;
    let layout = r#"<sldLayout><spTree><sp><ph type="ctrTitle"/><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm></spPr>
        <txBody><bodyPr anchor="b"/><lstStyle><lvl1pPr algn="l"/></lstStyle></txBody></sp></spTree></sldLayout>"#;
    let slide = r#"<sld><spTree><sp><ph type="ctrTitle"/><txBody><bodyPr/><p><r><t>Cover</t></r></p></txBody></sp></spTree></sld>"#;
    let deck = |m: &str, l: &str, s: &str| themed(&[(MASTER, m), (LAYOUT, l), (SLIDE, s)]);
    let d = deck(master, layout, slide);
    let s = &d.pages[0].items[0];
    assert!(matches!(s.fmt.style.align, Some(Align::Left)));
    let (top, bottom) = text_margins(s);
    assert!(top > bottom && (bottom - 5.).abs() < 0.01);
    let aligned = slide.replace("<bodyPr/><p>", r#"<bodyPr anchor="t"/><p><pPr algn="r"/>"#);
    let d = deck(master, layout, &aligned);
    let s = &d.pages[0].items[0];
    assert!(matches!(s.fmt.style.align, Some(Align::Right)));
    assert_eq!(s.dy, 5.);
    let implicit = layout.replace(r#" algn="l""#, "");
    for m in [
        master.to_string(),
        master.replace(r#"<sp><ph type="title"/></sp>"#, ""),
    ] {
        let d = deck(&m, &implicit, slide);
        assert!(matches!(
            d.pages[0].items[0].fmt.style.align,
            Some(Align::Right)
        ));
    }
    let d = deck("<sldMaster/>", &implicit, slide);
    assert!(matches!(
        d.pages[0].items[0].fmt.style.align,
        Some(Align::Center)
    ));
}
#[test]
fn bottom_anchor_keeps_the_text_above_the_lower_edge_in_both_formats() {
    let d = parse(pptx(&BOX_LABEL.replace(r#"anchor="ctr""#, r#"anchor="b""#)));
    let (top, bottom) = text_margins(&d.pages[0].items[0]);
    assert!(top > bottom && (bottom - 5.).abs() < 0.01);
    for (anchor, kind) in [(2, 4), (5, 0), (7, 4), (9, 0), (0, 0), (1, 4), (4, 0)] {
        let shape = legacy_shape(202, 0, &[(0x87, anchor)]);
        let tx = rec(
            0,
            0xf00d,
            &[rec(0, 0xf9f, &l(kind)), rec(0, 0xfa8, b"Text")].concat(),
        );
        let extra = rec(15, 0xf004, &[&shape[8..], &tx].concat());
        let d = parse(binary_with_shapes(false, &extra).0);
        let (top, bottom) = text_margins(d.pages[0].items.last().unwrap());
        match anchor {
            0 => assert_eq!(top, 5.),
            1 | 4 => assert!((top - bottom).abs() < 0.01),
            _ => assert!(top > bottom && (bottom - 5.).abs() < 0.01),
        }
    }
}

#[test]
fn stars_and_pentagons_reach_all_four_sides_of_their_frames() {
    let check = |p: &[(f32, f32)]| {
        for i in [0., 1.] {
            assert!(p.iter().any(|&(x, _)| (x - i).abs() < 0.00001));
            assert!(p.iter().any(|&(_, y)| (y - i).abs() < 0.00001));
        }
    };
    for (name, kind) in [("star5", 12), ("pentagon", 56)] {
        let xml = BOX_LABEL.replace("<spPr>", &format!(r#"<spPr><prstGeom prst="{name}"/>"#));
        let d = parse(pptx(&xml));
        let pts: Vec<_> = d.pages[0].items[0]
            .path
            .iter()
            .map(|v| ((v.X - 100.) / 400., (v.Y - 100.) / 120.))
            .collect();
        check(&pts);
        check(&office_art_points(kind, 0, &[]));
        assert!((pts[pts.len() / 5].1 - 0.381966).abs() < 0.00001);
    }
}

#[test]
fn pptx_graphic_data_cannot_replace_its_outer_transform_or_lose_other_slides() {
    let preview = frame(
        r#"<zmPr><blipFill><blip r:embed="pic"/></blipFill><cNvPr id="33" hidden="1"/>
        <spPr><xfrm rot="3600000"><off x="0" y="0"/><ext cx="100" cy="100"/></xfrm>
        <prstGeom prst="diamond"/></spPr></zmPr>"#,
    )
    .replace("<p:xfrm>", r#"<p:xfrm rot="1800000">"#);
    let d = parse(pptx(&preview));
    let s = &d.pages[0].items[0];
    assert_eq!(
        (s.rect.x, s.rect.y, s.rect.w, s.rect.h),
        (100., 50., 600., 350.)
    );
    assert!(s.image.is_some());
    assert_eq!((s.object, s.transform.degrees), (9, 30.));
    for xml in [
        r#"<lc:lockedCanvas><a:sp/><a:pic/></lc:lockedCanvas>"#,
        r#"<other><a:grpSp><a:sp/></a:grpSp></other>"#,
    ] {
        let d = parse(pptx(&frame(xml)));
        assert_eq!(d.pages[0].items.len(), 1);
        assert!(d.pages[0].omitted);
        assert_eq!(d.pages[0].items[0].text, "図表（未表示）");
        assert!(d.pages[1].items.iter().any(|s| s.text.contains("閉館時刻")));
    }
}
#[test]
fn pptx_master_text_styles_apply_without_placeholder_shapes() {
    let master = r#"<sldMaster><txStyles><titleStyle><lvl1pPr algn="r"><defRPr sz="4400" b="0"><solidFill><srgbClr val="FFC000"/></solidFill></defRPr></lvl1pPr></titleStyle>
       <bodyStyle><lvl1pPr><buChar char="*"/><defRPr sz="1700"><solidFill><srgbClr val="225577"/></solidFill></defRPr></lvl1pPr></bodyStyle></txStyles></sldMaster>"#;
    let slide = r#"<sld><spTree><sp><ph type="ctrTitle"/><txBody><p><r><t>Title</t></r></p></txBody></sp><sp><ph type="body" idx="1"/><txBody><p><r><t>Body</t></r></p></txBody></sp></spTree></sld>"#;
    let d = themed(&[(MASTER, master), (SLIDE, slide)]);
    let title = &d.pages[0].items[0].fmt.style;
    assert!(matches!(title.align, Some(crate::word::Align::Right)));
    assert_eq!(title.font.bold, Some(false));
    assert_eq!(title.font.color, Some(0xffc000));
    assert!((title.font.size.unwrap() - 58.66667).abs() < 0.01);
    let body = &d.pages[0].items[1];
    assert_eq!(body.text, "• Body");
    assert_eq!(body.fmt.style.font.color, Some(0x225577));
    assert!((body.fmt.style.font.size.unwrap() - 22.66667).abs() < 0.01);
    let no_bullets = master.replace(
        "<sldMaster>",
        r#"<sldMaster><spTree><sp><ph type="body"/>
        <txBody><lstStyle><lvl1pPr><buNone/></lvl1pPr></lstStyle></txBody></sp></spTree>"#,
    );
    let d = themed(&[(MASTER, &no_bullets), (SLIDE, slide)]);
    assert_eq!(d.pages[0].items[1].text, "Body");
}
#[test]
fn pptx_slide_numbers_resolve_in_shared_layers_and_preserve_utf16_styles() {
    let presentation = r#"<presentation firstSlideNum="9"><sldIdLst><sldId r:id="first"/><sldId r:id="next"/></sldIdLst><sldSz cx="7620000" cy="4286250"/></presentation>"#;
    let field = r#"<r><t>📖</t></r><fld type="slidenum"><rPr b="1"/><t>‹#›</t></fld><r><rPr i="1"/><t> / </t></r><fld type="slidenum"/>"#;
    let label = BOX_LABEL.replace(
        &BOX_LABEL[BOX_LABEL.find("<r>").unwrap()..BOX_LABEL.find("</p>").unwrap()],
        field,
    );
    let master = format!("<sldMaster><spTree>{label}</spTree></sldMaster>");
    let layout = format!(
        r#"<sldLayout><spTree>{}</spTree></sldLayout>"#,
        label.replace("y=\"952500\"", "y=\"2190750\"")
    );
    let slide = format!(
        r#"<sld><spTree>{}</spTree></sld>"#,
        label.replace("y=\"952500\"", "y=\"3429000\"")
    );
    let d = themed(&[
        ("ppt/presentation.xml", presentation),
        (MASTER, &master),
        (LAYOUT, &layout),
        (SLIDE, &slide),
    ]);
    assert_eq!(d.pages[0].items[0].text, "📖9 / 9");
    for (i, p) in d.pages.iter().enumerate() {
        assert_eq!(p.numbered.len(), 2);
        for label in &p.numbered {
            assert_eq!(label.text, if i == 0 { "📖9 / 9" } else { "📖10 / 10" });
            assert!(label.layout.is_some());
            let r = &label.fmt.runs;
            assert_eq!(
                (r[0].start, r[0].len, r[1].start, r[1].len),
                (2, 1 + i as u32, 3 + i as u32, 3)
            );
        }
    }
    let hidden = slide.replace("<sld>", r#"<sld showMasterSp="0">"#);
    let d = themed(&[(MASTER, &master), (LAYOUT, &layout), (SLIDE, &hidden)]);
    assert!(d.pages[0].numbered.is_empty());
    assert_eq!(d.pages[0].items[0].text, "📖1 / 1");
    assert_eq!(d.pages[1].numbered[0].text, "📖2 / 2");
}

#[test]
fn pptx_renumbered_footers_do_not_use_body_style_or_position() {
    let master = r#"<sldMaster><cSld><spTree><sp><ph type="body" idx="1"/></sp>
        <sp><ph type="sldNum" idx="4"/><spPr><xfrm><off x="6096000" y="3810000"/><ext cx="952500" cy="238125"/></xfrm></spPr>
        <txBody><lstStyle><lvl1pPr><defRPr sz="1200"/></lvl1pPr></lstStyle></txBody></sp>
        <sp><ph type="title"/></sp></spTree></cSld>
        <txStyles><bodyStyle><lvl1pPr><buChar char="*"/><defRPr sz="2250"/></lvl1pPr></bodyStyle></txStyles></sldMaster>"#;
    let layout = r#"<sldLayout><spTree><sp><ph type="title"/></sp><sp><ph type="sldNum" idx="12"/></sp>
        <sp><ph type="body" idx="1"/></sp></spTree></sldLayout>"#;
    let slide = r#"<sld><cSld><spTree><sp><ph type="sldNum" idx="12"/><txBody><p><fld type="slidenum"><t>3</t></fld></p></txBody></sp>
        <sp><ph type="ftr" idx="11"/><txBody><p><r><t>会報</t></r></p></txBody></sp>
        <sp><ph type="subTitle"/><txBody><p><r><t>副題</t></r></p></txBody></sp></spTree></cSld></sld>"#;
    let d = themed(&[(MASTER, master), (LAYOUT, layout), (SLIDE, slide)]);
    let items = &d.pages[0].items;
    assert_eq!((items[0].rect.x, items[0].rect.y), (640., 400.));
    // The stored "3" is stale. The slide is now first in this presentation.
    assert_eq!(items[0].text, "1");
    assert_eq!(items[0].fmt.style.font.size, Some(16.));
    assert_eq!(items[1].text, "会報");
    assert!(items[1].rect.y > 400.);
    assert!(!items[2].title && items[2].rect.y > 90.);
    assert_eq!(items[2].text, "副題");
}

#[test]
fn pptx_inherited_colors_use_the_current_mapping_without_leaking_between_pages() {
    let master = r#"<sldMaster><cSld><bg><bgPr><solidFill><schemeClr val="bg1"/></solidFill></bgPr></bg>
    <spTree><sp><ph type="body" idx="1"/></sp><sp><ph type="title"/></sp></spTree></cSld>
    <clrMap tx1="dk1" bg1="lt1"/><txStyles><bodyStyle><lvl1pPr><defRPr><solidFill><schemeClr val="tx1"/></solidFill></defRPr></lvl1pPr></bodyStyle></txStyles></sldMaster>"#;
    let layout = r#"<sldLayout showMasterSp="0"><spTree><sp><ph idx="1" type="body"/></sp></spTree>
        <clrMapOvr><overrideClrMapping bg1="dk1" tx1="lt1"/></clrMapOvr></sldLayout>"#;
    let slide = r#"<sld><cSld><spTree><sp><ph idx="1"/><txBody><p><r><t>本文</t></r></p></txBody></sp></spTree></cSld></sld>"#;
    let second = slide.replace("</sld>", "<clrMapOvr><masterClrMapping/></clrMapOvr></sld>");
    for first in [
        slide.to_string(),
        slide.replace(
            "<cSld>",
            r#"<cSld><bg><bgPr><solidFill><schemeClr val="bg1"/></solidFill></bgPr></bg>"#,
        ),
    ] {
        let d = themed(&[
            (MASTER, master),
            (LAYOUT, layout),
            (SLIDE, &first),
            ("ppt/slides/slide1.xml", &second),
        ]);
        for (p, bg, ink) in [(0, 0x141c29, 0xfffaef), (1, 0xfffaef, 0x141c29)] {
            assert_eq!(d.pages[p].bg, Some(bg));
            assert_eq!(d.pages[p].items[0].fmt.style.font.color, Some(ink));
        }
    }
}

#[test]
fn pptx_hidden_master_ink_and_background_image_follow_the_visible_layers() {
    let links = r#"<Relationships><Relationship Id="red" Type="x/image" Target="../media/a.png"/></Relationships>"#;
    let master = format!(
        r#"<sldMaster><cSld><bg><bgPr><blipFill><blip r:embed="red"/></blipFill></bgPr></bg>
        <spTree>{}</spTree></cSld></sldMaster>"#,
        RED.replace("FF0000", "101010")
    );
    let clear = BOX_LABEL
        .replacen(
            r#"<solidFill><srgbClr val="FFFFFF"/></solidFill>"#,
            "<noFill/>",
            1,
        )
        .replace("182849", "FFFFFF");
    let slide = format!(r#"<sld showMasterSp="0"><cSld><spTree>{clear}</spTree></cSld></sld>"#);
    let deck = |xml: &str| {
        themed(&[
            (MASTER, &master),
            ("ppt/slideMasters/_rels/m.xml.rels", links),
            (SLIDE, xml),
        ])
    };
    let photo = deck(&slide);
    assert_eq!(pixel(&photo, &view(&photo), 150, 150), [0, 0, 255]);
    assert_eq!(
        photo.pages[0].items[0].fmt.runs[0].font.color,
        Some(0xffffff)
    );
    let solid = slide.replace(
        "<cSld>",
        r#"<cSld><bg><bgPr><solidFill><srgbClr val="FFFFFF"/></solidFill></bgPr></bg>"#,
    );
    let white = parse(crate::tests::fixture(
        "contrast.pptx",
        with_parts(
            "",
            "",
            "",
            "",
            "",
            &[
                (MASTER, &master),
                ("ppt/slideMasters/_rels/m.xml.rels", links),
                (SLIDE, &solid),
            ],
        ),
    ));
    assert_eq!(pixel(&white, &view(&white), 150, 150), [255; 3]);
    assert!(box_ink(&white, &view(&white)) < 60);
    let shown = deck(&solid.replace(r#"showMasterSp="0""#, ""));
    assert_eq!(pixel(&shown, &view(&shown), 150, 150), [16; 3]);
    assert_eq!(pixel(&shown, &view(&shown), 550, 150), [255; 3]);
    let own = deck(&slide.replace(r#"showMasterSp="0""#, "").replace(
        "<cSld>",
        r#"<cSld><bg><bgPr><blipFill><blip r:embed="pic"/></blipFill></bgPr></bg>"#,
    ));
    assert_eq!(pixel(&own, &view(&own), 150, 150), [16; 3]);
    assert_eq!(pixel(&own, &view(&own), 550, 150), [0, 0, 255]);
}

#[test]
fn pptx_rotated_banner_text_selection_and_mouse_use_the_same_center() {
    let label = BOX_LABEL
        .replace("<xfrm>", r#"<xfrm rot="5400000">"#)
        .replace(r#"y="952500""#, r#"y="1524000""#)
        .replace("FFFFFF", "142030")
        .replace("182849", "FFFFFF");
    let mut d = parse(crate::tests::fixture("rotate.pptx", pptx(&label)));
    let mut v = view(&d);
    let pixels = render::offscreen_slides(&d, &v).unwrap();
    for row in [90, 316] {
        assert!(
            pixels
                .chunks_exact(840 * 4)
                .skip(row)
                .take(60)
                .flat_map(|row| row.chunks_exact(4).skip(295).take(50))
                .any(|px| px[2] > 210)
        );
    }
    d.mouse(&mut v, 165., 230., true);
    assert!(d.selection.is_none());
    d.mouse(&mut v, 320., 84., true);
    assert_eq!(
        String::from_utf16(&d.copy().unwrap()).unwrap(),
        "予約を受け付けました"
    );
    assert_eq!(pixel(&d, &v, 270, 85), [255, 235, 241]);
    assert_eq!(pixel(&d, &v, 165, 230), [239, 250, 255]);
}
#[test]
fn pptx_rotated_photo_turns_both_pixels_and_frame_without_moving_the_next_shape() {
    let mut d = parse(pptx(&format!(
        r#"<pic><blipFill><blip r:embed="pic"/></blipFill><spPr>
    <xfrm rot="5400000"><off x="952500" y="1524000"/><ext cx="3810000" cy="1143000"/></xfrm></spPr></pic>{RED}"#
    )));
    let id = d.pictures.add(crate::word_tests::TWO_COLOR).unwrap();
    d.pages[0].items[0].image = Some(id);
    let v = view(&d);
    assert_eq!(pixel(&d, &v, 275, 90), [255, 0, 0]);
    assert_eq!(pixel(&d, &v, 365, 90), [0, 0, 255]);
    assert_eq!(pixel(&d, &v, 135, 145), [0, 0, 255]);
}

#[test]
fn ppt_officeart_rotated_elbow_uses_the_saved_portrait_anchor_and_mirrors_last() {
    let shapes = [
        legacy_shape(33, 0x100, &[(4, 90 * 65536)]),
        legacy_shape(33, 0x140, &[(4, 90 * 65536)]),
    ]
    .concat();
    let d = parse(binary_with_shapes(false, &shapes).0);
    let items = &d.pages[0].items;
    let a = &items[items.len() - 2];
    let b = items.last().unwrap();
    assert_eq!(xy(a.path[0]), (590., 180.));
    assert_eq!(xy(a.path[1]), (590., 350.));
    assert_eq!(xy(a.path[2]), (250., 350.));
    assert_eq!(xy(b.path[0]), (250., 180.));
    assert_eq!(xy(b.path[2]), (590., 350.));
}

#[test]
fn ole_fallback_can_supply_a_single_preview_inside_or_around_the_frame() {
    let alt = |choice: &str, id: &str| {
        format!(
            r#"<mc:AlternateContent><mc:Choice Requires="p14">{choice}</mc:Choice><mc:Fallback><p:pic><a:blip r:embed="{id}"/></p:pic></mc:Fallback></mc:AlternateContent>"#
        )
    };
    let ole = r#"<p:oleObj r:id="ole"><p:pic><a:blip r:embed="out"/></p:pic></p:oleObj>"#;
    for content in [
        frame(&alt(ole, "pic")),
        alt(&frame(ole), "pic"),
        frame(&alt(&ole.replace("out", "pic"), "out")),
    ] {
        let d = parse(pptx(&content));
        assert_eq!(d.pages[0].items.len(), 1);
        assert!(d.pages[0].items[0].text.is_empty());
        assert_eq!(pixel(&d, &view(&d), 160, 160), [0, 0, 255]);
    }
    let d = parse(pptx(&(alt(&frame(ole), "out") + &alt(RED, "pic"))));
    assert!(d.pictures.is_empty());
    assert_eq!(d.pages[0].items.len(), 2);
}

#[test]
fn pptx_tables_preserve_leading_empty_cells_rows_and_plain_text() {
    let mut tbl = String::from("<tbl>");
    for values in [
        ["", "2023", "2024"],
        ["売上", "10", "20"],
        ["", "", ""],
        ["", "", "30"],
    ] {
        tbl.push_str("<tr>");
        for value in values {
            tbl.push_str(&format!(
                "<tc><txBody><p><r><t>{value}</t></r></p></txBody></tc>"
            ));
        }
        tbl.push_str("</tr>");
    }
    tbl.push_str("</tbl>");
    let xml = frame(&tbl).replace(
        "</p:nvGraphicFramePr>",
        r#"<ph idx="1"/></p:nvGraphicFramePr>"#,
    );
    let d = parse(pptx(&xml));
    let item = &d.pages[0].items[0];
    assert!(!item.bullets.unwrap_or(false));
    assert_eq!(item.text, "\t2023\t2024\n売上\t10\t20\n\t\t\n\t\t30");
    assert_ne!(item.fmt.style.font.size, Some(30.));
}
#[test]
fn pptx_ignores_contours_and_bullet_images_and_marks_missing_ink() {
    let box_text = BOX_LABEL
        .replace(r#"<srgbClr val="FFFFFF"/>"#, r#"<prstClr val="navy"/>"#)
        .replace(r#"<srgbClr val="182849"/>"#, r#"<prstClr val="white"/>"#)
        .replace(
            "</spPr>",
            r#"<sp3d><contourClr><srgbClr val="FFFFFF"/></contourClr></sp3d></spPr>"#,
        )
        .replace(
            r#"<pPr algn="ctr"/>"#,
            r#"<pPr><buBlip><blip r:embed="pic"/></buBlip></pPr>"#,
        );
    let d = parse(pptx(&format!("<contentPart/>{box_text}")));
    let s = &d.pages[0].items[0];
    assert!(d.pages[0].omitted && d.pictures.is_empty() && s.image.is_none());
    assert_eq!(s.fmt.fill, Some(0x000080));
    assert_eq!(s.fmt.runs[0].font.color, Some(0xffffff));
}
#[test]
fn pptx_unavailable_image_notice_does_not_keep_white_text_on_a_light_background() {
    let clear = BOX_LABEL
        .replacen(
            r#"<solidFill><srgbClr val="FFFFFF"/></solidFill>"#,
            "<noFill/>",
            1,
        )
        .replace("182849", "FFFFFF");
    let pic = r#"<pic><blipFill><blip r:embed="out"/></blipFill><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm></spPr></pic>"#;
    for d in [
        parse(pptx(&format!("{pic}{clear}"))),
        themed(&[
            (
                MASTER,
                &format!("<sldMaster><spTree>{pic}</spTree></sldMaster>"),
            ),
            (SLIDE, &format!("<sld><spTree>{clear}</spTree></sld>")),
        ]),
    ] {
        assert!(d.pages[0].omitted);
        assert_eq!(run_ink(&d, d.pages[0].items.last().unwrap()), None);
        assert!(box_ink(&d, &view(&d)) < 60);
    }
}
#[test]
fn pptx_gradient_uses_mean_opacity_and_vertical_flip_keeps_text_orientation() {
    let plate=RED.replace(r#"<solidFill><srgbClr val="FF0000"/></solidFill>"#,r#"<gradFill><gsLst><gs><prstClr val="blue"><alpha val="0"/></prstClr></gs><gs><prstClr val="blue"><alpha val="50%"/></prstClr></gs></gsLst></gradFill>"#);
    let d = parse(pptx(&format!("{RED}{plate}")));
    assert_eq!(d.pages[0].items[1].fill_transparency, 0.75);
    let [b, _, r] = pixel(&d, &view(&d), 150, 150);
    assert!(b > 50 && r > 180);
    let upright = parse(pptx(BOX_LABEL));
    let flipped = parse(pptx(
        &BOX_LABEL.replace("<xfrm>", r#"<xfrm rot="10800000" flipV="1">"#),
    ));
    let a = render::offscreen_slides(&upright, &view(&upright)).unwrap();
    let b = render::offscreen_slides(&flipped, &view(&flipped)).unwrap();
    for i in 125..230 {
        let start = (840 * i + 130) * 4;
        assert!(a[start..start + 1470] == b[start..start + 1470]);
    }
}
#[test]
fn pptx_chart_keeps_only_the_inner_category_level() {
    let xml = chart("barChart","").replace("<strRef><strCache>", "<multiLvlStrRef><multiLvlStrCache><lvl>").replace("</strCache></strRef>",r#"</lvl><lvl><pt idx="0"><v>2024年度</v></pt></lvl></multiLvlStrCache></multiLvlStrRef>"#);
    let d = parse(presentation(&frame(GRAPH), &xml, "", "", ""));
    assert!(d.pages[0].items.iter().any(|s| s.text == "一月"));
    assert!(
        !d.pages[0]
            .items
            .iter()
            .any(|s| s.text.contains("一月2024年度"))
    );
}

#[test]
fn ppt_slide_number_uses_utf16_positions_and_start_number() {
    let text = [
        rec(0, 0xfa0, &utf16("📖 * / *")),
        rec(0, 0xfd8, &l(3)),
        rec(0, 0xfd8, &l(7)),
    ]
    .concat();
    for first in [1, 16] {
        let d = parse(binary_pages(false, &[], &text, first).0);
        assert_eq!(d.pages[1].items[0].text, format!("📖 {0} / {0}", first + 1));
    }
}

#[test]
fn slide_and_layout_theme_overrides_resolve_before_inherited_paint() {
    let layout_links = r#"<Relationships><Relationship Id="m" Type="x/slideMaster" Target="../slideMasters/m.xml"/><Relationship Id="t" Type="x/themeOverride" Target="../theme/layout.xml"/></Relationships>"#;
    let slide_links = r#"<Relationships><Relationship Id="layout" Type="x/slideLayout" Target="../slideLayouts/one.xml"/><Relationship Id="t" Type="x/themeOverride" Target="../theme/slide.xml"/></Relationships>"#;
    let master = r#"<sldMaster><cSld><bg><bgPr><solidFill><schemeClr val="accent1"/></solidFill></bgPr></bg></cSld></sldMaster>"#;
    let theme = |c: &str| {
        format!(
            r#"<themeOverride><clrScheme><accent1><srgbClr val="{c}"/></accent1></clrScheme></themeOverride>"#
        )
    };
    let d = themed(&[
        (MASTER, master),
        ("ppt/slideLayouts/_rels/one.xml.rels", layout_links),
        ("ppt/slides/_rels/slide3.xml.rels", slide_links),
        ("ppt/theme/slide.xml", &theme("791450")),
        ("ppt/theme/layout.xml", &theme("381584")),
    ]);
    assert_eq!(d.pages[0].bg, Some(0x791450));
    assert_eq!(d.pages[1].bg, Some(0x381584));
}

#[test]
fn pptx_source_rect_crops_photos_and_inherited_backgrounds() {
    let pic = r#"<blipFill><blip r:embed="pic"/><srcRect b="50000"/></blipFill>"#;
    let mut d = parse(pptx(&format!(
        r#"<pic>{pic}<spPr><xfrm><off x="952500" y="952500"/><ext cx="952500" cy="952500"/></xfrm></spPr></pic>"#
    )));
    let id = d.pictures.add(crate::word_tests::TWO_COLOR).unwrap();
    d.pages[0].items[0].image = Some(id);
    let [b, _, r] = pixel(&d, &view(&d), 150, 195);
    assert!(r > 150 && b < 100);
    let mut d = themed(&[
        (
            MASTER,
            &format!("<sldMaster><bg><bgPr>{pic}</bgPr></bg></sldMaster>"),
        ),
        (
            "ppt/slideMasters/_rels/m.xml.rels",
            r#"<Relationships><Relationship Id="pic" Type="x/image" Target="../media/a.png"/></Relationships>"#,
        ),
    ]);
    d.pages[0].bg_image = d.pictures.add(crate::word_tests::TWO_COLOR);
    let [b, _, r] = pixel(&d, &view(&d), 400, 350);
    assert!(r > 150 && b < 100);
}

#[test]
fn pptx_chart_fills_ignore_white_borders_and_preserve_lightness_and_legend_text() {
    let mut points = String::new();
    let mut vals = String::new();
    for i in 0..7 {
        let light = if i == 6 {
            r#"<lumMod val="50000"/><lumOff val="50000"/>"#
        } else {
            ""
        };
        points.push_str(&format!(r#"<dPt><idx val="{i}"/><spPr><solidFill><schemeClr val="accent1">{light}</schemeClr></solidFill>
        <ln><solidFill><schemeClr val="lt1"/></solidFill></ln></spPr></dPt>"#));
        vals.push_str(&format!(r#"<pt idx="{i}"><v>1</v></pt>"#));
    }
    let pie = format!(
        "<chartSpace><chart><plotArea><pieChart><ser>{points}<val><numLit>{vals}</numLit></val></ser></pieChart></plotArea><legend/></chart></chartSpace>"
    );
    let d = parse(presentation(&frame(GRAPH), &pie, "", "", ""));
    let slices: Vec<_> = d.pages[0]
        .items
        .iter()
        .filter(|s| !s.path.is_empty())
        .map(|s| s.fmt.fill.unwrap())
        .collect();
    assert_eq!(slices.len(), 7);
    assert_eq!(slices[0], 0x176375);
    assert_ne!(slices[6], slices[0]);
    assert_ne!(slices[6], 0xfffaef);
    let line=chart("lineChart","").replace("</ser>",r#"<spPr><ln><solidFill><srgbClr val="885533"/></solidFill></ln></spPr>
        <dLbls><dLbl><tx><rich><p><r><t>過去最高</t></r></p></rich></tx></dLbl></dLbls>
        <trendline><spPr><ln><solidFill><prstClr val="red"/></solidFill></ln></spPr></trendline>
        <errBars><spPr><ln><solidFill><prstClr val="green"/></solidFill></ln></spPr></errBars></ser>"#);
    let d = parse(presentation(&frame(GRAPH), &line, "", "", ""));
    assert!(d.pages[0].items.iter().any(|s| s.text == "今年"));
    assert!(
        d.pages[0]
            .items
            .iter()
            .any(|s| !s.path.is_empty() && s.stroke == Some(0x885533))
    );
}

#[test]
fn pptx_nested_group_fill_keeps_alpha_and_takes_precedence_over_theme() {
    let child = RED
        .replace(
            r#"<solidFill><srgbClr val="FF0000"/></solidFill>"#,
            "<grpFill/>",
        )
        .replace(
            "</sp>",
            r#"<style><fillRef idx="1"><schemeClr val="accent1"/></fillRef></style></sp>"#,
        );
    let xml = format!(
        r#"<grpSp><grpSpPr><solidFill><srgbClr val="FF0000"><alpha val="50000"/></srgbClr></solidFill></grpSpPr>
      <grpSp><grpSpPr><grpFill/></grpSpPr>{child}</grpSp></grpSp>"#
    );
    let d = parse(pptx(&xml));
    assert_eq!(d.pages[0].items[0].fmt.fill, Some(0xff0000));
    let [b, g, r] = pixel(&d, &view(&d), 170, 168);
    // Alpha blend the red foreground over theme paper #FFFAEF.
    assert!(
        r == 255 && (124..=126).contains(&g) && (118..=120).contains(&b),
        "{b} {g} {r}"
    );
    let d = parse(pptx(&child));
    assert!(d.pages[0].items.is_empty() && d.pages[0].omitted);
}

#[test]
fn pptx_watermarks_preserve_contrast_and_explicit_picture_fills_suppress_theme() {
    let fill = r#"<blipFill><blip r:embed="pic"><alphaModFix amt="15000"/></blip></blipFill>"#;
    let mark = RED
        .replace(r#"<solidFill><srgbClr val="FF0000"/></solidFill>"#, fill)
        .replace(
            "</sp>",
            r#"<style><fillRef idx="1"><schemeClr val="accent1"/></fillRef></style></sp>"#,
        );
    let clear = BOX_LABEL
        .replace(
            r#"<solidFill><srgbClr val="FFFFFF"/></solidFill>"#,
            "<noFill/>",
        )
        .replace("182849", "FFFFFF");
    let d = parse(pptx(&format!("{mark}{clear}")));
    assert_eq!(d.pages[0].items[0].fmt.fill, None);
    assert_eq!(run_ink(&d, &d.pages[0].items[1]), None);
    let [b, g, r] = pixel(&d, &view(&d), 140, 150);
    assert!(
        r == 255 && (211..=214).contains(&g) && (202..=204).contains(&b),
        "{b} {g} {r}"
    );
    let d = themed(&[
        (
            MASTER,
            &format!("<sldMaster><bg><bgPr>{fill}</bgPr></bg></sldMaster>"),
        ),
        (
            "ppt/slideMasters/_rels/m.xml.rels",
            r#"<Relationships><Relationship Id="pic" Type="x/image" Target="../media/a.png"/></Relationships>"#,
        ),
        (SLIDE, &format!("<sld><spTree>{clear}</spTree></sld>")),
    ]);
    let [b, g, r] = pixel(&d, &view(&d), 400, 350);
    assert!(r == 255 && (215..=219).contains(&g) && b == g);
    assert_eq!(run_ink(&d, &d.pages[0].items[0]), None);
}
#[test]
fn pptx_empty_paragraphs_and_trailing_breaks_are_preserved() {
    let d = parse(pptx(
        "<sp><txBody><p><r><t>A</t></r><br/></p><p/><p/><p><r><t>B</t></r></p></txBody></sp>",
    ));
    assert_eq!(d.pages[0].items[0].text, "A\n\n\n\nB");
}

#[test]
fn ppt_signed_picture_crops_use_the_same_frame_as_pptx() {
    let picture = rec(
        15,
        0xf004,
        &[
            rec(75 * 16 + 2, 0xf00a, &[l(36), l(0)].concat()),
            rec(0, 0xf010, &words(&[1200, 600, 1200, 1800])),
            rec(
                67,
                0xf00b,
                &[
                    &w(0x101)[..],
                    &l(32768),
                    &w(0x102),
                    &l(0xffffc000),
                    &w(0x103),
                    &l(16384),
                    &w(0x4104),
                    &l(1),
                ]
                .concat(),
            ),
        ]
        .concat(),
    );
    let mut file = binary_with_shapes(false, &picture).0;
    let base = file.windows(PNG.len()).position(|s| s == PNG).unwrap();
    let png = crate::word_tests::TWO_COLOR;
    file[base..base + png.len()].copy_from_slice(png);
    let d = parse(file);
    let shape = d.pages[0].items.last().unwrap();
    assert_eq!(shape.fmt.crop, [-0.25, 0., 0.25, 0.5]);
    let [b, _, r] = pixel(&d, &view(&d), 150, 296);
    assert!(r > 150 && b < 100, "{b} {r}");
}

#[test]
fn pptx_sections_and_alternate_theme_swatches_do_not_replace_slides_or_colors() {
    let presentation = r#"<presentation><sldIdLst><sldId id="256" r:id="first"/><sldId id="257" r:id="next"/></sldIdLst>
    <extLst><ext><p14:sectionLst><p14:section><p14:sldIdLst><p14:sldId id="256"/><p14:sldId id="257"/></p14:sldIdLst>
    </p14:section></p14:sectionLst></ext></extLst></presentation>"#;
    let xml = r#"<theme><themeElements><clrScheme><lt1><srgbClr val="FFFFFF"/></lt1><accent1><srgbClr val="123456"/></accent1></clrScheme></themeElements>
    <extraClrSchemeLst><extraClrScheme><clrScheme><lt1><srgbClr val="112233"/></lt1><accent1><srgbClr val="FF0000"/></accent1></clrScheme></extraClrScheme></extraClrSchemeLst></theme>"#;
    let shape = RED.replace(
        r#"<srgbClr val="FF0000"/>"#,
        r#"<schemeClr val="accent1"/>"#,
    );
    let d = parse(with_parts(
        &shape,
        "",
        "",
        "",
        "",
        &[
            ("ppt/presentation.xml", presentation),
            ("ppt/theme/default.xml", xml),
        ],
    ));
    assert_eq!(d.pages.len(), 2);
    assert_eq!(d.pages[0].bg, Some(0xffffff));
    assert_eq!(d.pages[0].items[0].fmt.fill, Some(0x123456));
}
#[test]
fn pptx_default_white_ink_over_a_photo_follows_the_master_mapping() {
    let s = r#"<sld><cSld><spTree><sp><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm>
      <noFill/></spPr><txBody><p><r><t>照明</t></r></p></txBody></sp></spTree></cSld></sld>"#;
    let d = themed(&[
        (
            MASTER,
            r#"<sldMaster><cSld><bg><bgPr><blipFill><blip r:embed="red"/></blipFill></bgPr></bg></cSld><clrMap tx1="lt1" bg1="dk1"/></sldMaster>"#,
        ),
        (
            "ppt/slideMasters/_rels/m.xml.rels",
            r#"<Relationships><Relationship Id="red" Type="x/image" Target="../media/a.png"/></Relationships>"#,
        ),
        (SLIDE, s),
    ]);
    assert!(d.pages[0].bg_image.is_some());
    assert_eq!(d.pages[0].items[0].fmt.style.font.color, Some(0xffffff));
    let pixels = render::offscreen_slides(&d, &view(&d)).unwrap();
    assert!(
        pixels
            .chunks_exact(840 * 4)
            .skip(120)
            .take(115)
            .flat_map(|line| line[120 * 4..520 * 4].chunks_exact(4))
            .any(|p| p[0] > 180 && p[1] > 180 && p[2] > 180)
    );
}

#[test]
fn pptx_cell_image_is_not_stretched_over_the_table_and_flat_groups_translate() {
    let table = frame(
        r#"<tbl><tr><tc><txBody><p><r><t>表</t></r></p></txBody><tcPr><blipFill>
        <blip r:embed="pic"><alphaModFix amt="50000"/></blip><srcRect t="25000"/></blipFill></tcPr></tc></tr></tbl>"#,
    );
    let d = parse(pptx(&table));
    let s = &d.pages[0].items[0];
    assert!(d.pages[0].omitted && s.image.is_none() && d.pictures.is_empty());
    assert_eq!(
        (s.text.as_str(), s.fmt.crop, s.fmt.image_transparency),
        ("表", [0.; 4], 0.)
    );
    let d = parse(pptx(
        r#"<grpSp><grpSpPr><xfrm><off x="1905000" y="952500"/><ext cx="1905000" cy="0"/>
    <chOff x="952500" y="476250"/><chExt cx="952500" cy="0"/></xfrm></grpSpPr>
    <cxnSp><spPr><xfrm><off x="952500" y="476250"/><ext cx="952500" cy="0"/></xfrm>
    <prstGeom prst="line"/><ln w="38100"/></spPr></cxnSp></grpSp>"#,
    ));
    let path = &d.pages[0].items[0].path;
    assert_eq!(xy(path[0]), (200., 100.));
    assert_eq!(xy(*path.last().unwrap()), (400., 100.));
}

#[test]
fn pptx_emphasis_does_not_hide_and_a_return_clears_exit_translation() {
    let d = animated(
        r#"<cTn presetClass="emph" presetID="26"><animEffect filter="fade"><spTgt spid="7"/></animEffect></cTn>"#,
    );
    assert_eq!(d.pages[0].frame(7, 0), (1., 0., 0.));
    let d = animated(
        r#"<cTn presetClass="exit" presetID="2"><spTgt spid="7"/></cTn>
        <cTn presetClass="entr" presetID="1"><spTgt spid="7"/></cTn>"#,
    );
    assert_eq!(d.pages[0].frame(7, 600).0, 0.);
    assert_eq!(d.pages[0].frame(7, 900), (1., 0., 0.));
}

#[test]
fn pptx_no_fill_series_keep_stacked_positions_and_hide_pie_and_line_paint() {
    let hidden = r#"<ser><spPr><noFill/></spPr><val><numLit><pt idx="0"><v>10</v></pt></numLit></val></ser>"#;
    let xml = chart(
        "barChart",
        &format!(r#"<barDir val="col"/><grouping val="stacked"/>{hidden}"#),
    )
    .replace("-10", "10")
    .replace(
        "<tx><v>今年",
        r#"<spPr><solidFill><srgbClr val="FF0000"/></solidFill></spPr><tx><v>今年"#,
    );
    let visible = xml.replace(
        "<noFill/>",
        r#"<solidFill><srgbClr val="00FF00"/></solidFill>"#,
    );
    let bars = |xml: &str| {
        let d = parse(presentation(&frame(GRAPH), xml, "", "", ""));
        let series = &d.pages[0].items;
        assert!(!d.pages[0].omitted);
        let red = series
            .iter()
            .filter(|s| s.fmt.fill == Some(0xff0000))
            .map(|s| (s.rect.y, s.rect.h))
            .collect::<Vec<_>>();
        (
            red,
            series
                .iter()
                .filter(|s| s.fmt.fill == Some(0x00ff00))
                .count(),
        )
    };
    let (red, _) = bars(&xml);
    let (control, green) = bars(&visible);
    assert!(green >= 1 && red.len() >= 2);
    assert_eq!(red, control);
    let pie = chart("pieChart", "").replace(
        "<ser>",
        r#"<ser><dPt><idx val="1"/><spPr><noFill/></spPr></dPt>"#,
    );
    let d = parse(presentation(&frame(GRAPH), &pie, "", "", ""));
    assert_eq!(
        d.pages[0].items.iter().filter(|s| s.path.len() > 3).count(),
        1
    );
    let line = chart("lineChart", "").replace("<ser>", "<ser><spPr><ln><noFill/></ln></spPr>");
    let d = parse(presentation(&frame(GRAPH), &line, "", "", ""));
    assert!(
        d.pages[0]
            .items
            .iter()
            .all(|s| !s.ellipse && s.stroke != Some(0x176375))
    );
}

#[test]
fn ppt_metacharacters_do_not_leak_stars_as_body_text() {
    for kind in [0xff7, 0xff8, 0xff9, 0xffa, 0x1015] {
        let text = [
            rec(0, 0xfa0, &utf16("日付* / * ★*")),
            rec(0, kind, &l(2)),
            rec(0, 0xfd8, &l(6)),
        ]
        .concat();
        let d = parse(binary_pages(false, &[], &text, 9).0);
        assert_eq!(d.pages[1].items[0].text, "日付 / 10 ★*");
        assert!(d.pages[1].omitted);
    }
}
#[test]
fn pptx_dark_theme_never_overwrites_master_title_style_or_hides_decorative_labels() {
    let xml = format!(
        r#"<sldMaster><cSld><bg><bgPr><solidFill><srgbClr val="111111"/></solidFill></bgPr></bg>
      <spTree><sp><ph type="title"/><txBody><p><r><t>Master prompt</t></r></p></txBody></sp>{}</spTree></cSld>
      <clrMap tx1="lt1" bg1="dk1"/><txStyles><titleStyle><lvl1pPr><defRPr><solidFill><srgbClr val="FFC000"/></solidFill></defRPr></lvl1pPr></titleStyle></txStyles></sldMaster>"#,
        BOX_LABEL.replace(r#"<solidFill><srgbClr val="182849"/></solidFill>"#, "")
    );
    let d = themed(&[
        (MASTER, &xml),
        (
            SLIDE,
            r#"<sld><spTree><sp><ph type="title"/><txBody><p><r><t>タイトル</t></r></p></txBody></sp></spTree></sld>"#,
        ),
    ]);
    assert_eq!(d.pages[0].items[0].fmt.style.font.color, Some(0xffc000));
    let banner = d
        .templates
        .iter()
        .flat_map(|t| t.items.iter())
        .find(|s| s.text.contains("予約"))
        .unwrap();
    assert_eq!(
        render::TextInk::slide(banner, &d.pages[0]).explicit(banner.fmt.style.font.color),
        None
    );
    assert!(box_ink(&d, &view(&d)) < 60);
}
#[test]
fn pptx_table_ink_remains_legible_when_a_cell_fill_is_omitted() {
    let table = frame(
        r#"<tbl><tr><tc><txBody><p><r><rPr sz="3200"><solidFill><srgbClr val="000000"/></solidFill></rPr>
      <t>見出し</t></r></p></txBody><tcPr><solidFill><srgbClr val="FFFFFF"/></solidFill></tcPr></tc></tr></tbl>"#,
    );
    let card = r#"<sp><spPr><xfrm><off x="952500" y="476250"/><ext cx="5715000" cy="3333750"/></xfrm><solidFill><srgbClr val="FFFFFF"/></solidFill></spPr></sp>"#;
    for (bg, plate, color) in [
        ("111111", "", None),
        ("FFFFFF", "", Some(0)),
        ("111111", card, Some(0)),
    ] {
        let xml = format!(
            r#"<sld><cSld><bg><bgPr><solidFill><srgbClr val="{bg}"/></solidFill></bgPr></bg><spTree>{plate}{table}</spTree></cSld></sld>"#
        );
        let d = themed(&[(SLIDE, &xml)]);
        let s = d.pages[0].items.last().unwrap();
        assert_eq!(run_ink(&d, s), color);
        let pixels = render::offscreen_slides(&d, &view(&d)).unwrap();
        let contrast = pixels
            .chunks_exact(840 * 4)
            .skip(70)
            .take(340)
            .flat_map(|line| line[120 * 4..720 * 4].chunks_exact(4))
            .filter(|p| {
                if color.is_none() {
                    p[0] > 200
                } else {
                    p[0] < 60
                }
            })
            .count();
        assert!(contrast > 50);
    }
}

#[test]
fn slide_auto_ink_follows_the_nearest_card_in_pptx_and_ppt() {
    fn check(d: Deck, x: usize, y: usize, dark_card: bool) {
        let pixels = render::offscreen_slides(&d, &view(&d)).unwrap();
        let count = pixels
            .chunks_exact(840 * 4)
            .skip(y + 22)
            .take(90)
            .flat_map(|row| row.chunks_exact(4).skip(x + 26).take(312))
            .filter(|p| if dark_card { p[2] > 215 } else { p[2] < 60 })
            .count();
        assert!(
            count > 50,
            "contrasting glyph pixels {count}, dark card {dark_card}"
        );
    }
    let label = BOX_LABEL
        .replace(
            r#"<solidFill><srgbClr val="FFFFFF"/></solidFill>"#,
            "<noFill/>",
        )
        .replace(r#"<solidFill><srgbClr val="182849"/></solidFill>"#, "");
    for (bg, card, dark) in [("111111", "FFFFFF", false), ("FFFFFF", "111111", true)] {
        let plate = BOX_FRONT
            .replace(r#"<alpha val="0"/>"#, "")
            .replace("FFFFFF", card);
        let rear = plate.replace(card, bg);
        let xml = format!(
            r#"<sld><cSld><bg><bgPr><solidFill><srgbClr val="{bg}"/></solidFill></bgPr></bg><spTree>{rear}{plate}{label}</spTree></cSld></sld>"#
        );
        check(themed(&[(SLIDE, &xml)]), 100, 100, dark);
        let layers = [
            legacy_shape(1, 0x400, &[(0x181, usize::from_str_radix(bg, 16).unwrap())]),
            legacy_shape(1, 0, &[(0x181, usize::from_str_radix(card, 16).unwrap())]),
            rec(
                15,
                0xf004,
                &[
                    rec(202 * 16 + 2, 0xf00a, &[0; 8]),
                    rec(0, 0xf010, &words(&[1080, 1500, 3540, 2100])),
                    rec(0, 0xf00d, &rec(0, 0xfa8, b"Office heading")),
                ]
                .concat(),
            ),
        ]
        .concat();
        check(parse(binary_with_shapes(false, &layers).0), 250, 180, dark);
    }
}

#[test]
fn pptx_shared_template_text_contrasts_with_each_slides_own_background() {
    let clear = BOX_LABEL.replace(
        r#"<solidFill><srgbClr val="FFFFFF"/></solidFill>"#,
        "<noFill/>",
    );
    let dark = r#"<sld><cSld><bg><bgPr><solidFill><schemeClr val="bg1"/></solidFill></bgPr></bg><spTree/></cSld><clrMapOvr><overrideClrMapping bg1="dk1" tx1="lt1"/></clrMapOvr></sld>"#;
    let white = dark.replace(r#"schemeClr val="bg1""#, r#"srgbClr val="FFFFFF""#);
    for (text, master_text, bg) in [
        (
            clear.replace(r#"<solidFill><srgbClr val="182849"/></solidFill>"#, ""),
            false,
            "FFFFFF",
        ),
        (clear.replace("182849", "FFFFFF"), true, "111111"),
    ] {
        let (layout_text, master_text) = if master_text {
            ("", text.as_str())
        } else {
            (text.as_str(), "")
        };
        let master = format!(
            r#"<sldMaster><cSld><bg><bgPr><solidFill><srgbClr val="{bg}"/></solidFill></bgPr></bg><spTree>{master_text}</spTree></cSld></sldMaster>"#
        );
        let layout =
            format!(r#"<sldLayout><cSld><spTree>{layout_text}</spTree></cSld></sldLayout>"#);
        let mut d = themed(&[
            (MASTER, &master),
            (LAYOUT, &layout),
            (SLIDE, dark),
            ("ppt/slides/slide1.xml", &white),
        ]);
        assert_eq!(d.pages[0].parent, d.pages[1].parent);
        for dark in [true, false, true] {
            let pixels = render::offscreen_slides(&d, &view(&d)).unwrap();
            let glyphs = pixels
                .chunks_exact(840 * 4)
                .skip(124)
                .take(107)
                .flat_map(|row| row.chunks_exact(4).skip(124).take(392))
                .filter(|px| if dark { px[2] > 215 } else { px[2] < 60 })
                .count();
            assert!(
                (100..10000).contains(&glyphs),
                "glyph pixels {glyphs}, dark={dark}"
            );
            d.pages.swap(0, 1);
        }
    }
}

#[test]
fn pptx_markers_and_legend_survive_a_hidden_line() {
    let marker = r#"<marker><symbol val="circle"/><spPr><solidFill><srgbClr val="FF0000"/></solidFill>
        <ln><solidFill><srgbClr val="FFFFFF"/></solidFill></ln></spPr></marker>"#;
    let hidden = "<spPr><ln><noFill/></ln></spPr>";
    let custom = r#"<dPt><idx val="1"/><marker><symbol val="circle"/><spPr><solidFill><srgbClr val="112233"/></solidFill></spPr></marker></dPt>"#;
    let line = |properties: &str, options: &str| {
        let xml = chart("lineChart", options).replace("<ser>", &format!("<ser>{properties}"));
        parse(presentation(&frame(GRAPH), &xml, "", "", ""))
    };
    let dots = |d: &Deck| {
        d.pages[0]
            .items
            .iter()
            .filter(|s| s.ellipse)
            .map(|s| s.fmt.fill.unwrap())
            .collect::<Vec<_>>()
    };
    let d = line(&format!("{hidden}{marker}"), "");
    assert_eq!(dots(&d), [0xff0000, 0xff0000]);
    assert!(d.pages[0].items.iter().all(|s| s.path.is_empty()));
    assert!(
        d.pages[0]
            .items
            .iter()
            .any(|s| !s.ellipse && s.fmt.fill == Some(0xff0000))
    );
    let d = line(&format!("{hidden}{marker}{custom}"), "");
    assert_eq!(dots(&d), [0xff0000, 0x112233]);
    assert_eq!(
        dots(&line(hidden, r#"<marker val="1"/>"#)),
        [0x176375, 0x176375]
    );
    let d = line(
        r#"<marker><symbol val="none"/></marker>"#,
        r#"<marker val="1"/>"#,
    );
    assert!(dots(&d).is_empty() && d.pages[0].items.iter().any(|s| s.path.len() == 2));
}

#[test]
fn smartart_line_breaks_and_chart_title_paragraphs_keep_word_boundaries() {
    let data = DATA.replace("代表", "Sales</t></r><br/><r><t>Team");
    let d = parse(presentation(
        &frame(SMART),
        "",
        &data,
        r#"<layoutDef uniqueId="urn:orgChart"/>"#,
        "",
    ));
    assert!(d.pages[0].items.iter().any(|s| s.text == "Sales\nTeam"));
    let xml = chart("barChart", "").replace(
        "月別の貸出",
        "Sales</t></r></p><p><r><t>2024</t></r><br/><r><t>年度",
    );
    let mut d = parse(presentation(&frame(GRAPH), &xml, "", "", ""));
    let mut v = view(&d);
    d.find(&mut v, "2024", false);
    assert_eq!(
        String::from_utf16(&d.copy().unwrap()).unwrap(),
        "Sales\r\n2024\r\n年度"
    );
}

#[test]
fn single_series_chart_title_follows_explicit_auto_and_deleted_states() {
    let xml = chart("pieChart", "");
    let title = &xml[xml.find("<title>").unwrap()..xml.find("</title>").unwrap() + 8];
    for (value, expected) in [
        (r#"<title/><autoTitleDeleted val="0"/>"#, true),
        (r#"<autoTitleDeleted val="0"/>"#, true),
        (r#"<autoTitleDeleted val="false"/>"#, true),
        (r#"<autoTitleDeleted val="1"/>"#, false),
        ("<title><layout/></title>", true),
        ("<title/><autoTitleDeleted/>", false),
        (r#"<title/><autoTitleDeleted val="1"/>"#, false),
        ("", false),
        (title, false),
    ] {
        let mut d = parse(presentation(
            &frame(GRAPH),
            &xml.replace(title, value),
            "",
            "",
            "",
        ));
        let mut v = view(&d);
        d.find(&mut v, "今年", false);
        assert_eq!(
            d.copy().ok().map(|s| String::from_utf16(&s).unwrap()),
            expected.then(|| "今年".into()),
            "{value}"
        );
        assert_eq!(
            d.pages[0].items.iter().any(|s| s.text == "月別の貸出"),
            value == title
        );
    }
}

#[test]
fn smartart_skips_indentation_outside_runs_and_keeps_text_spaces() {
    let data = DATA
        .replace("<t><p>", "<t>\n  <p>")
        .replace("</p></t>", "</p>\n</t>")
        .replace("代表", "広報 </t></r><r><t> 班");
    let d = parse(presentation(
        &frame(SMART),
        "",
        &data,
        r#"<layoutDef uniqueId="urn:orgChart"/>"#,
        "",
    ));
    for want in ["広報  班", "広報", "受付"] {
        assert!(d.pages[0].items.iter().any(|s| s.text == want), "{want}");
    }
}

#[test]
fn overflowing_slide_text_never_scales_up_small_runs() {
    let text = r#"<r><rPr sz="500"/><t>注釈の例</t></r><br/><r><rPr sz="1800"/><t>本文</t></r>"#;
    let d = parse(pptx(&format!(
        r#"<sp><spPr><xfrm><off x="95250" y="95250"/><ext cx="1905000" cy="285750"/></xfrm></spPr>
        <txBody><p>{text}<br/>{text}</p></txBody></sp>"#
    )));
    let sizes = d.pages[0].items[0]
        .fmt
        .runs
        .iter()
        .filter_map(|r| r.font.size)
        .collect::<Vec<_>>();
    assert_eq!(sizes.len(), 4);
    for pair in sizes.chunks_exact(2) {
        assert!((pair[0] - 20. / 3.).abs() < 0.01, "{sizes:?}");
        assert!((8.0..24.0).contains(&pair[1]), "{sizes:?}");
    }
}
