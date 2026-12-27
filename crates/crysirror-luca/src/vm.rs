// SPDX-License-Identifier: MPL-2.0
//! Harmonia scenario control, Win64 RVA 0x187780. External operations
//! suspend on their original byte PC until the owner completes that event.
use crate::{
    CHAPTERS, Harmonia,
    script::{Dialogue, Record, string, word},
};
use anyhow::{Context, Result, bail, ensure};
use crysirror_resource::DecodeContext;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub chapter: u32,
    pub pc: usize,
}

#[derive(Debug)]
pub enum Operation {
    /// WAIT (48h). An omitted operand defaults to -1 in this build.
    Wait(i16),
    Text(Dialogue),
    /// LOG_END. Preserve zero overrides for the settings-dependent text path.
    LogEnd {
        mode: i16,
        timing_ms: [i16; 3],
    },
    Scene(crate::scene::Scene),
    Media(crate::media::Media),
    /// The owner must provide the operation or report it as unsupported.
    Native {
        opcode: u8,
        operands: Vec<u8>,
    },
}

#[derive(Debug)]
pub struct Event {
    pub location: Location,
    pub line: Option<i16>,
    pub point: Option<u16>,
    pub operation: Operation,
    receipt: Arc<()>,
}

/// One outstanding event per scenario. No worker holds references to a
/// chapter across a JUMP, and a late completion cannot resume the next wait.
pub struct Scenario {
    pub(crate) client: crysirror_core::state::ClientId,
    pub(crate) session: Arc<()>,
    pub(crate) system: Option<crate::save::SystemData>,
    game: Harmonia,
    code: Vec<u8>,
    boundaries: Vec<bool>,
    at: Location,
    returns: Vec<(Location, i16)>,
    line: Option<i16>,
    point: Option<u16>,
    numbers: BTreeMap<u16, i16>,
    strings: BTreeMap<u16, [u16; 3]>,
    pending: Option<(Arc<()>, usize)>,
    ended: bool,
}

pub(crate) fn index(bytes: &[u8]) -> Result<Vec<bool>> {
    let mut map = vec![false; bytes.len() / 2];
    let mut pc = 0;
    while pc < bytes.len() {
        let op = Record::at(bytes, pc)?;
        map[pc / 2] = true;
        pc = op.next;
    }
    Ok(map)
}

fn destination(body: &[u8], boundaries: &[bool]) -> Result<usize> {
    let pc = u32::from_le_bytes(body.try_into().context("LUCA branch operand")?) as usize;
    ensure!(
        pc % 2 == 0 && boundaries.get(pc / 2) == Some(&true),
        "invalid LUCA target {pc}"
    );
    Ok(pc)
}

impl Scenario {
    pub fn start(game: &Harmonia, cx: &DecodeContext) -> Result<Self> {
        Self::at_location(game, cx, Location { chapter: 1, pc: 0 })
    }

    // The title runs before the first fetch. Keep the session bound to
    // the stage, audio and profile just as for an ordinary chapter jump.
    pub(crate) fn select_chapter(&mut self, chapter: u32, cx: &DecodeContext) -> Result<()> {
        ensure!(
            cx.client == self.client
                && self.at == (Location { chapter: 1, pc: 0 })
                && self.pending.is_none()
                && !self.ended
                && self.returns.is_empty()
                && CHAPTERS.contains(&chapter),
            "invalid LUCA title entry"
        );
        if chapter != 1 {
            ensure!(
                self.assigned(12002 + chapter as u16) == Some(1),
                "locked LUCA chapter"
            );
            let code = self.game.chapter(chapter, cx)?;
            let boundaries = index(&code)?;
            self.code = code;
            self.boundaries = boundaries;
            self.at.chapter = chapter;
        }
        Ok(())
    }

