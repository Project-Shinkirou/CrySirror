// SPDX-License-Identifier: MPL-2.0
//! LUCA System native scenario records.
#![forbid(unsafe_code)]
use anyhow::{Context, Result, ensure};
use crysirror_core::service::AssetReader;
use crysirror_resource::{Archive, ArchiveFormat, DecodeContext, luca_pak::LucaPak, read_all};
use std::sync::Arc;

pub mod adapter;
mod clip;
pub mod gallery;
mod labels;
pub mod media;
pub mod movie;
pub mod save;
pub mod scene;
pub mod script;
pub mod stage;
pub mod vm;
pub mod voice;
pub const CHAPTERS: std::ops::RangeInclusive<u32> = 1..=9;

/// Text operand order in the trilingual Windows edition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Language {
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-CN")]
    SimplifiedChinese,
}

/// Trilingual Harmonia Full HD profile. Other LUCA releases can have different
/// string counts and opcodes even with the same PAK layout.
#[derive(Clone)]
pub struct Harmonia {
    scripts: Arc<dyn Archive>,
    params: Arc<dyn Archive>,
}

impl Harmonia {
    pub fn open(
        scripts: Arc<dyn AssetReader>,
        params: Arc<dyn AssetReader>,
        cx: &DecodeContext,
    ) -> Result<Self> {
        let scripts = LucaPak.open(scripts, cx)?;
        let params = LucaPak.open(params, cx)?;
        ensure!(
            scripts.entries().len() == 18
                && scripts.resolve("_task") == Some(18)
                && scripts.resolve("_scr_label") == Some(17)
                && scripts.resolve("_varnum") == Some(14)
                && params.entries().len() == 5
                && params.resolve("_cggallery") == Some(990)
                && params.resolve("_movie_adjust") == Some(994),
            "unrecognized LUCA scenario and parameter tables"
        );
        let prefix = scripts.entries()[0]
            .path
            .strip_suffix("_00章")
            .context("LUCA chapter zero")?;
        ensure!(
            !prefix.is_empty()
                && CHAPTERS
                    .clone()
                    .all(|id| scripts.resolve(&format!("{prefix}_{:02}章", id - 1)) == Some(id)),
            "LUCA chapter sequence"
        );
        Ok(Self {
            scripts: scripts.into(),
            params: params.into(),
        })
    }

    /// Only the requested chapter is materialized. The file's directory also
    /// contains initialization tables which are not chapter bytecode.
    pub fn chapter(&self, id: u32, cx: &DecodeContext) -> Result<Vec<u8>> {
        ensure!(CHAPTERS.contains(&id), "LUCA chapter ID {id}");
        let reader = self.scripts.open(id, cx)?;
        let bytes = read_all(reader.as_ref(), cx.limits.max_entry_size.min(4 << 20))?;
        ensure!(
            script::Record::at(&bytes, 0)?.opcode == 0x1a,
            "LUCA chapter {id} has no startup"
        );
        Ok(bytes)
    }
}
