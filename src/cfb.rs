use crate::{Document, LARGE, MIB, doc, grid::Grid, ppt, xls};
use std::io::{Read, Seek, SeekFrom};
type Res<T> = Result<T, String>;
const BAD: &str = "xls / doc / ppt の複合ファイルが不正か、途中で切れています";
pub(crate) const LOCKED: &str = "パスワード付き（暗号化）のファイルには対応していません";
pub(crate) const END: usize = 0xfffffffe;
pub(crate) const FREE: usize = 0xffffffff;

pub(crate) fn bytes<const N: usize>(d: &[u8], i: usize) -> Res<[u8; N]> {
    d.get(i..i + N)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| BAD.into())
}
pub(crate) fn word(d: &[u8], i: usize) -> Res<usize> {
    Ok(u16::from_le_bytes(bytes(d, i)?) as usize)
}
pub(crate) fn long(d: &[u8], i: usize) -> Res<usize> {
    Ok(u32::from_le_bytes(bytes(d, i)?) as usize)
}

// Consume each sector at most once, including directory and allocation tables.
fn claim(used: &mut [bool], id: usize) -> Res<()> {
    if std::mem::replace(used.get_mut(id).ok_or(BAD)?, true) {
        return Err(BAD.into());
    }
    Ok(())
}
fn chain(mut id: usize, fat: &[usize], used: &mut [bool], count: usize) -> Res<Vec<usize>> {
    let mut ids = Vec::new();
    while id != END {
        if ids.len() >= count {
            return Err(BAD.into());
        }
        claim(used, id)?;
        ids.push(id);
        id = *fat.get(id).ok_or(BAD)?;
    }
    if ids.len() != count && count != usize::MAX {
        return Err(BAD.into());
    }
    Ok(ids)
}
pub(crate) fn load(mut file: impl Read + Seek) -> Res<Document> {
    let mut h = [0; 512];
    file.read_exact(&mut h).map_err(|_| BAD)?;
    let size = match (word(&h, 26)?, word(&h, 30)?) {
        (3, 9) => 512,
        (4, 12) => 4096,
        _ => return Err(BAD.into()),
    };
    let len = file.seek(SeekFrom::End(0)).map_err(|_| BAD)? as usize;
    if word(&h, 28)? != 65534
        || word(&h, 32)? != 6
        || long(&h, 56)? != 4096
        || len > 512 * MIB as usize
        || len < 3 * size
    {
        return Err(BAD.into());
    }
    // Ignore bytes after the last complete sector. A chain that references
    // a partial sector still fails the same bounds check as a missing sector.
    let n = len / size - 1;
    let mut used = vec![false; n];
    let mut buffer = vec![0; size];
    let mut position = len;
    let mut read = |id: usize, dest: &mut [u8]| -> Res<()> {
        let start = (id + 1) * size;
        if start != position {
            file.seek(SeekFrom::Start(start as u64)).map_err(|_| BAD)?;
        }
        position = start + dest.len();
        file.read_exact(dest).map_err(|_| BAD.into())
    };
    let nf = long(&h, 44)?;
    let nd = long(&h, 72)?;
    let mut dif = long(&h, 68)?;
    if nf > n || nd > n || nf < n.div_ceil(size / 4) {
        return Err(BAD.into());
    }
    let mut sectors = Vec::new();
    for i in 0..=nd {
        let table = if i == 0 {
            &h[76..]
        } else {
            claim(&mut used, dif)?;
            read(dif, &mut buffer)?;
            dif = long(&buffer, size - 4)?;
            &buffer[..size - 4]
        };
        for j in (0..table.len()).step_by(4) {
            if sectors.len() == nf {
                break;
            }
            let id = long(table, j)?;
            claim(&mut used, id)?;
            sectors.push(id);
        }
    }
    if sectors.len() != nf || dif != END {
        return Err(BAD.into());
    }
    let mut fat = Vec::with_capacity(n);
    'tables: for id in sectors {
        read(id, &mut buffer)?;
        for j in (0..size).step_by(4) {
            if fat.len() == n {
                // Even optional picture streams must not have an allocated
                // final sector with only part of its contents on disk.
                if !len.is_multiple_of(size) && long(&buffer, j)? != FREE {
                    return Err(BAD.into());
                }
                break 'tables;
            }
            fat.push(long(&buffer, j)?);
        }
    }
    let dirs = chain(
        long(&h, 48)?,
        &fat,
        &mut used,
        if size == 512 {
            usize::MAX
        } else {
            long(&h, 40)?
        },
    )?;
    let per = size / 128;
    let mut seen = vec![false; dirs.len() * per];
    let mut pending = vec![0];
    let mut book = None;
    let (mut ppt_doc, mut current, mut slides_pictures) = (None, None, None);
    let mut word_doc = None;
    let mut tables = [None; 2];
    let mut pictures = None;
    let mut old = false;
    let mut root = (END, 0);
    // Follow siblings only at the root. Never descend into embedded storages.
    let mut entries = 0;
    while let Some(i) = pending.pop() {
        entries += 1;
        if entries > 65536 {
            return Err(LARGE.into());
        }
        claim(&mut seen, i)?;
        read(dirs[i / per], &mut buffer)?;
        let entry = bytes::<128>(&buffer, i % per * 128)?;
        let stream = (long(&entry, 116)?, long(&entry, 120)?);
        if size == 4096 && long(&entry, 124)? != 0 {
            return Err(LARGE.into());
        }
        if i == 0 {
            if entry[66] != 5 {
                return Err(BAD.into());
            }
            root = stream;
            let child = long(&entry, 76)?;
            if child != FREE {
                pending.push(child)
            }
            continue;
        }
        for j in [68, 72] {
            let sibling = long(&entry, j)?;
            if sibling != FREE {
                pending.push(sibling)
            }
        }
        if entry[66] != 2 {
            continue;
        }
        let l = word(&entry, 64)?;
        if !(2..=64).contains(&l) || l % 2 != 0 {
            return Err(BAD.into());
        }
        let name = String::from_utf16_lossy(
            &entry[..l - 2]
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        );
        match name.to_ascii_lowercase().as_str() {
            "encryptedpackage" => return Err(LOCKED.into()),
            "book" => old = true,
            "workbook" => book = Some(stream),
            "powerpoint document" => ppt_doc = Some(stream),
            "current user" => current = Some(stream),
            "pictures" => slides_pictures = Some(stream),
            "worddocument" => word_doc = Some(stream),
            "0table" => tables[0] = Some(stream),
            "1table" => tables[1] = Some(stream),
            "data" => pictures = Some(stream),
            _ => {}
        }
    }
    let mut mini_info = None;
    let mut stream = |(id, length): (usize, usize)| -> Res<Vec<u8>> {
        if length > len || length == 0 {
            return Err(BAD.into());
        }
        let mut data = Vec::new();
        if length >= 4096 {
            let ids = chain(id, &fat, &mut used, length.div_ceil(size))?;
            data.resize(length, 0);
            for (s, b) in ids.into_iter().zip(data.chunks_mut(size)) {
                read(s, b)?
            }
        } else {
            if mini_info.is_none() {
                if root.1 > len {
                    return Err(BAD.into());
                }
                let mini = chain(long(&h, 60)?, &fat, &mut used, long(&h, 64)?)?;
                let ids = chain(root.0, &fat, &mut used, root.1.div_ceil(size))?;
                let count = root.1 / 64;
                let mut mf = Vec::new();
                for s in mini {
                    read(s, &mut buffer)?;
                    for j in (0..size).step_by(4) {
                        if mf.len() == count {
                            break;
                        }
                        mf.push(long(&buffer, j)?);
                    }
                }
                mini_info = Some((ids, mf, vec![false; count]));
            }
            let (ids, mf, claimed) = mini_info.as_mut().ok_or(BAD)?;
            for m in chain(id, mf, claimed, length.div_ceil(64))? {
                read(ids[m * 64 / size], &mut buffer)?;
                let off = m * 64 % size;
                data.extend_from_slice(&buffer[off..off + 64]);
            }
            data.truncate(length);
        }
        Ok(data)
    };
    if let Some(id) = ppt_doc {
        let user = current.ok_or(ppt::BAD)?;
        if user.1 > 65536 {
            return Err(LARGE.into());
        }
        let edit = ppt::current_edit(&stream(user)?)?;
        let data = stream(id)?;
        return ppt::parse(&data, edit, || slides_pictures.and_then(|p| stream(p).ok()))
            .map(Document::Slides);
    }
    if let Some(w) = word_doc {
        let data = stream(w)?;
        let table = doc::table_index(&data)?;
        let table = stream(tables[table].ok_or(doc::BAD)?)?;
        return doc::parse(&data, &table, || pictures.and_then(|p| stream(p).ok()))
            .map(Document::Word);
    }
    let data = stream(book.ok_or(if old {
        xls::OLD
    } else {
        "Workbook、WordDocument、PowerPoint Document が見つかりません"
    })?)?;
    xls::workbook(&data).map(Grid::from).map(Document::Excel)
}

