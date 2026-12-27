// SPDX-License-Identifier: MPL-2.0
//! Exercise the parser phase in the installed Linux player. Resolve ELF
//! relative pointers and supply arena allocation, TLS and libc in the guest.
//! Compare the raw UTF-16 buffer, tag records and per-unit span properties.
use crysirror_guest_x64::{Files, Machine, Out, Stat};
use std::sync::Arc;
struct Empty;
impl Files for Empty {
    fn read(&self, _: &str) -> Option<Arc<Vec<u8>>> {
        None
    }
    fn stat(&self, _: &str) -> Option<Stat> {
        None
    }
}
fn player_image() -> Result<(Machine, u64), Box<dyn std::error::Error>> {
    let mut m = Machine::new(Box::new(Empty), false)?;
    let base = 0x100000000;
    let player = std::fs::read(std::env::var("UNITY_TEXT_LINUX")?)?;

    assert!(player.starts_with(b"\x7fELF") && player.len() >= 0x3123be8);
    m.map(0, 4096)?;
    m.map(base, 0x3280000)?;
    m.write(base, &player[..0x809130])?;
    m.write(base + 0x80a130, &player[0x809130..0x3064880])?;
    m.write(base + 0x3066880, &player[0x3064880..0x3103bb8])?;
    m.write(base + 0x3106bb8, &player[0x3103bb8..0x3123be8])?;
    for row in player[0x3d38..0x1ae440].chunks_exact(24) {
        let get = |i: usize| u64::from_le_bytes(row[i..i + 8].try_into().unwrap());
        if get(8) == 8 {
            m.w64(base + get(0), base + get(16))?;
        }
    }
    for off in [0x30641d0, 0x3064850] {
        m.write(
            base + off,
            &[0x48, 0x89, 0xf8, 0x48, 0x89, 0xd1, 0xf3, 0xa4, 0xc3],
        )?;
    }
    m.write(
        base + 0x30641f0,
        &[0x57, 0x89, 0xf0, 0x48, 0x89, 0xd1, 0xf3, 0xaa, 0x58, 0xc3],
    )?;
    m.write(base + 0x3016f80, &[0xb0, 1, 0xc3])?;
    for off in [0x30641b0, 0x3064660, 0x3064670] {
        m.write(base + off, &[0x31, 0xc0, 0xc3])?;
    }
    let sizes = Arc::new(std::sync::Mutex::new(
        std::collections::BTreeMap::<u64, u64>::new(),
    ));
    for (off, reg) in [(0x301b5e0, 6usize), (0x301c290, 2usize)] {
        let allocs = sizes.clone();
        let h = m.provide(
            &format!("alloc{off}"),
            Arc::new(move |m| {
                let n = m.reg(reg);
                assert!(n < 0x100000, "alloc {n:x}");
                let ptr = m.alloc(n.max(24))?;
                let mut sizes = allocs.lock().unwrap();
                if reg == 2 {
                    let old = m.reg(6);
                    if old != 0 && old != 0xffffffff {
                        let l = sizes.get(&old).expect("known");
                        let buf = m.read(old, n.min(*l) as usize)?;
                        m.write(ptr, &buf)?;
                    }
                }
                sizes.insert(ptr, n);
                Ok(Out::Ret(ptr))
            }),
        );
        let mut jmp = vec![0x48, 0xb8];
        jmp.extend(h.to_le_bytes());
        jmp.extend([0xff, 0xe0]);
        m.write(base + off, &jmp)?;
    }
    let mut tls = vec![0x48, 0xb8];
    tls.extend((base + 0x3270000u64).to_le_bytes());
    tls.push(0xc3);
    m.write(base + 0x30655d0, &tls)?;
    m.write(base + 0x3065530, &[0x31, 0xc0, 0xc3])?;
    m.write(
        base + 0x3064140,
        &[
            0x31, 0xc0, 0x48, 0xc7, 0xc1, 255, 255, 255, 255, 0xf2, 0xae, 0x48, 0xf7, 0xd1, 0x48,
            0x8d, 0x41, 0xff, 0xc3,
        ],
    )?;
    m.executable(base + 0x80a000, 0x285c000)?;
    Ok((m, base))
}
#[test]
#[ignore = "requires Linux x64 UnityPlayer.so 6000.7.0f1"]
fn original_textcore_links() -> Result<(), Box<dyn std::error::Error>> {
    let (mut m, base) = player_image()?;
    m.start()?;

    let cases = [
        "abcd",
        "a<link=\"id\">hi</link>b",
        "a<link=id>hi</link>b",
        "a<a href=\"abc\">hi</a>b",
        "a<link>hi</link>b",
        "<link=\"first\">a</link><link=\"b\">bd</link>",
        "<link=x>a</link> <link=x>b</link>",
        "a<link=name>bc",
        "<link=x></link>b",
        "<link=x>a<link=y>b</link>c</link>",
        "<a href=\"https://a.com?a=3\">go</a>",
        "<a href=abc>g</a>",
        "<a href='ab'>g</a>",
        "<a>hi</a>",
        "<a=\"hi\">x</a>",
        "<LINK=\"TAG\">x</LINK>",
        "a</link>b",
        "a<x>test</x>",
        "<link=\"a b\">🚲</link>",
        "<link=username name>z</link>",
        "<link=xy>abc\nx</link>",
        "<link=x>ab<br>cd</link>",
        "<a href=g><link=x>z</link>q</a>",
        "<noparse><link=x>z</link></noparse>",
    ];
    for text in cases {
        let p = m.alloc(65536)?;
        let units = text.encode_utf16().collect::<Vec<_>>();
        m.write(
            p + 0x1000,
            &units
                .iter()
                .copied()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        )?;
        m.w64(p + 0x218, p + 0x1000)?;
        m.w32(p + 0x220, units.len() as u32)?;
        m.w32(p + 0x279, 1)?;
        m.w32(p + 0x24c, 1280)?;
        m.w32(p + 0x274, 0xaffe1234)?;
        m.w32(p + 0x27c, u32::MAX)?;
        m.set(7, p);
        m.call(base + 0x1a21380, &[])?;

        let parsed = super::parse(&units).unwrap();
        let n = (m.r32(p + 0xa0)? as u16 >> 5) as usize;
        let a = m.r64(p + 0xb0)?;
        assert_eq!(n, parsed.text.len(), "{text:?}");
        let actual = m.read(a, n * 2)?;
        assert_eq!(
            actual,
            parsed
                .text
                .iter()
                .copied()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
            "{text:?}"
        );
        m.set(7, p);
        m.call(base + 0x1a33f70, &[])?;
        assert_eq!(m.r64(p + 0x1c8)? as usize, parsed.records.len(), "{text:?}");
        for (i, record) in parsed.records.iter().enumerate() {
            let r = m.r64(p + 0x1b8)? + i as u64 * 0x30;
            assert_eq!(m.r32(r)?, if record.hyper { 0 } else { 15 }, "{text:?}");
            let ptr = m.r64(r + 8)?;
            assert_eq!(m.r64(r + 0x18)? as usize, record.value.len(), "{text:?}");
            if !record.value.is_empty() {
                assert_eq!(
                    m.read(ptr, record.value.len() * 2)?,
                    record
                        .value
                        .iter()
                        .copied()
                        .flat_map(u16::to_le_bytes)
                        .collect::<Vec<_>>(),
                    "{text:?}"
                );
            }
            let start = m.r32(r + 0x28)? as i32;
            let len = m.r32(r + 0x2c)? as usize;
            assert_eq!(
                (start >= 0).then(|| start as usize..start as usize + len),
                record.range,
                "{text:?}"
            );
        }
        let mut props = vec![(-1, 0xaffe1234u32); n];
        for k in 0..m.r64(p + 0x1a8)? {
            let s = m.r64(p + 0x198)? + k * 0x108;
            let start = m.r32(s)? as usize;
            let len = m.r32(s + 4)? as usize;
            props[start..start + len].fill((m.r32(s + 0x3c)? as i32, m.r32(s + 0x1c)?));
        }
        for (i, original) in props.into_iter().enumerate() {
            let link = parsed.links.iter().find(|l| l.range.contains(&(i as i32)));
            assert_eq!(
                original,
                (
                    link.map_or(-1, |l| l.id),
                    link.and_then(|l| l.tint)
                        .map_or(0xaffe1234, u32::from_le_bytes)
                ),
                "{text:?} {i}"
            );
        }
    }
    eprintln!("TextCore original link parser OK {} cases", cases.len());
    Ok(())
}

