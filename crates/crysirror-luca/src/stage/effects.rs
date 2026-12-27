// SPDX-License-Identifier: MPL-2.0
//! Presentation cases 58, 64–66. Commit effect parameters with the same
//! image batch as the corresponding DRAW, including a zero-duration flush.
use super::*;
use crysirror_scene::{animation::sample_integer_line, layer::filters::LumaTone};

const BACKDROP: u32 = 0x4c55_0600;

// At 0x1976B0 these three values are stored as binary16. Preserve the
// original bit patterns across a load, even when a color overlay hides them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Gain([u16; 3]);

impl Gain {
    pub(super) const UNIT: Self = Self([0x3c00; 3]);

    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() == 6, "invalid LUCA tone size");
        let gain = Self(std::array::from_fn(|i| {
            u16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]])
        }));
        ensure!(
            gain.channels()
                .into_iter()
                .all(|v| v.is_finite() && v >= 0.),
            "invalid LUCA tone gain"
        );
        Ok(gain)
    }

    fn channels(self) -> [f32; 3] {
        self.0.map(|bits| half::f16::from_bits(bits).to_f32())
    }

    pub(super) fn write(self, row: &mut [u8]) {
        for (out, v) in row[112..118].chunks_exact_mut(2).zip(self.0) {
            out.copy_from_slice(&v.to_le_bytes());
        }
    }
}

pub(super) enum Effect {
    Palette([u8; 9]),
    Curve(Address, u8),
    Tone(Address, Gain),
    Color(Address, [u8; 4]),
    Strength(Option<Address>, u8),
    Plane(u8, u8),
    Blend(Address, bool),
    Flash(Address, u32),
    Repeat(Address, repeat::Pattern),
}

impl Effect {
    pub(super) fn parse(op: u8, data: &[u8]) -> Result<Self> {
        Ok(match (op, data) {
            (0x65, &[g, i]) => Self::Color(Address::new(g as i8, i as i8)?, [0; 4]),
            (0x65, &[g, i, level, r, green, b]) => {
                Self::Color(Address::new(g as i8, i as i8)?, [r, green, b, level])
            }
            (0x43, data) => {
                let (a, pattern) = repeat::Pattern::movement(data)?;
                Self::Repeat(a, pattern)
            }
            (0x47, data) => {
                let (a, pattern) = repeat::Pattern::opacity(data)?;
                Self::Repeat(a, pattern)
            }
            (0x5c, &[g, i, 3, 0]) => {
                Self::Repeat(Address::new(g as i8, i as i8)?, repeat::Pattern::Drift)
            }
            (0x5b, bytes) if bytes.len() == 9 => Self::Palette(bytes.try_into()?),
            (0x5a, &[255, 0, amount]) => Self::Strength(None, amount),
            (0x5a, &[255, index @ 1..=3, amount]) => Self::Plane(index, amount),
            (0x5a, &[group, index, amount]) => {
                Self::Strength(Some(Address::new(group as i8, index as i8)?), amount)
            }
            (0x52, &[g, i, ref rgb @ ..]) => {
                Self::Tone(Address::new(g as i8, i as i8)?, Gain::parse(rgb)?)
            }
            (0x54, &[group, index, mode @ 0..=1]) => {
                Self::Blend(Address::new(group as i8, index as i8)?, mode == 1)
            }
            (0x5c, &[group, index, 1, 0, a, b, c, d, 1]) => {
                let rise = u32::from_le_bytes([a, b, c, d]);
                ensure!(rise <= i16::MAX as u32, "invalid LUCA flash rise");
                Self::Flash(
                    Address::new(group as i8, index as i8)?,
                    if rise == 0 { 3 } else { rise },
                )
            }
            _ => bail!("unsupported LUCA effect {op:#x} ({} bytes)", data.len()),
        })
    }
}