#[cfg(test)]
pub(crate) mod fixture {
    use super::{END, FREE};
    pub(crate) fn w(v: usize) -> [u8; 2] {
        (v as u16).to_le_bytes()
    }
    pub(crate) fn l(v: usize) -> [u8; 4] {
        (v as u32).to_le_bytes()
    }
    pub(crate) fn words(a: &[usize]) -> Vec<u8> {
        a.iter().flat_map(|&v| w(v)).collect()
    }
    pub(crate) fn set(b: &mut [u8], i: usize, v: usize) {
        b[i..i + 4].copy_from_slice(&l(v))
    }
    pub(crate) fn directory(b: &mut [u8], name: &str, kind: u8, sector: usize, len: usize) {
        let chars: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        b[..chars.len()].copy_from_slice(&chars);
        b[64] = (chars.len() + 2) as u8;
        b[66] = kind;
        set(b, 68, FREE);
        set(b, 72, FREE);
        set(b, 76, if kind == 5 { 1 } else { FREE });
        set(b, 116, sector);
        set(b, 120, len);
    }
    pub(crate) fn cfb(data: &[u8], mini: bool, size: usize, name: &str) -> Vec<u8> {
        let count = if mini { 2 } else { 4096 / size };
        let mut b = vec![0; (3 + count) * size];
        b[..8].copy_from_slice(&[208, 207, 17, 224, 161, 177, 26, 225]);
        b[26..34].copy_from_slice(&words(&[
            if size == 512 { 3 } else { 4 },
            65534,
            size.trailing_zeros() as usize,
            6,
        ]));
        if size == 4096 {
            set(&mut b, 40, 1)
        }
        set(&mut b, 44, 1);
        set(&mut b, 48, 1);
        set(&mut b, 56, 4096);
        set(&mut b, 60, if mini { 2 } else { END });
        set(&mut b, 64, mini as usize);
        set(&mut b, 68, END);
        b[80..512].fill(255);
        b[size..size * 2].fill(255);
        set(&mut b, size, FREE - 2);
        set(&mut b, size + 4, END);
        directory(
            &mut b[size * 2..],
            "Root Entry",
            5,
            if mini { 3 } else { END },
            if mini { size } else { 0 },
        );
        directory(
            &mut b[size * 2 + 128..],
            name,
            2,
            if mini { 0 } else { 2 },
            if mini { data.len() } else { 4096 },
        );
        if mini {
            set(&mut b, size + 8, END);
            set(&mut b, size + 12, END);
            let n = data.len().div_ceil(64);
            for j in 0..n {
                set(
                    &mut b,
                    size * 3 + j * 4,
                    if j + 1 == n { END } else { j + 1 },
                )
            }
        } else {
            for j in 0..count {
                set(
                    &mut b,
                    size + 8 + j * 4,
                    if j + 1 == count { END } else { j + 3 },
                )
            }
        }
        let start = if mini { size * 4 } else { size * 3 };
        b[start..start + data.len()].copy_from_slice(data);
        b
    }
}
