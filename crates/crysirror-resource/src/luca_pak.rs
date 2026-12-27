// SPDX-License-Identifier: MPL-2.0
//! LUCA System sector archives. Native numeric IDs are local to a mount.
//! Harmonia FHD Win64 reads the descriptor list and aligned directory at
//! RVA 0xE6470, binds names at 0xE6170 and consumes sector/size pairs at 0xE6720.
use crate::{Archive, ArchiveEntry, ArchiveFormat, DecodeContext, Probe, read_exact_at, subrange};
use anyhow::{Context, Result, ensure};
use crysirror_core::{
    path::{Mount, VfsPath},
    service::AssetReader,
    state::ClientId,
};
use std::{collections::BTreeMap, sync::Arc};

pub struct LucaPak;
const PREFIX: usize = 34;

fn word(data: &[u8], pos: usize) -> u32 {
    u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap())
}

fn prefix(source: &dyn AssetReader) -> Result<Option<[u8; PREFIX]>> {
    let total = source.len()?;
    if total < PREFIX as u64 {
        return Ok(None);
    }
    let mut bytes = [0; PREFIX];
    read_exact_at(source, 0, &mut bytes)?;
    let size = word(&bytes, 0);
    let count = word(&bytes, 4);
    let unit = word(&bytes, 12);
    let valid = matches!(unit, 4 | 2048)
        && size % unit == 0
        && u64::from(size) <= total
        && count > 0
        && count <= size / 8
        && word(&bytes, 8).checked_add(count - 1).is_some()
        && matches!(bytes[32], 1..=8)
        && matches!(bytes[33], 6 | 7)
        && bytes[20..32] == [0; 12];
    Ok(valid.then_some(bytes))
}

