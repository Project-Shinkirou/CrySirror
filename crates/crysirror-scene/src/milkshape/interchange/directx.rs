// SPDX-License-Identifier: MPL-2.0
//! DirectX .x 0302/0303. Token IDs and matrix/key conventions follow
//! CXMeshFileLoader.cpp from the same pinned Irrlicht tree.
use super::*;
use anyhow::bail;
#[derive(Clone, Copy, Debug, PartialEq)]
enum Token<'a> {
    Word(&'a [u8]),
    Number(f64),
    Open,
    Close,
    Other,
}
use Token::*;

fn lex(bytes: &[u8]) -> Result<Vec<Token<'_>>> {
    ensure!(
        bytes.len() >= 16 && matches!(&bytes[4..8], b"0302" | b"0303"),
        "invalid X header"
    );
    let wide = match &bytes[12..16] {
        b"0032" => false,
        b"0064" => true,
        _ => bail!("X number width"),
    };
    let mut r = Reader(&bytes[16..]);
    let mut tokens = Vec::new();
    const MAX: usize = 2_000_000;
    match &bytes[8..12] {
        b"txt " => {
            while !r.0.is_empty() {
                ensure!(tokens.len() < MAX, "X token budget");
                if r.0.starts_with(b"//") || r.0[0] == b'#' {
                    let n = r.0.iter().position(|&c| c == b'\n').unwrap_or(r.0.len());
                    r.take(n)?;
                    continue;
                }
                let t = match r.0[0] {
                    b'{' => {
                        r.byte()?;
                        Open
                    }
                    b'}' => {
                        r.byte()?;
                        Close
                    }
                    b'"' => {
                        r.byte()?;
                        let n =
                            r.0.iter()
                                .position(|&c| c == b'"')
                                .context("unterminated X name")?;
                        let word = r.take(n)?;
                        r.byte()?;
                        Word(word)
                    }
                    c if c.is_ascii_whitespace() || b",;".contains(&c) => {
                        r.byte()?;
                        continue;
                    }
                    _ => {
                        let n =
                            r.0.iter()
                                .position(|c| c.is_ascii_whitespace() || b"{},;\"".contains(c))
                                .unwrap_or(r.0.len());
                        Word(r.take(n)?)
                    }
                };
                tokens.push(t);
            }
        }
        b"bin " => {
            while !r.0.is_empty() {
                ensure!(tokens.len() < MAX, "X token budget");
                let tag = r.short()?;
                let t = match tag {
                    1 | 2 => {
                        let n = r.int()?;
                        let name = r.take(n)?;
                        if tag == 2 {
                            r.take(2)?;
                        }
                        Word(name.strip_suffix(&[0]).unwrap_or(name))
                    }
                    3 => Number(r.int()? as f64),
                    5 => {
                        r.take(16)?;
                        Other
                    }
                    6 | 7 => {
                        let n = r.int()?;
                        ensure!(n <= MAX - tokens.len(), "X list size");
                        for _ in 0..n {
                            tokens.push(Number(if tag == 6 {
                                r.int()? as f64
                            } else if wide {
                                f64::from_le_bytes(r.take(8)?.try_into()?)
                            } else {
                                f64::from(r.f()?)
                            }));
                        }
                        continue;
                    }
                    10 => Open,
                    11 => Close,
                    19 | 20 => continue,
                    31 => Word(b"template"),
                    12..=18 | 40..=52 => Other,
                    _ => bail!("invalid X token {tag}"),
                };
                tokens.push(t);
            }
        }
        _ => bail!("unsupported X stream encoding"),
    }
    Ok(tokens)
}
struct Stream<'a, 'b>(&'a [Token<'b>]);
impl<'b> Stream<'_, 'b> {
    fn take(&mut self) -> Result<Token<'b>> {
        let (t, tail) = self.0.split_first().context("short X stream")?;
        self.0 = tail;
        Ok(*t)
    }
    fn word(&mut self) -> Result<&'b [u8]> {
        let Word(s) = self.take()? else {
            bail!("X identifier expected")
        };
        ensure!(s.len() <= 1024, "X identifier too long");
        Ok(s)
    }
    fn closed(&mut self) -> bool {
        if self.0.first() == Some(&Close) {
            self.0 = &self.0[1..];
            true
        } else {
            false
        }
    }
    fn open(&mut self) -> Result<Option<&'b [u8]>> {
        let name = if self.0.first() == Some(&Open) {
            None
        } else {
            Some(self.word()?)
        };
        ensure!(self.take()? == Open, "X opening brace expected");
        Ok(name)
    }
    fn skip(&mut self) -> Result<()> {
        let mut n = 1;
        while n > 0 {
            match self.take()? {
                Open => n += 1,
                Close => n -= 1,
                _ => {}
            }
        }
        Ok(())
    }
    fn number(&mut self) -> Result<f64> {
        let n = match self.take()? {
            Number(n) => n,
            Word(s) if s.len() <= 64 => std::str::from_utf8(s)?.parse::<f64>()?,
            _ => bail!("expected X number"),
        };
        ensure!((n as f32).is_finite(), "invalid X number");
        Ok(n)
    }
    fn index(&mut self) -> Result<usize> {
        let n = self.number()?;
        ensure!(
            (0.0..=1_000_000.).contains(&n) && n.fract() == 0.,
            "invalid X index"
        );
        Ok(n as usize)
    }
    fn f(&mut self) -> Result<f32> {
        Ok(self.number()? as f32)
    }
    fn v(&mut self) -> Result<Vec3> {
        Ok(Vec3::new(self.f()?, self.f()?, self.f()?))
    }
    fn matrix(&mut self) -> Result<Mat4> {
        let mut a = [0.; 16];
        for x in &mut a {
            *x = self.f()?;
        }
        // X row-vector matrices become column-vector matrices in glam.
        let m = Mat4::from_cols_array(&a);
        ensure!(m.inverse().is_finite(), "singular X matrix");
        Ok(m)
    }
}
fn named(b: &mut Builder, name: &[u8]) -> Result<usize> {
    let name = String::from_utf8_lossy(name);
    if !name.is_empty()
        && let Some(i) = b.joints.iter().position(|j| j.name == name)
    {
        return Ok(i);
    }
    b.joint(name.into_owned(), None)
}
pub(super) fn parse(bytes: &[u8], b: &mut Builder) -> Result<()> {
    let tokens = lex(bytes)?;
    block(&mut Stream(&tokens), b, None, 0)
}
fn block(r: &mut Stream, b: &mut Builder, parent: Option<usize>, depth: usize) -> Result<()> {
    ensure!(depth < 64, "X frame depth");
    while !r.0.is_empty() {
        if depth > 0 && r.closed() {
            return Ok(());
        }
        let ty = r.word()?;
        let name = r.open()?.unwrap_or_default();
        match ty {
            b"Frame" => {
                let id = named(b, name)?;
                b.joints[id].parent = parent;
                block(r, b, Some(id), depth + 1)?;
            }
            b"FrameTransformMatrix" => {
                b.joints[parent.context("orphan X transform")?].bind = r.matrix()?;
                ensure!(r.closed(), "X transform terminator");
            }
            b"Mesh" => mesh(r, b, parent)?,
            b"AnimationSet" => block(r, b, parent, depth + 1)?,
            b"Animation" => animation(r, b)?,
            _ => r.skip()?,
        }
    }
    ensure!(depth == 0, "unclosed X frame");
    Ok(())
}
fn mesh(r: &mut Stream, b: &mut Builder, parent: Option<usize>) -> Result<()> {
    let n = r.index()?;
    let base = b.vertices.len();
    ensure!(n <= LIMIT - base, "X vertex limit");
    for _ in 0..n {
        b.vertex(r.v()?, [0.; 2])?;
    }
    for _ in 0..r.index()? {
        let size = r.index()?;
        ensure!((3..=65538).contains(&size), "X polygon size");
        let a = base + r.index()?;
        let mut prev = base + r.index()?;
        for _ in 2..size {
            let next = base + r.index()?;
            b.face([a, prev, next])?;
            prev = next;
        }
    }
    let mut skinned = false;
    while !r.closed() {
        let ty = r.word()?;
        r.open()?;
        match ty {
            b"MeshTextureCoords" => {
                ensure!(r.index()? == n, "X UV count");
                for uv in &mut b.uv[base..] {
                    *uv = [r.f()?, r.f()?];
                }
            }
            b"SkinWeights" => {
                skinned = true;
                let j = named(b, r.word()?)?;
                let count = r.index()?;
                ensure!(count <= n, "X weights count");
                let mut ids = Vec::with_capacity(count);
                for _ in 0..count {
                    ids.push(base + r.index()?);
                }
                for id in ids {
                    b.influence(id, j, r.f()?)?;
                }
                let m = r.matrix()?;
                if m != Mat4::IDENTITY {
                    if let Some(old) = b.offsets.insert(j, m) {
                        ensure!(old.abs_diff_eq(m, 1e-4), "conflicting X offsets");
                    }
                }
            }
            _ => {
                r.skip()?;
                continue;
            }
        }
        ensure!(r.closed(), "X mesh block terminator");
    }
    if !skinned && let Some(j) = parent {
        b.rigid.push((base..base + n, j));
    }
    Ok(())
}
fn animation(r: &mut Stream, b: &mut Builder) -> Result<()> {
    let mut id = None;
    let (mut positions, mut angles, mut scales) = (vec![], vec![], vec![]);
    while !r.closed() {
        if r.0.first() == Some(&Open) {
            r.take()?;
            id = Some(named(b, r.word()?)?);
            ensure!(r.closed(), "X animation reference");
            continue;
        }
        let ty = r.word()?;
        r.open()?;
        if ty != b"AnimationKey" {
            r.skip()?;
            continue;
        }
        let channel = r.index()?;
        for _ in 0..r.index()? {
            let t = b.time(r.index()?)?;
            let components = r.index()?;
            match (channel, components) {
                (0, 4) => angles.push((t, quaternion(r.f()?, r.v()?)?)),
                (1, 3) => scales.push((t, r.v()?)),
                (2, 3) => positions.push((t, r.v()?)),
                (3 | 4, 16) => {
                    let (s, q, p) = r.matrix()?.to_scale_rotation_translation();
                    positions.push((t, p));
                    angles.push((t, q.normalize()));
                    scales.push((t, s));
                }
                _ => bail!("invalid X animation key"),
            }
        }
        ensure!(r.closed(), "X key terminator");
    }
    let j = &mut b.joints[id.context("missing X animation target")?];
    j.positions.extend(positions);
    j.angles.extend(angles);
    j.scales.extend(scales);
    Ok(())
}
