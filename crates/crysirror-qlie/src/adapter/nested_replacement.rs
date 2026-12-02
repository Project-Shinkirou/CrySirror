//! Asynchronous replacement of an embedded ABMP member.
use super::*;
use crysirror_core::{
    image_processing::{ImageJob, ImageProcessState, ImageResource},
    service::{MediaRequest, UploadedImage},
};

pub(super) struct NestedReplacement {
    object: String,
    requested: usize,
    slot: usize,
    path: String,
    bundle: resources::Bundle,
    decoded: Vec<Option<Arc<dyn ImageResource>>>,
    job: Option<ImageJob>,
}

impl NestedReplacement {
    fn poll(&mut self, h: &mut dyn HostServices, client: ClientId) -> Result<bool> {
        loop {
            if let Some(job) = &mut self.job {
                match job.poll()? {
                    ImageProcessState::Pending => return Ok(false),
                    ImageProcessState::Failed(error) => {
                        bail!("QLIE replacement animation image: {error}")
                    }
                    ImageProcessState::Ready(image) => {
                        self.decoded.push(Some(image));
                        self.job = None;
                    }
                }
            }
            let Some(member) = self.bundle.slot(self.decoded.len()) else {
                return Ok(true);
            };
            if member.bytes.is_empty()
                || member.nested.is_some()
                || member.model.is_some()
                || member.is_video()
            {
                self.decoded.push(None);
            } else {
                self.job = Some(
                    h.image_metadata(client)?
                        .begin_encoded(&member.name, member.bytes.clone())?,
                );
                return Ok(false);
            }
        }
    }
}

fn image_slots(bundle: &resources::Bundle, out: &mut BTreeSet<usize>) {
    for member in &bundle.images {
        out.insert(member.slot);
        if let Some(child) = &member.nested {
            image_slots(child, out);
        }
    }
}

fn rebase(bundle: &mut resources::Bundle, id: usize, slots: &[usize]) -> Result<()> {
    bundle.id = id;
    for member in &mut bundle.images {
        let local = member.slot;
        member.slot = *slots.get(local).context("QLIE replacement image slot")?;
        if let Some(child) = &mut member.nested {
            rebase(child, member.slot, slots)?;
        } else if member.model.is_none() && !member.is_video() {
            // The uploaded image resource now owns these pixels.
            member.bytes = Arc::from([]);
        }
    }
    Ok(())
}

impl QlieVm {
    pub(super) fn start_nested_replacement(
        &mut self,
        h: &mut dyn HostServices,
        object: &str,
        requested: usize,
        slot: usize,
        path: &str,
        bundle: resources::Bundle,
    ) -> Result<bool> {
        ensure!(
            self.nested_replacement.is_none(),
            "QLIE replacement animation ownership"
        );
        self.nested_replacement = Some(NestedReplacement {
            object: object.into(),
            requested,
            slot,
            path: path.into(),
            bundle,
            decoded: Vec::new(),
            job: None,
        });
        self.poll_nested_replacement(h, object, requested, path)
    }

    pub(super) fn poll_nested_replacement(
        &mut self,
        h: &mut dyn HostServices,
        object: &str,
        requested: usize,
        path: &str,
    ) -> Result<bool> {
        let pending = self
            .nested_replacement
            .as_mut()
            .context("QLIE replacement animation state")?;
        ensure!(
            pending.object == object && pending.requested == requested && pending.path == path,
            "QLIE replacement animation continuation owner",
        );
        if !pending.poll(h, self.client)? {
            return Ok(false);
        }
        let mut pending = self.nested_replacement.take().unwrap();
        let original = self.objects[object]
            .bundle
            .as_ref()
            .context("QLIE nested animation replacement requires a member")?;
        let member = original
            .slot(pending.slot)
            .context("QLIE replaced animation member")?;
        let mut retired = BTreeSet::from([pending.slot]);
        if let Some(child) = &member.nested {
            image_slots(child, &mut retired);
        }
        let mut occupied = BTreeSet::new();
        image_slots(original, &mut occupied);
        let slots: Vec<_> = (0..1024)
            .filter(|slot| {
                *slot != pending.slot && (!occupied.contains(slot) || retired.contains(slot))
            })
            .take(pending.decoded.len())
            .collect();
        ensure!(
            slots.len() == pending.decoded.len(),
            "QLIE embedded image slot limit"
        );
        rebase(&mut pending.bundle, pending.slot, &slots)?;

        let count = pending.decoded.iter().flatten().count() as u32;
        self.next_image
            .checked_add(count)
            .context("QLIE image id exhausted")?;
        let mut uploads: Vec<(usize, UploadedImage)> = Vec::new();
        for (slot, image) in slots.into_iter().zip(pending.decoded) {
            let Some(image) = image else { continue };
            self.next_image += 1;
            match h.publish_image_resource(self.client, self.next_image, image) {
                Ok(upload) => uploads.push((slot, upload)),
                Err(error) => {
                    for (_, upload) in uploads {
                        h.release_image_resource(self.client, upload.path.relative())?;
                    }
                    return Err(error.into());
                }
            }
        }

        let o = self.objects.get_mut(object).unwrap();
        let mut stale = BTreeSet::new();
        let mut media_to_release = Vec::new();
        for &slot in &retired {
            for image in o
                .images
                .get_mut(slot)
                .and_then(Option::take)
                .into_iter()
                .chain(o.originals.remove(&slot))
            {
                stale.insert(image.path.relative().to_owned());
            }
            if let Some(media) = o.embedded_media.remove(&slot) {
                media_to_release.push(media.id);
            }
            o.animation_clocks.remove(&slot);
            o.properties.remove(&format!("empty_slot/{slot}"));
        }
        o.events
            .retain(|(bundle, _, _), _| !retired.contains(bundle));
        for (slot, image) in uploads {
            if o.images.len() <= slot {
                o.images.resize(slot + 1, None);
            }
            o.images[slot] = Some(image);
        }
        let member = o.bundle.as_mut().unwrap().slot_mut(pending.slot).unwrap();
        member.metadata["kind"] = json!(6);
        member.bytes = Arc::from([]);
        member.model = None;
        member.scene_model = None;
        member.nested = Some(Box::new(pending.bundle));
        o.properties.insert(
            format!("save/replace/{requested}"),
            vec![Value::Text(pending.path)],
        );
        for id in media_to_release {
            h.media_request(self.client, MediaRequest::Remove { id })?;
            self.media_ids.remove(&id);
        }
        for path in stale {
            h.release_image_resource(self.client, &path)?;
        }
        Ok(true)
    }
}