impl ArchiveFormat for LucaPak {
    fn id(&self) -> &'static str {
        "luca/pak"
    }
    fn probe(&self, source: &dyn AssetReader) -> Result<Probe> {
        Ok(if prefix(source)?.is_some() {
            Probe { confidence: 80 }
        } else {
            Probe::NO
        })
    }

    fn open(&self, source: Arc<dyn AssetReader>, cx: &DecodeContext) -> Result<Box<dyn Archive>> {
        cx.check_cancelled()?;
        let h = prefix(source.as_ref())?.context("unsupported LUCA PAK header")?;
        let size = word(&h, 0) as usize;
        let count = word(&h, 4) as usize;
        let first = word(&h, 8);
        let unit = u64::from(word(&h, 12));
        ensure!(
            size as u64 <= cx.limits.max_index_size && count <= cx.limits.max_entries,
            "LUCA PAK index budget"
        );
        let descriptors = usize::from(h[32]);
        let start = (PREFIX + 6 * descriptors).next_multiple_of(4);
        let table = start + 4;
        let rows = table
            .checked_add(count * 8)
            .context("LUCA directory size")?;
        let fixed = rows
            .checked_add(if h[33] & 1 != 0 {
                count.checked_mul(12).context("LUCA dimensions")?
            } else {
                0
            })
            .context("LUCA directory size")?;
        ensure!(fixed < size, "truncated LUCA PAK directory");
        let mut data = vec![0; size];
        data[..PREFIX].copy_from_slice(&h);
        read_exact_at(source.as_ref(), PREFIX as u64, &mut data[PREFIX..])?;
        let names = word(&data, start) as usize;
        let extra = word(&h, 16) as usize;
        ensure!(
            names >= fixed && (extra == 0 && names == fixed || extra == fixed),
            "LUCA PAK name table overlaps index"
        );
        let mut end = size;
        // In image banks attribute 1 is the base image for a differential
        // picture (Harmonia RVA 0x1E9FF0, lookup via 0xCBF90). Preserve
        // the word without giving it picture semantics in other banks.
        let mut links = None;
        // Win64 0x1539B0 sign-extends the low byte of attribute 2.
        // Keep the raw byte here. Its units depend on the bank.
        let mut attr2 = None;
        let mut variants = None;
        // Attribute 10 is an opaque 64-bit entry tag. The FHD scenario
        // loader compares it with the saved tag through 0xCBF90.
        let mut tags = None;
        for at in (PREFIX..PREFIX + descriptors * 6).step_by(6) {
            let width = data[at + 1] as usize;
            let offset = word(&data, at + 2) as usize;
            ensure!(
                width != 0 && offset > names && offset <= size && count <= (size - offset) / width,
                "LUCA PAK attribute range"
            );
            if data[at] == 1 && width == 2 {
                ensure!(links.replace(offset).is_none(), "duplicate LUCA link table");
            }
            if data[at] == 2 && width == 1 {
                ensure!(
                    attr2.replace(offset).is_none(),
                    "duplicate LUCA attribute 2"
                );
            }
            if data[at] == 3 && width == 1 {
                ensure!(
                    variants.replace(offset).is_none(),
                    "duplicate LUCA variant table"
                );
            }
            if data[at] == 10 && width == 8 {
                ensure!(tags.replace(offset).is_none(), "duplicate LUCA tag table");
            }
            end = end.min(offset);
        }
        let mut strings = data[names..end].split(|b| *b == 0);
        let mut entries = Vec::with_capacity(count);
        let mut lookup = BTreeMap::new();
        let mut offsets = Vec::with_capacity(count);
        let mut prev = size as u64;
        let total = source.len()?;
        for index in 0..count {
            if index % 256 == 0 {
                cx.check_cancelled()?;
            }
            let id = first + index as u32;
            let path = std::str::from_utf8(strings.next().context("missing LUCA name")?)?;
            ensure!(
                !path.is_empty()
                    && !path.contains(['/', '\\'])
                    && !path.chars().any(char::is_control)
                    && VfsPath::new(Mount::Asset, path)?.relative() == path,
                "invalid LUCA name at {id}"
            );
            ensure!(
                lookup.insert(path.to_ascii_lowercase(), id).is_none(),
                "duplicate LUCA name at {id}"
            );
            let at = table + index * 8;
            let offset = u64::from(word(&data, at)) * unit;
            let len = u64::from(word(&data, at + 4));
            ensure!(
                len > 0
                    && len <= cx.limits.max_entry_size
                    && offset >= prev
                    && offset + len <= total,
                "LUCA PAK entry {id} range"
            );
            prev = offset + len;
            offsets.push(offset);
            let link = links.map(|pos| {
                let at = pos + 2 * index;
                u16::from_le_bytes([data[at], data[at + 1]])
            });
            let mut metadata = serde_json::Value::Null;
            if let Some(id) = link.filter(|v| *v != 0) {
                metadata["luca_link"] = id.into();
            }
            if let Some(n) = attr2.map(|pos| data[pos + index]).filter(|v| *v != 0) {
                metadata["luca_attr2"] = n.into();
            }
            if let Some(n) = variants.map(|pos| data[pos + index]).filter(|v| *v != 0) {
                metadata["luca_variants"] = n.into();
            }
            if let Some(pos) = tags {
                let at = pos + 8 * index;
                metadata["luca_tag"] = u64::from_le_bytes(data[at..at + 8].try_into()?).into();
            }
            entries.push(ArchiveEntry {
                id,
                path: path.to_owned(),
                size: len,
                stored_size: len,
                metadata,
            });
        }
        ensure!(
            strings.next() == Some(&[][..]) && strings.next().is_none(),
            "LUCA PAK name terminator"
        );
        Ok(Box::new(Pak {
            source,
            client: cx.client,
            first,
            entries,
            lookup,
            offsets,
        }))
    }
}

struct Pak {
    source: Arc<dyn AssetReader>,
    client: ClientId,
    first: u32,
    entries: Vec<ArchiveEntry>,
    lookup: BTreeMap<String, u32>,
    offsets: Vec<u64>,
}