#[test]
#[ignore = "requires Linux 6000.7.0f1 and ICU_PACKAGE"]
fn original_textcore_icu() -> Result<(), Box<dyn std::error::Error>> {
    let (mut m, base) = player_image()?;
    // Single-threaded guest libc, TLS, inert log destinations and span cleanup.
    // Keep both the player loader and its ICU common-data functions intact.
    m.write(base + 0x12db9d0, &[0xc3])?;
    m.write(base + 0x3058590, &[0xc3])?;
    let h = m.provide(
        "malloc",
        Arc::new(move |m| {
            let n = m.reg(7);
            Ok(Out::Ret(m.alloc(n)?))
        }),
    );
    let mut jmp = vec![0x48, 0xb8];
    jmp.extend(h.to_le_bytes());
    jmp.extend([0xff, 0xe0]);
    m.write(base + 0x30641a0, &jmp)?;
    for off in [
        0x30647f0, 0x3064810, 0x30647c0, 0x3064790, 0x30647a0, 0x30647d0, 0x3064880, 0x3064860,
    ] {
        m.write(base + off, &[0x31, 0xc0, 0xc3])?;
    }
    m.write(
        base + 0x3064d50,
        &[
            0x83, 0x3f, 0, 0x75, 0x0d, 0xc6, 0x07, 1, 0x48, 0x83, 0xec, 8, 0xff, 0xd6, 0x48, 0x83,
            0xc4, 8, 0x31, 0xc0, 0xc3,
        ],
    )?;
    let mut get = vec![0x48, 0xb8];
    get.extend((base + 0x3270000u64).to_le_bytes());
    get.extend([0x0f, 0xb7, 0xff, 0x48, 0x01, 0xf8, 0xc3]);
    m.write(base + 0x30655d0, &get)?;
    m.write(base + 0x3037260, &[0x31, 0xc0, 0xc3])?;
    m.start()?;
    let p = m.alloc(256)?;
    let holder = m.alloc(64)?;
    m.w64(base + 0x3172b80, holder)?;
    let bytes = std::fs::read(std::env::var("ICU_PACKAGE")?)?;
    let mut data = vec![0; 8];
    data.extend_from_slice(&bytes);
    let buf = m.alloc(data.len() as u64 + 32)?;
    let scratch = m.alloc(data.len() as u64 + 32)?;
    let mut bad = bytes[..32].to_vec();
    bad[16] = 4;
    for (payload, expected) in [
        (&[][..], false),
        (&[0; 64][..], false),
        (&bad, false),
        (&data, true),
        (&[0; 64][..], true),
    ] {
        m.w64(holder, scratch)?;
        m.w64(holder + 24, 2 * (data.len() as u64 + 16))?;
        m.write(buf, payload)?;
        m.w64(p, buf)?;
        m.w32(p + 8, payload.len() as u32)?;
        m.set(7, p);
        let result = m.call(base + 0x1a37ef0, &[])? as u8;
        assert_eq!(result, u8::from(expected));
        assert_eq!(m.r32(base + 0x3172b41)? & 255, u32::from(expected));
    }
    assert_eq!(m.r64(holder + 16)? as usize, data.len());
    eprintln!("TextCore ICU load, retry and reuse OK");
    Ok(())
}