    fn at_location(game: &Harmonia, cx: &DecodeContext, at: Location) -> Result<Self> {
        let code = game.chapter(at.chapter, cx)?;
        let boundaries = index(&code)?;
        ensure!(
            at.pc % 2 == 0 && boundaries.get(at.pc / 2) == Some(&true),
            "LUCA scenario entry PC"
        );
        Ok(Self {
            client: cx.client,
            session: Arc::new(()),
            system: None,
            game: game.clone(),
            boundaries,
            code,
            at,
            returns: Vec::new(),
            line: None,
            point: None,
            numbers: BTreeMap::new(),
            strings: BTreeMap::new(),
            pending: None,
            ended: false,
        })
    }
    pub(crate) fn from_frame(
        game: &Harmonia,
        cx: &DecodeContext,
        frame: &crate::save::StoryFrame,
    ) -> Result<Self> {
        let mut vm = Self::at_location(game, cx, frame.location)?;
        for entry in &frame.stack {
            ensure!(entry.label >= 0, "unsupported LUCA host callback return");
            vm.returns.push((entry.location, entry.label));
        }
        // 0x1823A0 restores both PC fields to the same byte. The next
        // fetch owns a new receipt even if it points at a held MESSAGE.
        vm.point = (frame.point != u16::MAX).then_some(frame.point);
        vm.line = Record::at(&vm.code, vm.at.pc)?.line;
        for id in [1, 8001, 8002, 28001]
            .into_iter()
            .chain(26001..=26041)
            .chain(30001..=30032)
        {
            let value = frame.variable(id).context("LUCA saved numeric bank")?;
            vm.numbers.insert(id, value as i16);
        }
        for id in 1..=3 {
            vm.strings
                .insert(id, frame.string_ids(id).context("LUCA saved string bank")?);
        }
        cx.check_cancelled()?;
        Ok(vm)
    }

    // Reissue only this exact MESSAGE. A seek must not execute preceding
    // control flow, assignments or even a second script operation.
    pub(crate) fn restored_message(&mut self) -> Result<Event> {
        let record = Record::at(&self.code, self.at.pc)?;
        ensure!(
            self.pending.is_none() && record.opcode == 0x24,
            "saved LUCA PC is not a MESSAGE wait"
        );
        let line = record.dialogue()?.context("saved LUCA dialogue")?;
        ensure!(
            matches!(line.control, 3 | 11),
            "unsupported saved LUCA message control"
        );
        self.point = record.point.or(self.point);
        Ok(self.suspend(Operation::Text(line), record.next))
    }

    fn suspend(&mut self, operation: Operation, next: usize) -> Event {
        let receipt = Arc::new(());
        self.pending = Some((receipt.clone(), next));
        Event {
            location: self.at,
            line: self.line,
            point: self.point,
            operation,
            receipt,
        }
    }

    pub(crate) fn return_stack(&self) -> &[(Location, i16)] {
        &self.returns
    }
    pub(crate) fn current_read(&self) -> Result<bool> {
        // Event.point can be inherited. A line without its own marker
        // must never borrow permission to skip from the previous line.
        match (&self.system, Record::at(&self.code, self.at.pc)?.point) {
            (Some(profile), Some(point)) => profile.is_read(self.at.chapter, point),
            _ => Ok(false),
        }
    }

    // 0x1D3DA6 suppresses the read tint under either script override.
    // A saved caption can carry an inherited point or a split finish,
    // so use the original MESSAGE record for the lookup.
    pub(crate) fn tint_read(&self, caption: &crate::save::StoryCaption) -> Result<bool> {
        if self.assigned(30011).unwrap_or(0) != 0 || self.assigned(26014).unwrap_or(0) != 0 {
            return Ok(false);
        }
        let Some(profile) = &self.system else {
            return Ok(false);
        };
        let record = caption.record(&self.code, &self.boundaries)?;
        match record.point {
            Some(point) => profile.is_read(self.at.chapter, point),
            None => Ok(false),
        }
    }

    pub(crate) fn saved_caption(&self, event: &Event) -> Result<crate::save::StoryCaption> {
        ensure!(self.owns(event), "stale LUCA caption");
        let r = Record::at(&self.code, self.at.pc)?;
        ensure!(r.opcode == 0x24, "LUCA caption outside MESSAGE");
        let prefix = 6 + 2 * (r.flags & 3).count_ones() as usize;
        let offset = self.at.pc
            + prefix
            + if r.operands.get(2..4) == Some(&[0, 0]) {
                0
            } else {
                2
            };
        Ok(crate::save::StoryCaption {
            offset,
            point: event.point.unwrap_or(u16::MAX),
        })
    }
    pub fn location(&self) -> Location {
        self.at
    }
    pub fn assigned(&self, id: u16) -> Option<i16> {
        self.numbers.get(&id).copied()
    }
    pub fn string_ids(&self, id: u16) -> Option<[u16; 3]> {
        self.strings.get(&id).copied()
    }

    pub(crate) fn owns(&self, event: &Event) -> bool {
        self.pending.as_ref().is_some_and(|(receipt, _)| {
            Arc::ptr_eq(&event.receipt, receipt) && event.location == self.at
        })
    }

    pub(crate) fn import_system(&mut self, system: crate::save::SystemData) -> Result<()> {
        for id in 12001..=12013 {
            self.numbers.insert(id, i16::from(system.variable(id)?));
        }
        self.system = Some(system);
        Ok(())
    }

