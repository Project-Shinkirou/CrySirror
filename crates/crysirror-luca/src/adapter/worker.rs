// SPDX-License-Identifier: MPL-2.0
//! The worker owns the script and client readers only while the owner
//! has no outstanding VM receipt to resolve. It never borrows host services.
use super::*;
use crysirror_core::{
    path::{Mount, VfsPath},
    service::ClientStorage,
};
use crysirror_resource::{Archive, ArchiveFormat, luca_pak::LucaPak};
use crysirror_tasks::Cancellation;

pub(super) struct Banks {
    other: Box<dyn Archive>,
    movies: Box<dyn Archive>,
    pub(super) windows: Option<window::Backgrounds>,
    pub(super) stills: Vec<Arc<dyn Archive>>,
    voices: Arc<dyn Archive>,
    pub(super) speakers: Option<Arc<speakers::Speakers>>,
    pub(super) system_effects: Option<Box<dyn Archive>>,
    pub(super) music: Box<dyn Archive>,
    pub(super) effects: Box<dyn Archive>,
}

pub(super) struct Machine {
    pub(super) vm: Scenario,
    pub(super) backing: crate::save::Backing,
    pub(super) banks: Arc<Banks>,
    pub(super) game: Harmonia,
    pub(super) language: Language,
}

pub(super) enum Command {
    Credits(Event, credits::Assets),
    Picture(Prepared),
    Horror(Event, Clip),
    Voice(LogVoice),
    Message(Event, Option<Clip>),
    Sound(Event, Sound),
    Owner(Event),
    End,
}

impl Banks {
    pub(super) fn pictures(&self) -> Result<Pictures<'_>> {
        let stills = self.stills.iter().map(|bank| &**bank).collect::<Vec<_>>();
        Pictures::new(&*self.other, &*self.movies, &stills)
    }
}
pub(super) fn resolve_asset(
    storage: &dyn ClientStorage,
    cx: &DecodeContext,
    dir: &str,
    name: &str,
) -> Result<String> {
    cx.check_cancelled()?;
    let mut entries = storage
        .list(Mount::Asset, dir)?
        .into_iter()
        .filter(|v| v.eq_ignore_ascii_case(name));
    let found = entries
        .next()
        .with_context(|| format!("missing LUCA {dir}/{name}"))?;
    ensure!(entries.next().is_none(), "ambiguous LUCA {dir}/{name}");
    Ok(if dir.is_empty() {
        found
    } else {
        format!("{dir}/{found}")
    })
}

