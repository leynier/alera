//! The length-delimited fields of the runtime's protobuf blobs, after T3
//! Code's `protoFields`. Other wire types are skipped; malformed input reads
//! as `None`.

pub(crate) fn fields(bytes: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    let mut fields = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let key = varint(bytes, &mut offset)?;
        match key % 8 {
            0 => {
                varint(bytes, &mut offset)?;
            }
            1 => offset = offset.checked_add(8)?,
            5 => offset = offset.checked_add(4)?,
            2 => {
                let length = usize::try_from(varint(bytes, &mut offset)?).ok()?;
                let end = offset.checked_add(length)?;
                fields.push((key / 8, bytes.get(offset..end)?));
                offset = end;
            }
            _ => return None,
        }
    }
    (offset == bytes.len()).then_some(fields)
}

fn varint(bytes: &[u8], offset: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*offset)?;
        *offset += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_length_delimited_fields_and_skips_scalars() {
        // field 1 varint 150, field 2 "hi", field 3 fixed32.
        let bytes = [0x08, 0x96, 0x01, 0x12, 0x02, b'h', b'i', 0x1d, 1, 2, 3, 4];
        assert_eq!(fields(&bytes).unwrap(), vec![(2, &b"hi"[..])]);
        assert!(fields(&[0x12, 0x05, b'h']).is_none());
        assert!(fields(&[0x1d, 1]).is_none());
    }
}