    fn assign(&mut self, id: u16, value: i16) -> Result<()> {
        if (12001..=12013).contains(&id)
            && let Some(system) = &mut self.system
        {
            system.assign(id, value)?;
        }
        self.numbers.insert(id, value);
        Ok(())
    }

    pub(crate) fn finish_roll(&mut self, event: Event) -> Result<()> {
        self.complete(event)?;
        if let Some(system) = &mut self.system {
            system.completed(self.at.chapter, None, Some(100024))?;
        }
        self.assign(12001, 1)
    }

    pub fn complete(&mut self, event: Event) -> Result<()> {
        let (_, next) = self.pending.as_ref().context("no pending LUCA operation")?;
        ensure!(self.owns(&event), "stale LUCA completion");
        let record = Record::at(&self.code, self.at.pc)?;
        // IMAGELOAD (0x192790), IMAGEUPDATE (0x1E9FF0) and SETCGFLAG
        // (0x156B20) consume a one-shot inhibit. Attribute 0 is absent
        // from this edition's image banks, so updates use the original ID.
        let cg = match record.opcode {
            0x37 | 0x38 if record.operands.first().is_some_and(|v| (*v as i8) >= 0) => {
                let mut operands = record.operands.get(2..).context("LUCA CG operands")?;
                Some(word(&mut operands)?)
            }
            0x78 if record.operands.len() == 2 => {
                Some(u16::from_le_bytes(record.operands.try_into()?))
            }
            _ => None,
        };
        if let Some(system) = &mut self.system {
            // Event.point is inherited. Only the record actually carrying the
            // point may mark it, after ownership and wait completion checks.
            let music = if record.opcode == 0x6b {
                match record.media()? {
                    crate::media::Media::Music { id, .. } if id != 0 => Some(id),
                    _ => None,
                }
            } else {
                None
            };
            system.completed(self.at.chapter, record.point, music)?;
        }
        if let Some(id) = cg
            && self.numbers.get(&30022).copied().unwrap_or(0) == 0
            && let Some(system) = &mut self.system
        {
            system.unlock_cg(id);
        }
        if cg.is_some()
            && let Some(inhibit) = self.numbers.get_mut(&30022)
        {
            *inhibit = 0;
        }
        // 0x1FBDE0 consumes these flags after capturing a complete page.
        if matches!(&event.operation, Operation::Text(line) if line.control == 11) {
            for id in [26001, 26008] {
                if let Some(flag) = self.numbers.get_mut(&id) {
                    *flag = 0;
                }
            }
        }
        self.at.pc = *next;
        self.pending = None;
        Ok(())
    }

