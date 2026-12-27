// SPDX-License-Identifier: MPL-2.0
//! Harmonia FHD background movies use IMAGELOAD and the image-layer
//! address space. The reader and decoded pictures belong to the host.
use crate::media::ImageLoad;
use anyhow::{Context, Result, ensure};
use crysirror_core::{
    path::VfsPath,
    service::{AssetReader, HostServices, MediaPhase, MediaRequest, MediaSourceOptions},
    state::ClientId,
};
use crysirror_io::AssetIo;
use crysirror_resource::{Archive, DecodeContext};
use crysirror_video::webm::{Demuxer, Mvt};
use std::sync::Arc;

/// Prepared on the resource worker before admission to the host queue.
pub struct MovieSource {
    client: ClientId,
    source: Arc<dyn AssetReader>,
    layout: Mvt,
}

impl MovieSource {
    /// Pass the client's BGMOVIE bank after resolving the image ID.
    pub fn prepare(load: &ImageLoad, bank: &dyn Archive, cx: &DecodeContext) -> Result<Self> {
        ensure!(
            (0..8).contains(&load.slot)
                && (0..10).contains(&load.mode)
                && matches!(load.options.len(), 0 | 1 | 10)
                && load.options.iter().all(|&n| n == 0),
            "unsupported LUCA movie image options"
        );
        let source = bank.open(u32::from(load.id), cx)?;
        let demux = Demuxer::new(AssetIo::new(source.clone())?)?;
        let layout = demux.mvt().context("expected LUCA MVT")?;
        cx.check_cancelled()?;
        Ok(Self {
            client: cx.client,
            source,
            layout,
        })
    }

    /// The owner supplies an unused client-local handle. Keep the previous
    /// layer until this one has published a picture.
    pub fn play(self, host: &mut dyn HostServices, id: u32) -> Result<MovieLayer> {
        match host.media_info(self.client, id) {
            Ok(_) => anyhow::bail!("LUCA movie handle already occupied"),
            Err(crysirror_core::Error::NotFound) => {}
            Err(e) => return Err(e.into()),
        }
        let path = host.media_reader(
            self.client,
            id,
            self.source,
            MediaSourceOptions {
                // MVT byte 22 reaches the end-of-stream branch at RVA 0x58DC0
                // through 0x58940. BGM/SE are separate scenario commands.
                looping: self.layout.flags[0] != 0,
                audio: false,
                gain: 1.,
            },
        )?;
        Ok(MovieLayer {
            client: self.client,
            id,
            path,
            layout: self.layout,
        })
    }
}

/// Keep the handle live while the compositor uses its surface.
#[must_use = "remove the movie when its layer is retired"]
pub struct MovieLayer {
    client: ClientId,
    id: u32,
    path: VfsPath,
    layout: Mvt,
}

impl MovieLayer {
    pub fn display(&self) -> [u32; 2] {
        self.layout.display
    }

    /// A newly admitted media handle starts with a placeholder texture.
    /// Do not resume IMAGELOAD until the actual picture has been published.
    pub fn surface(&self, host: &dyn HostServices) -> Result<Option<&VfsPath>> {
        let info = host.media_info(self.client, self.id)?;
        match info.phase {
            MediaPhase::Loading => Ok(None),
            MediaPhase::Playing | MediaPhase::Ended => {
                if info.published_frames == 0 && info.phase == MediaPhase::Playing {
                    return Ok(None);
                }
                ensure!(
                    info.published_frames > 0 && info.size == Some(self.layout.size),
                    "invalid LUCA movie picture"
                );
                Ok(Some(&self.path))
            }
            state => anyhow::bail!("LUCA movie {} {state:?}", self.id),
        }
    }

    pub fn remove(self, host: &mut dyn HostServices) -> Result<()> {
        host.media_request(self.client, MediaRequest::Remove { id: self.id })?;
        Ok(())
    }
}