impl Machine {
    pub(super) fn open(
        storage: Arc<dyn ClientStorage>,
        client: ClientId,
        config: Config,
        cancel: Cancellation,
    ) -> Result<(Self, Option<font::Encoded>, Settings)> {
        let cx = DecodeContext::new(client).with_cancellation(cancel);
        let resolve = |dir: &str, name: &str| resolve_asset(&*storage, &cx, dir, name);
        let root = resolve(&config.root, "files")?;
        let read = |dir: &str, name: &str| -> Result<_> {
            let path = resolve(dir, name)?;
            Ok(storage.open_read(&VfsPath::new(Mount::Asset, &path)?)?)
        };
        let game = Harmonia::open(read(&root, "SCRIPT.PAK")?, read(&root, "PARAM.PAK")?, &cx)?;
        let mut vm = Scenario::start(&game, &cx)?;
        let archive = |group: &str, name: &str| -> Result<_> {
            LucaPak
                .open(read(&resolve(&root, group)?, name)?, &cx)
                .with_context(|| format!("LUCA {name}"))
        };
        let voices = archive("voice", "VOICE.PAK")?;
        let samples = (config.title && game.params.resolve("_voice_param").is_some())
            .then(|| archive("voice", "SYSVOICE.PAK"))
            .transpose()?;
        let language = config.language;
        let mut settings = Settings::new(config);
        settings.load(storage.as_ref())?;
        let config = &settings.config;
        let speakers =
            speakers::Speakers::load(&game, &*voices, samples.as_deref(), &settings, &cx)?;
        let group = if config.language == Language::SimplifiedChinese {
            "fontzc_win32_1920"
        } else {
            "font_win32_1920"
        };
        let prefix = if config.language == Language::SimplifiedChinese {
            "FONTZC"
        } else {
            "FONT"
        };
        // Explicit project faces stay authoritative. Script-only projects
        // with no font archives use their configured host alias.
        let has_font_banks = storage.list(Mount::Asset, &root)?.iter().any(|name| {
            name.eq_ignore_ascii_case("font_win32_1920")
                || name.eq_ignore_ascii_case("fontzc_win32_1920")
        });
        let strikes = if config.font == "default" && has_font_banks {
            let source = font::Source {
                info: archive(group, &format!("{prefix}__INFO.PAK"))?.into(),
                dir: resolve(&root, group)?,
                language,
            };
            let strikes = source.load(&*storage, settings.style(), &cx)?;
            settings.fonts = Some(source);
            Some(strikes)
        } else {
            None
        };
        let stills = [
            "BGCG.PAK",
            "EVENTCG.PAK",
            "CHARCG.PAK",
            "SYSCG.PAK",
            "SYSCG2.PAK",
            "PARTS.PAK",
            "MANUAL.PAK",
        ]
        .iter()
        .map(|name| archive("image", name).map(Arc::<dyn Archive>::from))
        .collect::<Result<Vec<_>>>()?;
        let banks = Banks {
            other: archive("image", "OTHCG.PAK")?,
            movies: archive("image", "BGMOVIE.PAK")?,
            windows: window::backgrounds(&*stills[5], has_font_banks || samples.is_some(), &cx)?,
            stills,
            voices: voices.into(),
            speakers,
            system_effects: if config.title {
                Some(LucaPak.open(read(&root, "SYSSE.PAK")?, &cx)?)
            } else {
                None
            },
            music: archive("music", "MUSIC.PAK")?,
            effects: archive("se", "SE.PAK")?,
        };
        let backing = crate::save::Backing::open(storage, &game, &cx, &mut vm)?;
        Ok((
            Self {
                backing,
                vm,
                banks: Arc::new(banks),
                game,
                language,
            },
            strikes,
            settings,
        ))
    }

    pub(super) fn voices(&self) -> Arc<dyn Archive> {
        self.banks.voices.clone()
    }

    pub(super) fn slots(
        &self,
        pool: &TaskPool,
        storage: Arc<dyn ClientStorage>,
        mode: slots::Mode,
    ) -> Result<slots::Browser> {
        let parts = self.banks.stills.get(5).context("missing LUCA PARTS")?;
        slots::Browser::open(
            pool,
            self.vm.client,
            self.game.clone(),
            self.language,
            storage,
            parts.clone(),
            mode,
        )
    }

    pub(super) fn album(&self, pool: &TaskPool) -> Result<album::Album> {
        let [_, events, _, ui, thumbs, ..] = self.banks.stills.as_slice() else {
            bail!("missing LUCA gallery banks")
        };
        album::Album::open(
            pool,
            &self.vm,
            self.game.clone(),
            self.language,
            events.clone(),
            ui.clone(),
            thumbs.clone(),
        )
    }

    pub(super) fn next(
        mut self,
        cancel: Cancellation,
        skipping: bool,
        return_to_title: bool,
    ) -> Result<(Self, Command)> {
        let cx = DecodeContext::new(self.vm.client).with_cancellation(cancel);
        let chapter = self.vm.location().chapter;
        let event = self.vm.run(&cx, |id| match id {
            // Harmonia 0x2D6500 routes #24003 to the fast-forward check.
            24003 => Ok(i32::from(skipping)),
            _ => bail!("unbound LUCA variable {id}"),
        })?;
        if event.is_none() || chapter != self.vm.location().chapter {
            self.backing.flush(&mut self.vm, &cx)?;
        }
        let Some(event) = event else {
            if return_to_title {
                // Keep the same guarded save backing and registered banks. Only
                // the next playthrough's script session and transient state reset.
                let mut fresh = Scenario::start(&self.game, &cx)?;
                fresh.import_system(
                    self.vm
                        .system
                        .take()
                        .context("missing LUCA title profile")?,
                )?;
                self.vm = fresh;
            }
            return Ok((self, Command::End));
        };
        let location = event.location;
        let command = self
            .prepare(event, &cx)
            .with_context(|| format!("LUCA chapter {} PC {}", location.chapter, location.pc))?;
        Ok((self, command))
    }

