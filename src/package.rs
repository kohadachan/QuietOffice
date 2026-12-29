use crate::{Document, LARGE, MIB, cfb, docx, pptx, xlsx};
use quick_xml::{Reader, XmlVersion, events::Event};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
};
use zip::ZipArchive;
type Res<T> = Result<T, String>;
const INVALID: &str = "Office XML の構造が正しくありません";
const XML: &str = "XML が壊れています";
#[derive(Default)]
pub(crate) struct Attr(Vec<(String, String)>, Option<usize>);
pub(crate) fn percentage(value: &str) -> Option<f32> {
    let (number, scale) = value
        .strip_suffix('%')
        .map_or((value, 100000.), |s| (s, 100.));
    let v = number.parse::<f32>().ok()?;
    v.is_finite().then_some(v / scale)
}
impl Attr {
    pub(crate) fn image_alpha(&self, transparency: &mut f32) {
        if let Some(v) = percentage(self.get("amt")) {
            *transparency = 1. - ((1. - *transparency) * v).clamp(0., 1.);
        }
    }
    pub(crate) fn crop(&self) -> [f32; 4] {
        ["l", "t", "r", "b"].map(|k| percentage(self.get(k)).unwrap_or_default().clamp(-100., 1.))
    }
    pub(crate) fn get(&self, k: &str) -> &str {
        self.0.iter().find(|a| a.0 == k).map_or("", |a| &a.1)
    }
    // p:sldId can have both a numeric id and an r:id in any attribute order.
    pub(crate) fn rel_id(&self) -> &str {
        self.1.map_or_else(|| self.get("id"), |i| &self.0[i].1)
    }
    pub(crate) fn yes(&self, k: &str) -> bool {
        matches!(self.get(k), "1" | "true")
    }
}
pub(crate) enum Node<'a> {
    Open(&'a Attr),
    Close,
    Text(&'a str),
}
use Node::*;

// Keep only the current path. Never resolve DTDs or user-defined entities.
pub(crate) fn walk(
    xml: &str,
    root: &str,
    mut visit: impl FnMut(&str, &[String], Node) -> Res<()>,
) -> Res<()> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut path = Vec::<String>::new();
    let mut seen = false;
    let mut a = Attr::default();
    loop {
        let tag = path.last().map_or("", String::as_str);
        match reader.read_event().map_err(|_| XML)? {
            Event::Start(e) => {
                let name = e.local_name().into_inner();
                if path.is_empty() {
                    if seen || name != root {
                        return Err(INVALID.into());
                    }
                    seen = true;
                }
                if path.len() > 96 || name.len() > 512 {
                    return Err(LARGE.into());
                }
                a.0.clear();
                a.1 = None;
                for item in e.attributes() {
                    let item = item.map_err(|_| XML)?;
                    if a.0.len() >= 256 {
                        return Err(LARGE.into());
                    }
                    if item.key.as_ref().ends_with(":id") {
                        a.1 = Some(a.0.len());
                    }
                    a.0.push((
                        item.key.local_name().into_inner().into(),
                        item.normalized_value(XmlVersion::Implicit1_0)
                            .map_err(|_| XML)?
                            .into_owned(),
                    ));
                }
                visit(name, &path, Open(&a))?;
                path.push(name.into());
            }
            Event::End(_) => {
                visit(tag, &path, Close)?;
                path.pop();
            }
            Event::Text(t) => visit(tag, &path, Text(&t.xml10_content()))?,
            Event::CData(t) => visit(tag, &path, Text(&t.xml10_content()))?,
            Event::GeneralRef(r) => {
                let s = quick_xml::escape::unescape(&format!("&{};", r.into_inner()))
                    .map_err(|_| XML)?
                    .into_owned();
                visit(tag, &path, Text(&s))?;
            }
            Event::DocType(_) => return Err(XML.into()),
            Event::Eof => {
                return if path.is_empty() && seen {
                    Ok(())
                } else {
                    Err(XML.into())
                };
            }
            _ => {}
        }
    }
}

