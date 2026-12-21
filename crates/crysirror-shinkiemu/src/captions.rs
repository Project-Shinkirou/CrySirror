// SPDX-License-Identifier: MPL-2.0
//! Opt-in scene text only. No VM, save or render state is mutated.
use crysirror_core::state::{ObjectId, SceneState, Visual};
use shinki_emu_abi as abi;
use std::time::{Duration, Instant};

pub(super) struct Capture {
    session: u64,
    sink: abi::CaptionV1,
    epoch: u64,
    sequence: u64,
    next: Instant,
    previous: Vec<(ObjectId, String, u64)>,
    serial: u64,
    draft: bool,
}

// The service is session-scoped and callable from the joined owner thread.
unsafe impl Send for Capture {}

impl Capture {
    pub(super) unsafe fn from_request(
        request: &abi::OpenRequest,
    ) -> Result<Option<Self>, abi::Status> {
        let Some(raw) = (unsafe { request.service::<abi::CaptionV1>(abi::CAPTION_SERVICE, 2) })?
        else {
            return Ok(None);
        };
        let sink = unsafe { *raw };
        if sink.publish.is_none() {
            return Err(abi::INVALID_ARGUMENT);
        }
        Ok(Some(Self {
            session: request.session_epoch,
            sink,
            epoch: 0,
            sequence: 0,
            next: Instant::now(),
            previous: vec![],
            serial: 0,
            draft: false,
        }))
    }
    pub(super) fn observe(&mut self, restored: u64, scene: &SceneState) {
        let now = Instant::now();
        let epoch = restored.saturating_add(1);
        let reset = self.epoch != epoch;
        if !reset && now < self.next {
            return;
        }
        self.next = now + Duration::from_millis(90);
        if reset {
            self.epoch = epoch;
            self.previous.clear();
        }
        let mut runs = scene
            .visuals()
            .iter()
            .filter_map(|(id, node)| {
                let Visual::Text(run) = &node.visual else {
                    return None;
                };
                (run.color.0[3] > 0 && !run.text.trim().is_empty() && !run.text.contains('\0'))
                    .then_some((*id, run))
            })
            .take(128)
            .collect::<Vec<_>>();
        runs.sort_by_key(|(id, r)| (r.bounds.y, r.bounds.x, *id));
        let mut budget: usize = 48 * 1024;
        let lines = runs
            .into_iter()
            .filter_map(|(id, r)| {
                budget = budget.checked_sub(r.text.len())?;
                let existing = self
                    .previous
                    .iter()
                    .find(|(k, s, _)| *k == id && s == &r.text);
                let serial = match existing {
                    Some((_, _, n)) => *n,
                    None => {
                        self.serial += 1;
                        self.serial
                    }
                };
                Some((id, r.text.clone(), serial))
            })
            .collect::<Vec<_>>();
        let changed = reset || self.previous != lines;
        if !changed && !self.draft {
            return;
        }
        self.previous = lines;
        self.sequence += 1;
        self.draft = changed && !self.previous.is_empty();
        let emit = if self.draft {
            self.sink.preview
        } else {
            self.sink.publish
        };
        let Some(emit) = emit else { return };
        let lines = self
            .previous
            .iter()
            .map(|(_, text, id)| serde_json::json!({"id":id.to_string(),"text":text}))
            .collect::<Vec<_>>();
        let mut bytes = serde_json::to_vec(&serde_json::json!({"lines":lines,"screen":true}))
            .unwrap_or_default();
        if bytes.len() > 65536 {
            bytes = br#"{"lines":[]}"#.to_vec()
        }
        unsafe {
            emit(
                self.sink.context,
                self.session,
                self.epoch,
                self.sequence,
                abi::Bytes::new(&bytes),
                abi::Bytes::EMPTY,
            )
        }
    }
}

#[test]
fn scene_lines_are_stable_until_cleared_or_restored() {
    use crysirror_core::state::{ClientId, Color, Command, Limits, Rect, TextRun, VisualNode};
    unsafe extern "C" fn emit(
        ptr: *mut std::ffi::c_void,
        _: u64,
        epoch: u64,
        _: u64,
        data: abi::Bytes,
        _: abi::Bytes,
    ) {
        let events = unsafe { &mut *ptr.cast::<Vec<(u64, String)>>() };
        if let Ok(text) = unsafe { data.text(65536) } {
            events.push((epoch, text.to_owned()));
        }
    }
    let mut events = Vec::<(u64, String)>::new();
    let sink = abi::CaptionV1 {
        context: std::ptr::from_mut(&mut events).cast(),
        publish: Some(emit),
        preview: None,
    };
    let mut capture = Capture {
        session: 2,
        sink,
        epoch: 0,
        sequence: 0,
        next: Instant::now(),
        previous: vec![],
        serial: 0,
        draft: false,
    };
    let mut scene = SceneState::default();
    scene
        .apply_batch(
            ClientId(1),
            &[Command::PutVisual {
                id: 0,
                node: VisualNode {
                    z: 0,
                    visual: Visual::Text(TextRun {
                        text: "synthetic".into(),
                        font: "test".into(),
                        size_px: 16,
                        bounds: Rect {
                            x: 0,
                            y: 0,
                            width: 80,
                            height: 20,
                        },
                        color: Color([255; 4]),
                        layout_profile: "fixture".into(),
                    }),
                },
            }],
            Limits::default(),
        )
        .unwrap();
    let mut step = |epoch, scene: &SceneState| {
        capture.next = Instant::now();
        capture.observe(epoch, scene);
    };
    step(0, &scene);
    step(0, &scene);
    step(0, &scene);
    step(1, &scene);
    step(1, &scene);
    scene.clear_client(ClientId(1));
    step(1, &scene);
    assert_eq!(events.len(), 3);
    assert_eq!([events[0].0, events[1].0], [1, 2]);
    let payload = |i: usize| serde_json::from_str::<serde_json::Value>(&events[i].1).unwrap();
    assert_eq!(payload(0)["lines"][0]["text"], "synthetic");
    assert_ne!(payload(0)["lines"][0]["id"], payload(1)["lines"][0]["id"]);
    assert_eq!(payload(2)["lines"], serde_json::json!([]));
}