    pub(super) fn prepare(&self, event: Event, cx: &DecodeContext) -> Result<Command> {
        let banks = &self.banks;
        match &event.operation {
            Operation::Media(crate::media::Media::Image(load)) if load.id >= 65100 => {
                Ok(Command::Picture(Prepared::color_bg(event, &self.game, cx)?))
            }
            op if Pictures::accepts(op) => {
                let job = if matches!(
                    op,
                    Operation::Media(_)
                        | Operation::Native {
                            opcode: 0x4b | 0x67,
                            ..
                        }
                ) {
                    banks.pictures()?.prepare(event, self.language, cx)?
                } else {
                    Prepared::command(event, cx)?
                };
                Ok(Command::Picture(job))
            }
            Operation::Native {
                opcode: 0x7c,
                operands,
            } if operands.as_slice() == [3, 0, 5, 0, 255, 255] => {
                let tasks = self.game.scripts.open(18, cx)?;
                let names = crysirror_resource::read_all(&*tasks, 4096)?;
                ensure!(
                    names.split(|&b| b == 0).nth(2) == Some(b"task::SionaHorrorFlash".as_slice()),
                    "unexpected LUCA flash task"
                );
                Ok(Command::Horror(
                    event,
                    Clip::load(&*banks.effects, horror::THUNDER, cx, 64 << 20)?,
                ))
            }
            Operation::Native {
                opcode: 0x7c,
                operands,
            } if operands.starts_with(&[4, 0]) => {
                Ok(Command::Picture(Prepared::noise(event, &self.game, cx)?))
            }
            Operation::Native {
                opcode: 0x7c,
                operands,
            } if operands.starts_with(&[5, 0]) => Ok(Command::Picture(Prepared::soft_filter(
                event, &self.game, cx,
            )?)),
            Operation::Native {
                opcode: 0x7c,
                operands,
            } if operands.as_slice() == [6, 0] => Ok(Command::Credits(
                event,
                credits::Assets::prepare(
                    &self.game,
                    &*banks.other,
                    &*banks.music,
                    self.language,
                    cx,
                )?,
            )),
            Operation::Native { opcode: 0x7c, .. } => {
                let parts = banks
                    .stills
                    .iter()
                    .find(|bank| bank.entries().first().is_some_and(|e| e.id == 64000))
                    .context("missing LUCA PARTS")?;
                Ok(Command::Picture(Prepared::sandstorm(
                    event, &self.game, &**parts, cx,
                )?))
            }
            Operation::Native {
                opcode: opcode @ (0x6d | 0x72 | 0x73 | 0x75),
                operands,
            } => {
                let sound = Sound::control(*opcode, operands)?;
                Ok(Command::Sound(event, sound))
            }
            Operation::Media(media) => {
                let sound = Sound::prepare(media, banks, cx)?;
                Ok(Command::Sound(event, sound))
            }
            Operation::Text(line)
                if matches!(line.kind, Kind::Log(0)) && line.voice == 0 && line.control == 0x10 =>
            {
                Ok(Command::Owner(event))
            }
            Operation::Text(line) if matches!(line.kind, Kind::Log(_)) => {
                Ok(Command::Voice(LogVoice::prepare_with_levels(
                    event,
                    &*banks.voices,
                    cx,
                    speakers::levels(&banks.speakers),
                )?))
            }
            Operation::Text(line) => {
                let source = (line.voice != 0)
                    .then(|| {
                        crate::voice::source(
                            &*banks.voices,
                            line.voice,
                            cx,
                            speakers::levels(&banks.speakers),
                        )
                    })
                    .transpose()?;
                Ok(Command::Message(event, source))
            }
            _ => Ok(Command::Owner(event)),
        }
    }
}