fn read_bytes(input: impl Read, total: &mut u64, limit: u64) -> Res<Vec<u8>> {
    let cap = limit.min(*total);
    let mut data = Vec::new();
    let result = input.take(cap + 1).read_to_end(&mut data);
    *total -= cap.min(data.len() as u64);
    result.map_err(|_| "ZIP の展開に失敗しました")?;
    if data.len() as u64 > cap {
        return Err(LARGE.into());
    }
    Ok(data)
}
pub(crate) fn bounded(input: impl Read, total: &mut u64, limit: u64) -> Res<String> {
    let data = read_bytes(input, total, limit)?;
    let text = String::from_utf8(data).map_err(|_| XML)?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.into(),
        None => text,
    })
}
pub(crate) struct Package<R> {
    zip: ZipArchive<R>,
    remaining: u64,
}
impl<R: Read + Seek> Package<R> {
    pub(crate) fn has(&self, name: &str) -> bool {
        self.zip.index_for_name(name).is_some()
    }
    pub(crate) fn image_count(&self) -> usize {
        self.zip
            .file_names()
            .flatten()
            .filter(|name| {
                name.rsplit_once('.').is_some_and(|(_, ext)| {
                    ["jpg", "jpeg", "png"]
                        .iter()
                        .any(|s| ext.eq_ignore_ascii_case(s))
                })
            })
            .take(256)
            .count()
    }
    pub(crate) fn image(&mut self, name: &str) -> Res<Vec<u8>> {
        let f = self.zip.by_name(name).map_err(|_| INVALID)?;
        if f.size() > 16 * MIB {
            return Err(LARGE.into());
        }
        read_bytes(f, &mut self.remaining, 16 * MIB)
    }
    pub(crate) fn embedded_image(
        &mut self,
        links: &HashMap<String, (String, String)>,
        blip: &Attr,
        cache: &mut HashMap<String, Option<usize>>,
        pictures: &mut crate::word::Pictures,
    ) -> Option<usize> {
        let (kind, path) = links.get(blip.get("embed"))?;
        if kind != "image" {
            return None;
        }
        if let Some(id) = cache.get(path) {
            return *id;
        }
        if cache.len() >= 256 {
            return None;
        }
        let id = self.image(path).ok().and_then(|d| pictures.add(&d));
        cache.insert(path.clone(), id);
        id
    }
    pub(crate) fn part(&mut self, name: &str) -> Res<String> {
        let file = self
            .zip
            .by_name(name)
            .map_err(|_| "Office の構成ファイルがないか、暗号化されています")?;
        bounded(file, &mut self.remaining, 256 * MIB)
    }
    pub(crate) fn links(&mut self, base: &str) -> Res<HashMap<String, (String, String)>> {
        let (dir, file) = base
            .rsplit_once('/')
            .map_or(("", base), |(d, f)| (&base[..=d.len()], f));
        let mut links = HashMap::new();
        let path = format!("{dir}_rels/{file}.rels");
        if !self.has(&path) {
            return Ok(links);
        }
        walk(&self.part(&path)?, "Relationships", |n, _, event| {
            if let ("Relationship", Open(a)) = (n, event) {
                if a.get("TargetMode").eq_ignore_ascii_case("external") {
                    return Ok(());
                }
                let target = a.get("Target");
                if target.contains([':', '\\']) || target.starts_with("//") {
                    return Ok(());
                }
                if links.len() > 65536 || target.len() > 4096 {
                    return Err(LARGE.into());
                }
                let mut parts = Vec::new();
                let prefix = if target.starts_with('/') { "" } else { dir };
                for p in prefix.split('/').chain(target.split('/')) {
                    match p {
                        "" | "." => {}
                        ".." => {
                            parts.pop().ok_or(INVALID)?;
                        }
                        _ => parts.push(p),
                    }
                }
                let kind = a.get("Type").rsplit('/').next().unwrap_or("");
                if links
                    .insert(a.get("Id").into(), (kind.into(), parts.join("/")))
                    .is_some()
                {
                    return Err(INVALID.into());
                }
            }
            Ok(())
        })?;
        Ok(links)
    }
}

pub(crate) fn parse<R: Read + Seek>(mut input: R) -> Res<Document> {
    let mut sig = [0; 8];
    let bad = "xls / xlsx / doc / docx / ppt / pptx 形式ではないか、ファイルが壊れています。HTML・CSV には対応していません";
    input.read_exact(&mut sig).map_err(|_| bad)?;
    input.seek(SeekFrom::Start(0)).map_err(|_| bad)?;
    if sig == [208, 207, 17, 224, 161, 177, 26, 225] {
        return cfb::load(input);
    }
    if matches!(sig[..2], [9, 0 | 2 | 4 | 8]) {
        return Err(crate::xls::OLD.into());
    }
    if !sig.starts_with(b"PK") {
        return Err(bad.into());
    }
    let mut pkg = Package {
        zip: ZipArchive::new(input).map_err(|_| bad)?,
        remaining: 512 * MIB,
    };
    let main_part = if pkg.has("_rels/.rels") {
        pkg.links("")?
            .into_values()
            .find(|(k, _)| k == "officeDocument")
            .ok_or(bad)?
            .1
    } else if pkg.has("ppt/presentation.xml") {
        "ppt/presentation.xml".into()
    } else if pkg.has("word/document.xml") {
        "word/document.xml".into()
    } else {
        "xl/workbook.xml".into()
    };
    let xml = pkg.part(&main_part)?;
    let mut reader = Reader::from_str(&xml);
    loop {
        match reader.read_event().map_err(|_| XML)? {
            Event::Start(e) => {
                return match e.local_name().into_inner() {
                    "presentation" => pptx::parse(pkg, &main_part, &xml).map(Document::Slides),
                    "document" => docx::parse(pkg, &main_part, &xml).map(Document::Word),
                    "workbook" => xlsx::workbook(pkg, &main_part, &xml).map(Document::Excel),
                    _ => Err(bad.into()),
                };
            }
            Event::DocType(_) | Event::Eof => return Err(XML.into()),
            _ => {}
        }
    }
}