impl Archive for Pak {
    fn entries(&self) -> &[ArchiveEntry] {
        &self.entries
    }
    fn entry_metadata(&self, id: u32) -> serde_json::Value {
        id.checked_sub(self.first)
            .and_then(|slot| self.entries.get(slot as usize))
            .map(|entry| entry.metadata.clone())
            .unwrap_or_default()
    }
    fn resolve(&self, path: &str) -> Option<u32> {
        self.lookup.get(&path.to_ascii_lowercase()).copied()
    }
    fn open(&self, id: u32, cx: &DecodeContext) -> Result<Arc<dyn AssetReader>> {
        cx.check_cancelled()?;
        ensure!(cx.client == self.client, "LUCA PAK client mismatch");
        let slot = id.checked_sub(self.first).context("LUCA PAK id")? as usize;
        let entry = self.entries.get(slot).context("LUCA PAK id")?;
        ensure!(entry.size <= cx.limits.max_entry_size, "LUCA entry budget");
        subrange(self.source.clone(), self.offsets[slot], entry.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crysirror_core::service::MemoryAssetReader;
    fn pak() -> Vec<u8> {
        let mut b = vec![0; 76];
        for (at, v) in [
            (0, 72u32),
            (4, 1),
            (8, 990),
            (12, 4),
            (36, 61),
            (40, 52),
            (44, 18),
            (48, 4),
        ] {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[32..36].copy_from_slice(&[1, 6, 10, 8]);
        b[52..61].copy_from_slice(b"test.bin\0");
        b[72..76].copy_from_slice(b"data");
        b
    }
    fn open(data: Vec<u8>, cx: &DecodeContext) -> Result<Box<dyn Archive>> {
        LucaPak.open(Arc::new(MemoryAssetReader(data.into())), cx)
    }
    #[test]
    fn native_ids_and_scoped_subranges() -> Result<()> {
        let mut cx = DecodeContext::new(ClientId(2));
        let archive = open(pak(), &cx)?;
        assert_eq!(archive.resolve("TEST.BIN"), Some(990));
        assert_eq!(archive.entries()[0].id, 990);
        assert_eq!(
            crate::read_all(archive.open(990, &cx)?.as_ref(), 4)?,
            b"data"
        );
        assert!(archive.open(0, &cx).is_err());
        assert!(archive.open(990, &DecodeContext::new(ClientId(3))).is_err());
        cx.limits.max_entry_size = 3;
        assert!(archive.open(990, &cx).is_err());
        cx.limits.max_index_size = 71;
        cx.limits.max_entry_size = 4;
        assert!(open(pak(), &cx).is_err());
        Ok(())
    }
    #[test]
    fn entry_tag_preserves_all_bits_at_an_unaligned_offset() -> Result<()> {
        let mut data = pak();
        let tag = 0xfedcba9876543210u64;
        data[61..69].copy_from_slice(&tag.to_le_bytes());
        let archive = open(data, &DecodeContext::new(ClientId(1)))?;
        assert_eq!(archive.entry_metadata(990)["luca_tag"].as_u64(), Some(tag));
        assert!(archive.entry_metadata(991).is_null());
        Ok(())
    }
    #[test]
    fn link_words_do_not_change_payload_ids() -> Result<()> {
        let mut data = pak();
        data[34..36].copy_from_slice(&[1, 2]);
        data[61..63].copy_from_slice(&1013u16.to_le_bytes());
        let cx = DecodeContext::new(ClientId(1));
        let archive = open(data, &cx)?;
        assert_eq!(archive.entry_metadata(990)["luca_link"], 1013);
        assert!(archive.entry_metadata(1013).is_null());
        let mut data = pak();
        data[34..36].copy_from_slice(&[3, 1]);
        data[61] = 3;
        let archive = open(data, &cx)?;
        assert_eq!(archive.entry_metadata(990)["luca_variants"], 3);
        assert!(archive.entry_metadata(990)["luca_link"].is_null());
        Ok(())
    }
    #[test]
    fn attribute_two_retains_raw_bytes_and_scoped_ids() -> Result<()> {
        let mut data = pak();
        data[34..36].copy_from_slice(&[2, 1]);
        data[61] = 0xe8;
        let archive = open(data, &DecodeContext::new(ClientId(1)))?;
        assert_eq!(archive.entry_metadata(990)["luca_attr2"], 0xe8);
        for id in [989, 991, u32::MAX] {
            assert!(archive.entry_metadata(id).is_null());
        }
        Ok(())
    }
    #[test]
    fn damaged_offsets_names_and_payloads_fail() {
        let cx = DecodeContext::new(ClientId(2));
        for (at, value) in [
            (32, 9),
            (36, 1),
            (40, 55),
            (44, 17),
            (48, 5),
            (52, b'/'),
            (60, b'x'),
        ] {
            let mut data = pak();
            data[at] = value;
            assert!(open(data, &cx).is_err(), "{at}");
        }
        for end in 0..76 {
            assert!(open(pak()[..end].to_vec(), &cx).is_err());
        }
    }
}