// 0x2DAD20 reads #8001 and #8002 in milliseconds, truncating to 60 Hz.
// Use the remaining duration on the falling side to truncate the result.
#[derive(Clone, Copy)]
struct Flash {
    rise: i64,
    fall_start: i64,
    end: i64,
    start_ms: u64,
}
impl Flash {
    fn new(vm: &Scenario, rise: u32) -> Result<Self> {
        let ticks = |id| -> Result<i64> {
            let value = vm.assigned(id).context("unassigned LUCA flash timing")?;
            ensure!(value >= 0, "negative LUCA flash timing");
            Ok(i64::from(value) * 60 / 1000)
        };
        let rise = i64::from(rise);
        let fall_start = rise + ticks(8002)?;
        let end = fall_start + ticks(8001)?;
        ensure!(end > fall_start, "zero LUCA flash decay");
        Ok(Self {
            rise,
            fall_start,
            end,
            start_ms: 0,
        })
    }
    fn opacity(&self, tick: i64) -> i64 {
        if tick < self.rise {
            sample_integer_line(tick, 0, 0, self.rise, 200)
        } else {
            sample_integer_line(self.end - tick, 0, 0, self.end - self.fall_start, 200)
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct Effects {
    palette: Option<[u8; 9]>,
    screen: u8,
    screen_tints: BTreeMap<u8, u8>,
    slots: BTreeMap<Address, u8>,
    curves: BTreeMap<Address, u8>,
    gains: BTreeMap<Address, Gain>,
    pending_strength: BTreeMap<Address, u8>,
    colors: BTreeMap<Address, [u8; 4]>,
    pending_colors: BTreeMap<Address, [u8; 4]>,
    blends: BTreeMap<Address, bool>,
    flashes: BTreeMap<Address, Flash>,
    transient: std::collections::BTreeSet<Address>,
    queued: BTreeMap<Address, Flash>,
    pending: BTreeMap<Address, repeat::Pattern>,
    repeating: BTreeMap<Address, repeat::Repeat>,
    dirty: bool,
    visible: bool,
}

impl Effects {
    pub(super) fn vertical(
        &mut self,
        a: Address,
        now: u64,
        transform: crysirror_scene::layer::SpriteTransform,
    ) -> Result<()> {
        ensure!(
            !self.repeating.contains_key(&a) && transform.pose_offset.is_none(),
            "overlapping LUCA vertical drift"
        );
        self.repeating
            .insert(a, repeat::Repeat::vertical(now, transform));
        Ok(())
    }
    pub(super) fn can_save(&self) -> bool {
        self.visible == (self.screen != 0) && !self.dirty && self.pending.is_empty()
    }
    pub(super) fn transient(&self, a: Address) -> bool {
        self.transient.contains(&a)
    }
    pub(super) fn cycle(&self, a: Address) -> Option<&repeat::Repeat> {
        self.repeating.get(&a)
    }
    pub(super) fn start_cycle(
        &mut self,
        a: Address,
        mut cycle: repeat::Repeat,
        now: u64,
        commands: &mut Vec<Value>,
    ) -> Result<()> {
        cycle.advance(a, now, commands)?;
        self.repeating.insert(a, cycle);
        Ok(())
    }
    pub(super) fn dirty(&self) -> bool {
        self.dirty
    }
    pub(super) fn playing(&self) -> bool {
        !self.flashes.is_empty()
    }
    pub(super) fn retire(&mut self, address: Address) {
        self.flashes.remove(&address);
        self.transient.remove(&address);
        self.repeating.remove(&address);
    }
    pub(super) fn reset(&mut self, address: Address, loading: bool) {
        // COLORLEVEL can precede IMAGELOAD in the same DRAW batch.
        if address.0 > 80 && !loading {
            self.screen_tints.remove(&(address.0 - 80));
        }
        self.colors.remove(&address);
        if !loading {
            self.pending_colors.remove(&address);
            self.pending_strength.remove(&address);
        }
        self.slots.remove(&address);
        self.curves.remove(&address);
        self.gains.remove(&address);
        self.blends.remove(&address);
        self.queued.remove(&address);
        self.pending.remove(&address);
    }
    pub(super) fn stage(&mut self, effect: Effect, vm: &Scenario) -> Result<()> {
        match effect {
            Effect::Color(a, color) => {
                self.pending_colors.insert(a, color);
            }
            Effect::Curve(a, id) => {
                self.curves.insert(a, id);
            }
            Effect::Tone(a, gain) => {
                self.gains.insert(a, gain);
            }
            Effect::Palette(bytes) => self.palette = Some(bytes),
            Effect::Strength(None, amount) => self.screen = amount,
            Effect::Plane(index, amount) => {
                self.screen_tints.insert(index, amount);
            }
            Effect::Strength(Some(a), amount) => {
                self.pending_strength.insert(a, amount);
            }
            Effect::Blend(a, add) => {
                self.blends.insert(a, add);
            }
            Effect::Repeat(a, pattern) => {
                self.pending.insert(a, pattern);
            }
            Effect::Flash(a, rise) => {
                self.queued.insert(a, Flash::new(vm, rise)?);
            }
        }
        self.dirty = true;
        Ok(())
    }
    // Keep the original nine bytes for native saves. 0x263570 converts
    // the last two RGB triples as signed bytes before setting c9–c11.
    fn tone(&self) -> LumaTone {
        let [r, g, b, dr, dg, db, pr, pg, pb] = self.palette();
        let signed = |x: u8| f32::from(x as i8) / 255.;
        LumaTone {
            weights: [0.299, 0.587, 0.114],
            gain: [r, g, b].map(|x| f32::from(x) / 255.),
            offset: [dr, dg, db].map(signed),
            exponent: [pr, pg, pb].map(|x| 1. + signed(x)),
        }
    }
    pub(super) fn palette(&self) -> [u8; 9] {
        // FHD title setup at 0x2D4380 and reset at 0x17AA80.
        self.palette.unwrap_or([184, 200, 198, 64, 20, 6, 0, 0, 0])
    }
    pub(super) fn saved_screen(&self, host: &mut dyn HostServices, client: ClientId) -> Result<u8> {
        if self.screen != 0 {
            let layer: crysirror_scene::layer::LayerSpec =
                serde_json::from_slice(&host.query_engine(client, EngineQuery::Layer(BACKDROP))?)?;
            ensure!(
                layer.visible
                    && layer.opacity == 255
                    && layer.parent.is_none()
                    && matches!(
                        layer.paint,
                        crysirror_scene::layer::Paint::Backdrop {
                            history: false,
                            mip_canvas: None
                        }
                    )
                    && layer.filter == serde_json::from_value(self.filter(self.screen)?)?,
                "unexpected LUCA screen tone"
            );
        }
        Ok(self.screen)
    }
    pub(super) fn plane_tint(&self, plane: u8) -> u8 {
        self.screen_tints.get(&plane).copied().unwrap_or(0)
    }
    pub(super) fn unfiltered(&self, address: Address) -> bool {
        !self.colors.contains_key(&address)
            && !self.slots.contains_key(&address)
            && !self.curves.contains_key(&address)
            && !self.gains.contains_key(&address)
    }
    pub(super) fn saved_tone(
        &self,
        stage: &Stage,
        a: Address,
        layer: &crysirror_scene::layer::LayerSpec,
    ) -> Result<(u8, u8, [u8; 4], Gain)> {
        let expected: Option<crysirror_scene::layer::LayerFilter> =
            serde_json::from_value(self.slot_filter(stage, a)?)?;
        ensure!(
            layer.filter == expected,
            "unexpected LUCA layer filter at {:?}",
            a.order()
        );
        // Plane strength belongs only to the screen row, including when
        // it currently overrides a nonzero child strength.
        Ok((
            self.slots.get(&a).copied().unwrap_or_default(),
            self.curves.get(&a).copied().unwrap_or_default(),
            self.colors.get(&a).copied().unwrap_or_default(),
            self.gains.get(&a).copied().unwrap_or(Gain::UNIT),
        ))
    }
    fn plane(stage: &Stage, a: Address) -> Option<u8> {
        let picture = stage
            .changes
            .get(&a)
            .map_or_else(|| stage.live.get(&a), Option::as_ref)?;
        picture.screen_child().then_some(picture.plane)
    }
    fn slot_filter(&self, stage: &Stage, a: Address) -> Result<Value> {
        // 0x10FAF0 starts with local SEPIA then overrides it only when
        // the attached screen has a nonzero amount.
        let inherited = Self::plane(stage, a).map_or(0, |plane| self.plane_tint(plane));
        let strength = if inherited != 0 {
            inherited
        } else {
            self.slots.get(&a).copied().unwrap_or(0)
        };
        let id = self.curves.get(&a).copied().unwrap_or(0);
        let gain = self.gains.get(&a).copied().unwrap_or(Gain::UNIT);
        let color = self.colors.get(&a).copied().unwrap_or_default();
        let mix = color.map(|v| f32::from(v) / 255.);
        // 0x1480D0 / 0x14D7C0 choose 4..7 for a packed color alone.
        // 0x267170 does not substitute a lookup shader for those modes.
        if strength == 0 && color != [0; 4] {
            return Ok(json!({"color_rate":mix[3],"color":&mix[..3]}));
        }
        if id == 0 && gain == Gain::UNIT && color == [0; 4] {
            return self.filter(strength);
        }
        // 0x120E50 builds a local byte table. While active, it takes
        // priority over the base PARTS texture at draw time.
        let curve = if id != 0 && gain == Gain::UNIT {
            Some(
                stage
                    .curves
                    .get(&id)
                    .context("missing LUCA curve texture")?
                    .as_str(),
            )
        } else {
            None
        };
        let program = self.tone().with_adjustments(
            f32::from(strength) / 255.,
            curve,
            gain.channels(),
            mix,
        )?;
        Ok(json!({"program":program}))
    }
    fn filter(&self, strength: u8) -> Result<Value> {
        if strength == 0 {
            return Ok(Value::Null);
        }
        let tone = self.tone();
        let program = tone.layer_program(f32::from(strength) / 255.)?;
        Ok(json!({"program":program}))
    }
    pub(super) fn draw(&mut self, stage: &Stage, commands: &mut Vec<Value>) -> Result<()> {
        for (&a, next) in &stage.changes {
            if !next.as_ref().is_some_and(|p| p.update) {
                self.retire(a);
            }
        }
        // A plane change also affects existing children without an
        // IMAGELOAD. A zero entry stays until DRAW so the previous filter
        // can be removed or the child's own filter restored.
        let mut targets = std::collections::BTreeSet::new();
        if !self.screen_tints.is_empty() && (self.dirty || !stage.changes.is_empty()) {
            for &a in stage.live.keys().chain(stage.changes.keys()) {
                if Self::plane(stage, a).is_some_and(|p| self.screen_tints.contains_key(&p)) {
                    targets.insert(a);
                }
            }
        }
        if !self.dirty && targets.is_empty() {
            return Ok(());
        }
        self.colors.append(&mut self.pending_colors);
        self.slots.append(&mut self.pending_strength);
        for a in self
            .slots
            .keys()
            .chain(self.curves.keys())
            .chain(self.gains.keys())
            .chain(self.colors.keys())
            .chain(self.blends.keys())
            .chain(self.queued.keys())
        {
            ensure!(
                stage
                    .changes
                    .get(a)
                    .map_or_else(|| stage.live.contains_key(a), Option::is_some),
                "LUCA effect on vacant slot {:?}",
                a.order()
            );
        }
        targets.extend(
            self.slots
                .keys()
                .chain(self.curves.keys())
                .chain(self.gains.keys())
                .chain(self.colors.keys())
                .copied(),
        );
        for a in targets {
            let filter = self.slot_filter(stage, a)?;
            commands.push(json!({"op":"set_filter","id":a.id(),"filter":filter}));
        }
        self.screen_tints.retain(|_, amount| *amount != 0);
        self.colors.retain(|_, color| *color != [0; 4]);
        self.gains.retain(|_, gain| *gain != Gain::UNIT);
        self.slots.retain(|_, amount| *amount != 0);
        self.curves.retain(|_, id| *id != 0);
        for (a, add) in std::mem::take(&mut self.blends) {
            commands
                .push(json!({"op":"set_blend","id":a.id(),"blend":if add{"add"}else{"normal"}}));
        }
        for (a, mut flash) in std::mem::take(&mut self.queued) {
            ensure!(
                !stage.tracks.contains_key(&(a, Property::Opacity))
                    && !stage.motions.contains_key(&(a, Property::Opacity)),
                "LUCA flash overlaps FADE"
            );
            flash.start_ms = stage.now;
            commands.push(json!({"op":"set_opacity","id":a.id(),"opacity":0}));
            // CUSTOMMOVE mode 1 in this profile sets the reset byte.
            // 0x192587 clears the disk row while the flash is still visible.
            self.transient.insert(a);
            self.flashes.insert(a, flash);
        }
        for (a, pattern) in std::mem::take(&mut self.pending) {
            let pic = stage
                .changes
                .get(&a)
                .and_then(Option::as_ref)
                .filter(|p| !p.update && matches!(p.resource, Resource::Still(..)))
                .context("LUCA repeated effect needs a staged still")?;
            let mut active = pattern.start(stage.now, pic.rect, Default::default());
            if let repeat::Pattern::Movement { .. } = pattern {
                ensure!(
                    !stage.tracks.contains_key(&(a, Property::Y))
                        && !stage.tracks.contains_key(&(a, Property::X)),
                    "LUCA MCMOVE overlaps MOVE"
                );
            }
            let initial = |property| {
                stage
                    .tracks
                    .get(&(a, property))
                    .and_then(|track| track.initial)
            };
            let scale = [Property::ScaleX, Property::ScaleY].map(|p| initial(p).unwrap_or(1.));
            let noise = stage
                .changes
                .values()
                .flatten()
                .any(|p| matches!(p.resource, Resource::Noise(_)));
            active.bind(
                pic.pivot,
                noise.then_some(scale),
                initial(Property::Opacity).unwrap_or(255.) as u8,
            );
            self.start_cycle(a, active, stage.now, commands)?;
        }
        if self.screen != 0 {
            // Capture everything through group 7. Dialogue is in group 8.
            commands.push(
                json!({"op":"put","layer":{"id":BACKDROP,"rect":[0,0,1920,1080],
                "order":[7,10],"paint":{"kind":"backdrop"},"filter":self.filter(self.screen)?}}),
            );
            self.visible = true;
        } else {
            self.close(commands);
        }
        self.dirty = false;
        Ok(())
    }
    pub(super) fn advance(
        &mut self,
        now: u64,
        skip: bool,
        commands: &mut Vec<Value>,
    ) -> Result<()> {
        for (&a, active) in &mut self.repeating {
            active.advance(a, now, commands)?;
        }
        self.flashes.retain(|a, flash| {
            let tick = (now.saturating_sub(flash.start_ms).saturating_mul(60) / 1000) as i64;
            let opacity = if skip { 0 } else { flash.opacity(tick) };
            commands.push(json!({"op":"set_opacity","id":a.id(),"opacity":opacity}));
            !skip && tick < flash.end
        });
        Ok(())
    }
    pub(super) fn removals(&self, commands: &mut Vec<Value>) {
        if self.visible {
            commands.push(json!({"op":"remove","id":BACKDROP}));
        }
    }
    pub(super) fn close(&mut self, commands: &mut Vec<Value>) {
        self.removals(commands);
        self.visible = false;
    }
}

#[test]
fn palette_preserves_unsigned_gains_and_signed_tone_adjustments() {
    let mut effects = Effects::default();
    assert_eq!(
        effects.palette(),
        [0xb8, 0xc8, 0xc6, 0x40, 0x14, 6, 0, 0, 0]
    );
    assert_eq!(effects.tone().exponent, [1.; 3]);
    let bytes = [255, 128, 0, 128, 255, 127, 1, 192, 0];
    effects.palette = Some(bytes);
    let tone = effects.tone();
    assert_eq!(tone.gain, [1., 128. / 255., 0.]);
    assert_eq!(tone.offset, [-128. / 255., -1. / 255., 127. / 255.]);
    assert_eq!(tone.exponent, [1. + 1. / 255., 1. - 64. / 255., 1.]);
    assert_eq!(effects.palette(), bytes);
}
