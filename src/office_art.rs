// Shared binary drawing records used by Word and PowerPoint.
use crate::cfb::{long, word};

pub(crate) fn record<'a>(bytes: &mut &'a [u8]) -> Option<(usize, usize, &'a [u8])> {
    let end = 8 + long(bytes, 4).ok()?;
    let item = (
        word(bytes, 0).ok()? >> 4,
        word(bytes, 2).ok()?,
        bytes.get(8..end)?,
    );
    *bytes = &bytes[end..];
    Some(item)
}
// OfficeArt stores signed 16.16 fractions in top, bottom, left, right order.
pub(crate) fn crop_property(crop: &mut [f32; 4], id: usize, value: usize) {
    if (0x100..=0x103).contains(&id) {
        crop[[1, 3, 0, 2][id - 0x100]] = (value as i32 as f32 / 65536.).clamp(-100., 1.);
    }
}

pub(crate) fn blip(mut records: &[u8]) -> Option<&[u8]> {
    for _ in 0..16 {
        let (instance, tag, payload) = record(&mut records)?;
        match tag {
            0xf01d | 0xf01e | 0xf02a => {
                let uid = if instance & 1 == 0 { 16 } else { 32 };
                return payload.get(uid + 1..);
            }
            0xf007 => records = payload.get(36 + *payload.get(33)? as usize..)?,
            _ => {}
        }
    }
    None
}

pub(crate) fn picture_store<'a>(
    data: &'a [u8],
    bytes: &mut &'a [u8],
) -> Option<Vec<Option<&'a [u8]>>> {
    let mut images = Vec::new();
    let (_, 0xf000, mut group) = record(bytes)? else {
        return None;
    };
    while let Some((_, tag, mut store)) = record(&mut group) {
        if tag != 0xf001 {
            continue;
        }
        while let Some((_, kind, payload)) = record(&mut store) {
            if images.len() >= 4096 {
                return None;
            }
            let picture = if kind == 0xf007 {
                let embedded = payload.get(36 + *payload.get(33)? as usize..)?;
                if embedded.is_empty() {
                    data.get(long(payload, 28).ok()?..).and_then(blip)
                } else {
                    blip(embedded)
                }
            } else {
                None
            };
            images.push(picture);
        }
    }
    Some(images)
}
