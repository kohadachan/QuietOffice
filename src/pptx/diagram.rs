// SmartArt data points carry the text. Presentation and transition points
// describe an alternate view of the same data and must not be duplicated.
use super::*;

#[derive(Default)]
struct Item {
    id: String,
    text: String,
    children: Vec<usize>,
    parent: Option<usize>,
    depth: usize,
    center: f64,
}
#[derive(PartialEq)]
enum Layout {
    Tree,
    Process,
    List,
}
fn identify(id: &str) -> Option<Layout> {
    if id.len() > 512 {
        return None;
    }
    let name = id.to_ascii_lowercase();
    if name.contains("hier") || name.contains("orgchart") || name.contains("orgchrt") {
        Some(Layout::Tree)
    } else if name.contains("process")
        || name.contains("flow")
        || name.contains("arrow")
        || name.contains("chevron")
    {
        Some(Layout::Process)
    } else if name.contains("list") {
        Some(Layout::List)
    } else {
        None
    }
}
fn arrange(
    i: usize,
    depth: usize,
    items: &mut [Item],
    order: &mut Vec<usize>,
    columns: &mut usize,
) -> Res<()> {
    if depth > 16 {
        return Err(LARGE.into());
    }
    order.push(i);
    items[i].depth = depth;
    let left = *columns;
    if items[i].children.is_empty() {
        *columns += 1;
    }
    for j in 0..items[i].children.len() {
        arrange(items[i].children[j], depth + 1, items, order, columns)?;
    }
    items[i].center = (left + *columns) as f64 * 0.5;
    Ok(())
}
pub(super) fn draw(xml: &str, layout: Option<&str>, b: Bounds, theme: &Palette) -> Res<Vec<Shape>> {
    let mut items = Vec::<Item>::new();
    let mut edges = Vec::new();
    let mut current = None;
    let mut mode = None;
    let mut vertical = false;
    let mut hint = |id: &str| {
        if id.len() <= 512
            && let Some(kind) = identify(id)
        {
            mode = Some(kind);
            vertical = id.to_ascii_lowercase().contains("vert");
        }
    };
    walk(xml, "dataModel", |n, p, e| {
        let last = p.last().map_or("", String::as_str);
        match (n, e) {
            ("pt", Open(a)) if last == "ptLst" => {
                if matches!(a.get("type"), "" | "node" | "asst") {
                    if a.get("modelId").len() > 128 || items.len() >= 128 {
                        return Err(LARGE.into());
                    }
                    current = Some(Item {
                        id: a.get("modelId").into(),
                        ..Default::default()
                    });
                }
            }
            ("prSet", Open(a)) => hint(a.get("loTypeId")),
            ("t", Text(t))
                if p.iter()
                    .rev()
                    .nth(1)
                    .is_some_and(|tag| matches!(tag.as_str(), "r" | "fld")) =>
            {
                if let Some(item) = &mut current {
                    append_label(&mut item.text, t)?;
                }
            }
            ("br", Open(_)) if last == "p" => {
                if let Some(item) = &mut current {
                    append_label(&mut item.text, "\n")?;
                }
            }
            ("p", Open(_)) if last == "t" => {
                if let Some(item) = &mut current
                    && !item.text.is_empty()
                {
                    append_label(&mut item.text, "\n")?;
                }
            }
            ("pt", Close) => {
                if let Some(item) = current.take()
                    && !item.text.trim().is_empty()
                {
                    items.push(item);
                }
            }
            ("cxn", Open(a)) if matches!(a.get("type"), "" | "parOf") => {
                let (src, dst) = (a.get("srcId"), a.get("destId"));
                if edges.len() >= 256 || src.len() > 128 || dst.len() > 128 {
                    return Err(LARGE.into());
                }
                let rank = a.get("srcOrd").parse::<u32>().unwrap_or(0);
                edges.push((rank, src.to_owned(), dst.to_owned()));
            }
            _ => {}
        }
        Ok(())
    })?;
    if let Some(xml) = layout {
        let _ = walk(xml, "layoutDef", |n, _, e| {
            if n == "layoutDef"
                && let Open(a) = e
            {
                hint(a.get("uniqueId"));
            }
            Ok(())
        });
    }
    if items.is_empty() {
        return Err(BAD.into());
    }
    edges.sort_by_key(|e| e.0);
    let mut roots = Vec::new();
    for (_, src, dst) in edges {
        let Some(child) = items.iter().position(|it| it.id == dst) else {
            continue;
        };
        if let Some(parent) = items.iter().position(|it| it.id == src) {
            if items[child].parent.replace(parent).is_some() {
                return Err(BAD.into());
            }
            items[parent].children.push(child);
        } else if !roots.contains(&child) {
            roots.push(child);
        }
    }
    for (i, it) in items.iter().enumerate() {
        if it.parent.is_none() && !roots.contains(&i) {
            roots.push(i);
        }
    }
    let mut order = Vec::new();
    let mut columns = 0;
    for i in roots {
        if items[i].parent.is_none() {
            arrange(i, 0, &mut items, &mut order, &mut columns)?;
        }
    }
    if order.len() != items.len() {
        return Err(BAD.into());
    }
    let levels = items.iter().map(|it| it.depth).max().unwrap_or(0) + 1;
    let mode = mode.unwrap_or(if levels > 1 {
        Layout::Tree
    } else {
        Layout::List
    });
    let n = items.len();
    let mut out = Vec::new();
    let mut nodes = Vec::new();
    if mode != Layout::Tree {
        columns = if mode == Layout::Process && !vertical && b.w > b.h {
            n
        } else if mode == Layout::List {
            n.div_ceil(6).min((b.w / 125.).max(1.) as usize)
        } else {
            1
        };
    }
    let rows = if mode == Layout::Tree {
        levels
    } else {
        n.div_ceil(columns)
    };
    let (dx, dy) = (b.w / columns as f64, b.h / rows as f64);
    let (w, h) = (
        dx * 0.86,
        dy * if mode == Layout::List { 0.84 } else { 0.64 },
    );
    if w < 8. || h < 8. {
        return Err(LARGE.into());
    }
    for (pos, &i) in order.iter().enumerate() {
        let item = &items[i];
        let (col, row) = if mode == Layout::Tree {
            (item.center, item.depth)
        } else {
            ((pos % columns) as f64 + 0.5, pos / columns)
        };
        let x = b.x + col * dx;
        let y = b.y + (row as f64 + 0.5) * dy;
        if mode == Layout::Tree
            && let Some(parent) = item.parent
        {
            let px = b.x + items[parent].center * dx;
            let mid = y - dy / 2.;
            out.push(path(
                b,
                vec![
                    point(px, y - dy + h / 2.),
                    point(px, mid),
                    point(x, mid),
                    point(x, y - h / 2.),
                ],
                0x8397ab,
                false,
            ));
        }
        if mode == Layout::Process && pos > 0 {
            let across = columns > 1;
            let (cx, cy) = if across {
                (x - dx / 2., y)
            } else {
                (x, y - dy / 2.)
            };
            let r = if across {
                (dx - w) * 0.32
            } else {
                (dy - h) * 0.32
            }
            .min(w.min(h) * 0.24);
            let at = |u: f64, v: f64| {
                if across {
                    point(cx + u * r, cy + v * r)
                } else {
                    point(cx + v * r, cy + u * r)
                }
            };
            out.push(path(
                b,
                vec![at(-1., -1.), at(1., 0.), at(-1., 1.)],
                0x688099,
                true,
            ));
        }
        let c = accent(theme, if mode == Layout::Tree { row } else { 0 });
        let mut node = label(
            bounds(x - w / 2., y - h / 2., w, h),
            item.text.clone(),
            (w * 0.15).min(h * 0.4).clamp(8., 26.),
        );
        node.fmt.fill = Some(c);
        node.fmt.style.font.bold = Some(true);
        if (c >> 16) * 3 + ((c >> 8) & 255) * 6 + (c & 255) < 1450 {
            node.fmt.style.font.color = Some(0xffffff);
        }
        nodes.push(node);
    }
    out.extend(nodes);
    Ok(out)
}