    /// Interpret until the next operation or END. IFN can query system
    /// variables, so an unavailable query must be an error, never a zero.
    pub fn run(
        &mut self,
        cx: &DecodeContext,
        mut query: impl FnMut(u16) -> Result<i32>,
    ) -> Result<Option<Event>> {
        ensure!(self.pending.is_none(), "LUCA operation still pending");
        ensure!(cx.client == self.client, "LUCA scenario client mismatch");
        if self.ended {
            return Ok(None);
        }
        for _ in 0..4096 {
            cx.check_cancelled()?;
            let record = Record::at(&self.code, self.at.pc)?;
            let (line, point) = (record.line, record.point);
            let mut data = record.operands;
            let mut next = record.next;
            let mut chapter = None;
            let operation = match record.opcode {
                0x01 => {
                    let id = word(&mut data)?;
                    let value = word(&mut data)? as i16;
                    ensure!(
                        (1..=32767).contains(&id) && data.is_empty(),
                        "unsupported indexed LUCA EQUN"
                    );
                    self.assign(id, value)?;
                    None
                }
                0x0b => {
                    let id = word(&mut data)?;
                    ensure!(
                        id != 0 && word(&mut data)? == 0,
                        "unsupported LUCA VARSTR mode"
                    );
                    let mut refs = [0; 3];
                    for i in 0..3 {
                        let n = word(&mut data)?;
                        refs[i] = if n == u16::MAX { refs[0] } else { n };
                    }
                    ensure!(data.is_empty(), "LUCA VARSTR trailing bytes");
                    self.strings.insert(id, refs);
                    None
                }
                0x0f => {
                    next = destination(data, &self.boundaries)?;
                    None
                }
                // Win64 0x187780 cases 17 and 22 save the next byte
                // PC. 0x1A9D60 reads the signed label before the target.
                0x11 => {
                    let label = word(&mut data)? as i16;
                    ensure!(label >= 0, "unsupported LUCA host callback return");
                    ensure!(self.returns.len() < 8, "LUCA return stack overflow");
                    ensure!(
                        record.next < self.code.len(),
                        "LUCA GOSUB without fallthrough"
                    );
                    next = destination(data, &self.boundaries)?;
                    self.returns.push((
                        Location {
                            chapter: self.at.chapter,
                            pc: record.next,
                        },
                        label,
                    ));
                    None
                }
                0x12 | 0x13 => {
                    let condition = string(&mut data)?;
                    let id = condition
                        .strip_prefix("(#")
                        .and_then(|s| s.strip_suffix(')'))
                        .context("unsupported LUCA conditional expression")?
                        .parse::<u16>()?;
                    let target = destination(data, &self.boundaries)?;
                    let value = match self.assigned(id) {
                        Some(value) => i32::from(value),
                        None => query(id)?,
                    };
                    if (value == 0) == (record.opcode == 0x13) {
                        next = target;
                    }
                    None
                }
                0x14 | 0x17 if !self.returns.is_empty() => {
                    ensure!(data.is_empty(), "LUCA RETURN operands");
                    let (at, _) = *self.returns.last().context("missing LUCA return")?;
                    if at.chapter != self.at.chapter {
                        let code = self.game.chapter(at.chapter, cx)?;
                        let map = index(&code)?;
                        ensure!(map.get(at.pc / 2) == Some(&true), "invalid LUCA return");
                        chapter = Some((at.chapter, code, map));
                    }
                    next = at.pc;
                    self.returns.pop();
                    None
                }
                0x15 | 0x16 => {
                    let call = if record.opcode == 0x16 {
                        ensure!(
                            self.returns.len() < 8 && record.next < self.code.len(),
                            "invalid LUCA FARCALL stack"
                        );
                        let label = word(&mut data)? as i16;
                        ensure!(label >= 0, "unsupported LUCA host callback return");
                        Some(label)
                    } else {
                        None
                    };
                    let name = string(&mut data)?;
                    let id = self
                        .game
                        .scripts
                        .resolve(&name)
                        .filter(|id| CHAPTERS.contains(id))
                        .context("LUCA chapter name")?;
                    let code = self.game.chapter(id, cx)?;
                    let map = index(&code)?;
                    next = if data.is_empty() {
                        0
                    } else {
                        destination(data, &map)?
                    };
                    if let Some(label) = call {
                        self.returns.push((
                            Location {
                                chapter: self.at.chapter,
                                pc: record.next,
                            },
                            label,
                        ));
                    }
                    chapter = Some((id, code, map));
                    None
                }
                // Both return opcodes stop the top-level scenario on
                // an empty stack (0x187780, shared exit with END).
                0x14 | 0x17 | 0x19 => {
                    ensure!(data.is_empty(), "LUCA termination operands");
                    if let Some(system) = &mut self.system {
                        system.completed(self.at.chapter, record.point, None)?;
                    }
                    self.ended = true;
                    return Ok(None);
                }
                0x24 | 0x2b => Some(Operation::Text(record.dialogue()?.context("LUCA message")?)),
                0x2d => {
                    ensure!(
                        matches!(data.len(), 2 | 8),
                        "unsupported LUCA LOG_END layout"
                    );
                    let mode = word(&mut data)? as i16;
                    let mut timing_ms = [0; 3];
                    if !data.is_empty() {
                        for value in &mut timing_ms {
                            *value = word(&mut data)? as i16;
                        }
                    }
                    Some(Operation::LogEnd { mode, timing_ms })
                }
                0x48 => {
                    let ticks = if data.is_empty() {
                        -1
                    } else {
                        word(&mut data)? as i16
                    };
                    ensure!(data.is_empty(), "unsupported LUCA WAIT options");
                    Some(Operation::Wait(ticks))
                }
                0x3f if matches!(data.len(), 2 | 4 | 12 | 14 | 21) => {
                    Some(Operation::Scene(record.scene()?))
                }
                0x35 | 0x3a | 0x3e | 0x4a => Some(Operation::Scene(record.scene()?)),
                0x37 | 0x38 | 0x6b | 0x71 | 0x87 => Some(Operation::Media(record.media()?)),
                opcode => Some(Operation::Native {
                    opcode,
                    operands: data.to_vec(),
                }),
            };
            self.line = line.or(self.line);
            self.point = point.or(self.point);
            if let Some(operation) = operation {
                return Ok(Some(self.suspend(operation, next)));
            }
            if let Some(system) = &mut self.system {
                system.completed(self.at.chapter, point, None)?;
            }
            if let Some((id, code, map)) = chapter {
                self.at.chapter = id;
                self.code = code;
                self.boundaries = map;
                self.point = None;
                self.line = None;
            }
            self.at.pc = next;
        }
        bail!("LUCA instruction budget exhausted at {:?}", self.at)
    }
}
