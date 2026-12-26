// SPDX-License-Identifier: MPL-2.0
use super::RUN;
use crysirror_core::service::buttons;
use crysirror_web::BrowserPlayer;
use std::{cell::RefCell, collections::VecDeque};
use wasm_bindgen::prelude::*;

thread_local! {
    static PLAYER: RefCell<Option<(BrowserPlayer,usize)>> = const { RefCell::new(None) };
}
pub fn selected() -> Option<usize> {
    PLAYER.with_borrow(|slot| slot.as_ref().map(|(_, index)| *index))
}
#[wasm_bindgen(js_name=preparePlayer)]
pub fn prepare_player(player: BrowserPlayer, plugin: &str) -> Result<(), JsValue> {
    if selected().is_some() || RUN.with_borrow(Option::is_some) {
        return Err("CrySirror Worker busy".into());
    }
    let index = super::PLUGINS
        .iter()
        .position(|id| *id == plugin)
        .ok_or("unavailable browser implementation")?;
    PLAYER.set(Some((player, index)));
    Ok(())
}
#[wasm_bindgen(js_name=discardPlayer)]
pub fn discard_player() {
    PLAYER.take();
}

pub struct WebEngine {
    player: BrowserPlayer,
    pcm: VecDeque<f32>,
    last: Option<f64>,
    pressed: u32,
    down: u32,
    pointer: (i32, i32),
    size: (u32, u32),
    closed: bool,
}

impl WebEngine {
    pub fn new(w: u32, h: u32) -> Result<Self, JsValue> {
        Ok(Self {
            player: PLAYER.take().ok_or("no detected game")?.0,
            pcm: VecDeque::new(),
            last: None,
            pressed: 0,
            down: 0,
            pointer: (-1, -1),
            size: (w, h),
            closed: false,
        })
    }
    pub fn step(&mut self, now: f64) -> Result<bool, JsValue> {
        let delta = self
            .last
            .replace(now)
            .map_or(16, |last| (now - last).clamp(0., 100.) as u32);
        let shown = self.player.frame(
            delta,
            self.down,
            self.pressed,
            self.pointer.0,
            self.pointer.1,
            self.size.0,
            self.size.1,
        )?;
        self.pressed = 0;
        self.closed = self.player.quit_requested();
        let block = self.player.take_audio();
        if self.pcm.len() + block.len() > 192000 {
            return Err("CrySirror PCM clock stalled".into());
        }
        self.pcm.extend(block);
        Ok(shown)
    }
    pub fn input(
        &mut self,
        kind: u32,
        x: f32,
        y: f32,
        code: i32,
        _value: f32,
    ) -> Result<(), JsValue> {
        if matches!(kind, 1..=3) {
            self.pointer = (x as i32, y as i32);
        }
        let mask = match kind {
            2 | 3 => match code {
                1 => buttons::MOUSE_LEFT,
                2 => buttons::MOUSE_RIGHT,
                _ => 0,
            },
            4 | 5 => match code {
                13 => buttons::ENTER,
                32 => buttons::SPACE,
                27 => buttons::ESCAPE,
                9 => buttons::TAB,
                16 => buttons::SHIFT,
                17 => buttons::CTRL,
                37 => buttons::LEFT,
                38 => buttons::UP,
                39 => buttons::RIGHT,
                40 => buttons::DOWN,
                _ => 0,
            },
            7 => {
                self.pointer = (-1, -1);
                self.down &= !((buttons::MOUSE_LEFT | buttons::MOUSE_RIGHT) as u32);
                return Ok(());
            }
            _ => 0,
        } as u32;
        if matches!(kind, 2 | 4) {
            self.pressed |= mask & !self.down;
            self.down |= mask;
        } else {
            self.down &= !mask;
        }
        Ok(())
    }
    pub fn resize(&mut self, w: u32, h: u32) -> Result<(), JsValue> {
        self.size = (w, h);
        Ok(())
    }
    pub fn pause(&mut self, _: u32) -> Result<(), JsValue> {
        self.last = None;
        self.down = 0;
        self.pressed = 0;
        self.pcm.clear();
        Ok(())
    }
    pub fn request_close(&mut self) -> Result<(), JsValue> {
        self.closed = true;
        Ok(())
    }
    pub fn take_closed(&mut self) -> bool {
        std::mem::take(&mut self.closed)
    }
}

#[wasm_bindgen(js_name=renderAudio)]
pub fn render_audio(out: &mut [f32]) {
    out.fill(0.);
    RUN.with_borrow_mut(|slot| {
        if let Some(run) = slot
            .as_mut()
            .filter(|r| r.status == shinki_emu_abi::SESSION_RUNNING)
        {
            let count = run.engine.pcm.len().min(out.len());
            for (sample, pcm) in out.iter_mut().zip(run.engine.pcm.drain(..count)) {
                *sample = pcm;
            }
        }
    });
}
