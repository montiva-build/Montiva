// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors
//! Fonts, and the styled words of a title.

use super::*;

impl Studio {
    // ── fonts ──

    /// The families a title can be set in, in the order the picker shows
    /// them: the bundled face; then the user's own - the project's fonts
    /// and the app's installed ones, once each, in alphabetical order; then
    /// the system's, likewise, less any already listed.
    pub fn font_families(&self) -> Vec<String> {
        let mut out = vec![concat_text::BUNDLED_FAMILY.to_owned()];
        let mut own: Vec<String> = self
            .installed_fonts
            .iter()
            .map(|(family, _)| family.clone())
            .chain(self.doc().fonts.iter().map(|font| font.family.clone()))
            .filter(|family| !family.is_empty())
            .collect();
        own.sort_by_cached_key(|family| family.to_lowercase());
        own.dedup();
        let mut held: std::collections::HashSet<String> = out
            .iter()
            .map(|family| family.to_ascii_lowercase())
            .collect();
        for family in own.into_iter().chain(self.system_fonts.iter().cloned()) {
            if held.insert(family.to_ascii_lowercase()) {
                out.push(family);
            }
        }
        out
    }

    /// What [`Studio::font_families`] is made of, hashed: the same number
    /// for the same list, without building it.
    pub(super) fn fonts_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.installed_fonts.hash(&mut hasher);
        for font in &self.doc().fonts {
            font.family.hash(&mut hasher);
        }
        self.system_fonts.hash(&mut hasher);
        hasher.finish()
    }

    /// The machine's families have been read; see `system_fonts`.
    pub fn system_fonts_known(&mut self, families: Vec<String>) {
        self.system_fonts = families;
    }

    /// Font files the user picked: each is copied to the app's own folder,
    /// so it is there next session and for every project, and registered
    /// on this project; the selected title is set in the first of them.
    pub fn import_fonts(&mut self, paths: Vec<std::path::PathBuf>) {
        log::debug!("fonts: importing {} file(s)", paths.len());
        let mut first: Option<String> = None;
        for path in paths {
            let families = concat_text::families_in(&path);
            let file_name = crate::studio::file_name_of(&path.to_string_lossy());
            if families.is_empty() {
                log::warn!(
                    "fonts: {file_name} was picked as a font and holds none; it is not imported"
                );
                self.notify(&tf("studio.notAFont", &[&path.display()]), true);
                continue;
            }
            let Some(installed) = presets::install_font_file(&self.host.dirs, &path) else {
                log::warn!(
                    "fonts: {file_name} could not be copied into Montiva's fonts; it is not imported"
                );
                self.notify(&tf("studio.notAFont", &[&path.display()]), true);
                continue;
            };
            log::info!("fonts: imported {file_name} · {}", families.join(", "));
            let file = installed.to_string_lossy().into_owned();
            for family in families {
                if !self.installed_fonts.iter().any(|(held, _)| *held == family) {
                    self.installed_fonts.push((family.clone(), file.clone()));
                }
                self.ensure_font(&family);
                first.get_or_insert(family);
            }
        }
        if let Some(family) = first {
            self.notify(&tf("studio.fontImported", &[&family]), false);
            if self.sole_selection().is_some() {
                self.clip_set_text(ClipTextField::FontFamily, &family);
                self.clip_commit();
            }
        }
    }

    /// Registers the file behind one of the app's installed families on the
    /// project, once, so the painter - which reads a project's fonts and
    /// the system's, and nothing else - finds it. Nothing for a family the
    /// project already carries, or one that is not the app's to register.
    pub(super) fn ensure_font(&mut self, family: &str) {
        let family = family.trim().trim_matches('"');
        let carried =
            self.session.is_some() && self.doc().fonts.iter().any(|font| font.family == family);
        if carried {
            return;
        }
        let Some((_, path)) = self.installed_fonts.iter().find(|(held, _)| held == family) else {
            return;
        };
        let (family, path) = (family.to_owned(), path.clone());
        self.apply(Command::AddFont { family, path });
    }

    pub fn clip_set_colour(&mut self, field: ClipTextField, value: slint::Color) {
        if field == ClipTextField::Color
            && let Some((id, start, end)) = self.styled_words()
        {
            let mut opaque = doc_view::from_slint(value);
            opaque.a = 255;
            let patch = concat_doc::commands::RunStyle {
                color: Some(opaque),
                ..Default::default()
            };
            self.style_words(&id, start, end, &patch);
            return;
        }
        // A caption's colours are its lane's: every caption's.
        let ids = self.style_targets();
        if ids.is_empty() {
            return;
        }
        self.commit_targets = ids.clone();
        self.begin_echo();
        let colour = doc_view::from_slint(value);
        for id in ids {
            self.echo_edit(&id, |clip| {
                let Some(text) = doc_view::title_mut(clip) else {
                    return;
                };
                match field {
                    // The fill is the words' own colour; its strength is
                    // the title's opacity.
                    ClipTextField::Color => text.color = model::Color { a: 255, ..colour },
                    ClipTextField::StrokeColor => text.stroke_color = colour,
                    // A plate seen through entirely is no plate.
                    ClipTextField::Background => text.plate = (colour.a > 0).then_some(colour),
                    _ => {}
                }
            });
        }
    }

    /// One of a shape's colours from the Shape section: 0 the fill, 1 the
    /// blend's second colour, 2 the outline - a line's own colour - and 3
    /// the shadow. Each keeps its alpha.
    pub fn clip_shape_colour(&mut self, which: i32, value: slint::Color) {
        let ids = self.edit_targets();
        if ids.is_empty() {
            return;
        }
        self.commit_targets = ids.clone();
        self.begin_echo();
        let colour = doc_view::from_slint(value);
        for id in ids {
            self.echo_edit(&id, |clip| {
                let Some(shape) = doc_view::shape_mut(clip) else {
                    return;
                };
                match which {
                    0 => shape.fill = Some(colour),
                    1 => {
                        shape
                            .gradient
                            .get_or_insert(model::Gradient {
                                color: colour,
                                angle: 0.0,
                                radial: false,
                            })
                            .color = colour;
                    }
                    2 => shape.stroke = Some(colour),
                    3 => {
                        shape
                            .shadow
                            .get_or_insert(model::ShapeShadow {
                                color: colour,
                                angle: 90.0,
                                distance: 0.01,
                                blur: 0.02,
                            })
                            .color = colour;
                    }
                    _ => {}
                }
            });
        }
    }

    // ── styled words ──
    //
    // A title is one look, and over it some of its words can wear their
    // own: drag over them in the Text tab's box and the colour, B/I/U/S
    // and size go on those words alone, the way After Effects recolours
    // a dragged-over word. They are runs on the title's style, kept
    // with the words as they are typed.

    /// The text box's selection, from the box: where its anchor and its
    /// cursor are, as bytes into its words. A selection with nothing in it
    /// - a caret - styles the whole title again.
    pub fn select_words(&mut self, anchor: i32, cursor: i32) {
        let Some(id) = self.sole_selection() else {
            self.words = None;
            return;
        };
        let Some(content) = self
            .clip(&id)
            .and_then(doc_view::title)
            .map(|text| text.content.clone())
        else {
            self.words = None;
            return;
        };
        let (anchor, cursor) = (char_at(&content, anchor), char_at(&content, cursor));
        let (start, end) = (anchor.min(cursor), anchor.max(cursor));
        self.words = (start < end).then_some((id, start, end));
    }

    /// The selected words the styling controls are aimed at, while there
    /// are some on the title still selected alone: (clip, start, end) in
    /// characters, clamped to its words.
    pub(super) fn styled_words(&self) -> Option<(String, usize, usize)> {
        let (id, start, end) = self.words.as_ref()?;
        if self.sole_selection().as_deref() != Some(id.as_str()) {
            return None;
        }
        let text = doc_view::title(self.clip(id)?)?;
        let count = doc_view::char_count(text);
        let (start, end) = ((*start).min(count), (*end).min(count));
        (start < end).then(|| (id.clone(), start, end))
    }

    /// What a typography control means for some words: the override it
    /// lays on them, or none for a control that is the whole title's -
    /// its outline, its box, its alignment. A size is kept relative to the
    /// title's, so the words stay bigger by as much when the title grows.
    pub(super) fn word_patch(
        &self,
        id: &str,
        field: ClipField,
        value: f64,
    ) -> Option<concat_doc::commands::RunStyle> {
        let mut patch = concat_doc::commands::RunStyle::default();
        match field {
            // A size is the line's, never one word's: see `clip_set`.
            ClipField::FontSize => return None,
            ClipField::FontWeight => patch.font_weight = Some(value.clamp(100.0, 900.0)),
            ClipField::Italic => patch.italic = Some(value != 0.0),
            ClipField::Underline => patch.underline = Some(value != 0.0),
            ClipField::Strikethrough => patch.strikethrough = Some(value != 0.0),
            _ => return None,
        }
        Some(patch)
    }

    /// Lays `patch` over the characters `start..end` of a title, on the
    /// echo, for the inspector's commit to land as one step.
    pub(super) fn style_words(
        &mut self,
        id: &str,
        start: usize,
        end: usize,
        patch: &concat_doc::commands::RunStyle,
    ) {
        self.commit_targets = vec![id.to_owned()];
        self.begin_echo();
        self.echo_edit(id, |clip| {
            if let Some(text) = doc_view::title_mut(clip) {
                text.runs =
                    doc_view::restyle_runs(&text.runs, start as u32, end as u32, Some(patch));
            }
        });
    }

    /// The selected words back in the title's own look.
    pub fn reset_words(&mut self) {
        let Some((id, start, end)) = self.styled_words() else {
            return;
        };
        self.commit_targets = vec![id.clone()];
        self.begin_echo();
        self.echo_edit(&id, |clip| {
            if let Some(text) = doc_view::title_mut(clip) {
                text.runs = doc_view::restyle_runs(&text.runs, start as u32, end as u32, None);
            }
        });
        self.clip_commit();
    }

    /// The selected title's look becomes the one new titles start from,
    /// and the one generated captions are set in: its family, weight,
    /// colours, stroke, shadow and background, never its words. Kept in
    /// the preferences, so it outlives the project.
    /// https://github.com/jub0t/Concat/issues/224
    pub fn use_title_style_for_new(&mut self) {
        let Some(mut style) = self
            .edit_targets()
            .first()
            .and_then(|id| self.clip(id))
            .and_then(doc_view::title)
            .cloned()
        else {
            return;
        };
        // The words are this title's own, and so are the looks of some of
        // them: a run says nothing about another title's words.
        style.content.clear();
        style.runs.clear();
        self.prefs.title_look = Some(crate::prefs::TitleLook::from_title(&style));
        self.prefs.save(&self.host.dirs);
        self.notify(&t("textPanel.newTitlesUseThisStyle"), false);
    }

    /// The inspector's gesture is over: what differs between the echo and
    /// the session becomes commands, as one batch.
    /// An inspector control changed something on the echo and wants it
    /// committed. Held, not applied: a knob commits on every move, and the
    /// command, the mix and the publish happen once the moves pause. The
    /// monitor follows the echo in the meantime.
    pub fn clip_commit(&mut self) {
        self.commit_pending = true;
        self.request_preview();
        self.commit_timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(120),
            || {
                crate::host::Shell::with(|shell, app| {
                    shell.studio.borrow_mut().flush_commit();
                    shell.studio.borrow().publish(&app, &shell.models);
                });
            },
        );
    }

    /// Lands the held commit now, if there is one. Called before anything
    /// that would drop the echo it lives on - a command from elsewhere, an
    /// undo, a gesture on the lanes or the stage.
    pub fn flush_commit(&mut self) {
        if !self.commit_pending {
            return;
        }
        self.commit_pending = false;
        self.commit_timer.stop();
        self.commit_now();
    }

    pub(super) fn commit_now(&mut self) {
        // The clips the echo was written for, whatever is selected now; see
        // `commit_targets`. The selection is the fallback for a commit asked
        // for with nothing written, which has nothing to land anyway.
        let mut ids = std::mem::take(&mut self.commit_targets);
        if ids.is_empty() {
            ids = self.sole_selection().into_iter().collect();
        }
        let Some(echo) = self.echo.take() else {
            return;
        };
        let mut commands = Vec::new();
        for id in &ids {
            let Some(item) = doc_view::parse::<ItemId>(id) else {
                continue;
            };
            let (Some(after), Some(before)) = (
                doc_view::item(&echo, item),
                doc_view::item(self.committed(), item),
            ) else {
                continue;
            };
            commands.extend(clip_edit_commands(
                item,
                before,
                after,
                self.prefs.magnetic(),
            ));
        }
        if commands.is_empty() {
            return;
        }
        // Every caption of a caption lane restyled or moved (the batch
        // `style_targets` made of one, or all of them selected): the lane's
        // look follows, so captions laid on it later take this one.
        // One lane at a time: a selection can span caption lanes, and each
        // lane keeps its own look.
        let mut seen: Vec<model::LaneId> = Vec::new();
        for id in &ids {
            let Some(after) = doc_view::item_by(&echo, id) else {
                continue;
            };
            let lane = after.lane;
            if seen.contains(&lane) {
                continue;
            }
            seen.push(lane);
            let Some(look) = doc_view::lane(self.committed(), lane).and_then(|lane| lane.captions.as_ref())
            else {
                continue;
            };
            if let Some(next) = lane_look_after(&echo, lane, &ids, look) {
                commands.push(Command::SetCaptionLook {
                    lane,
                    look: Some(next),
                });
            }
        }
        // One undo step per gesture, not per pointer move: a commit that
        // changes the same things on the same clips as the last, within a
        // moment of it, folds into the last one's step. The editor does the
        // folding; this decides when a pause is long enough to be a new
        // gesture on the same knob.
        let key = format!("{}:{}", ids.join("+"), commit_key(&commands));
        let now = std::time::Instant::now();
        self.continue_gesture(&key, now);
        let command = match commands.len() {
            1 => commands.remove(0),
            _ => Command::Batch { commands },
        };
        self.apply_within(&key, command);
        self.last_commit = Some((key, now));
    }

    // ── caption styles ──

    /// Sets a caption style on the captions already on the timeline, the
    /// way a style picked with a caption track selected should: every
    /// caption of that lane restyled as one undo step, exactly as the
    /// style's own look would restyle a manual text clip. Remembering the
    /// pick for captions placed later is the caller's; this is what makes
    /// it show on the captions that are already there - an imported SRT
    /// track included, which nothing else reaches.
    pub fn apply_caption_style(&mut self, id: &str) {
        let Some(package) = concat_host::caption_styles::find(&self.host.dirs, id) else {
            return;
        };
        // A title that is not a caption takes the same look, in the same
        // click: the styles are the presets the Text tab shows, and a title
        // off a caption lane is still text somebody wants to look like one.
        self.apply_caption_style_to_titles(&package);
        let mut commands = Vec::new();
        for lane in caption_style_lanes(self.doc(), &self.selection) {
            let Some(current) = doc_view::lane(self.doc(), lane).and_then(|lane| lane.captions.clone())
            else {
                continue;
            };
            // The lane keeps its size and its place; only the look changes,
            // so a pick never moves a caption that was put where it was
            // wanted.
            let look =
                model::CaptionLook::of(&package.title(current.title.font_size), current.offset_y);
            if look != current {
                commands.push(Command::SetCaptionLook {
                    lane,
                    look: Some(look),
                });
            }
        }
        match commands.len() {
            0 => {}
            1 => {
                self.apply(commands.remove(0));
            }
            _ => {
                self.apply(Command::Batch { commands });
            }
        }
        self.sync_caption_effects_for(package.effect.clone());
    }

    /// The look of `package` on every selected title that is not a caption,
    /// as one step, its own size and place kept: a caption lane's look is
    /// the lane's, and `apply_caption_style` writes that one.
    fn apply_caption_style_to_titles(
        &mut self,
        package: &concat_host::caption_styles::CaptionPackage,
    ) {
        let ids: Vec<String> = self
            .edit_targets()
            .into_iter()
            .filter(|id| {
                self.clip(id).is_some_and(|clip| {
                    self.kind(clip) == Kind::Text
                        && !self.lane_locked(clip.lane)
                        && !doc_view::lane(self.doc(), clip.lane)
                            .is_some_and(|lane| lane.captions.is_some())
                })
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        self.commit_targets = ids.clone();
        self.begin_echo();
        for id in &ids {
            let size = self
                .clip(id)
                .and_then(doc_view::title)
                .map_or(0.09, |title| title.font_size);
            let look = package.title(size);
            self.echo_edit(id, |clip| {
                if let Some(text) = doc_view::title_mut(clip) {
                    // The look is the package's; the words, the stretches of
                    // them styled apart and when each is said stay this
                    // title's own.
                    let (content, runs, words) = (
                        text.content.clone(),
                        text.runs.clone(),
                        text.words.clone(),
                    );
                    *text = look.clone();
                    text.content = content;
                    text.runs = runs;
                    text.words = words;
                }
            });
        }
        self.clip_commit();
    }

    /// The style `id` on every caption of every caption lane, whatever is
    /// selected - nothing, a clip, one caption, the whole track - and in
    /// one undo step. What the panel's "apply to every caption" sends, so
    /// a person who imported a subtitle file does not have to know what to
    /// select before the style will land. Returns how many cues it
    /// changed, for the panel to say out loud.
    pub fn apply_caption_style_everywhere(&mut self, id: &str) -> usize {
        let Some(package) = concat_host::caption_styles::find(&self.host.dirs, id) else {
            return 0;
        };
        let lanes: Vec<model::LaneId> = doc_view::lanes(self.doc())
            .into_iter()
            .filter(|lane| {
                doc_view::lane(self.doc(), *lane).is_some_and(|lane| lane.captions.is_some())
            })
            .collect();
        let mut commands = Vec::new();
        let mut changed = 0;
        for lane in lanes {
            let Some(current) = doc_view::lane(self.doc(), lane)
                .and_then(|lane| lane.captions.clone())
            else {
                continue;
            };
            let look =
                model::CaptionLook::of(&package.title(current.title.font_size), current.offset_y);
            if look == current {
                continue;
            }
            changed += doc_view::on_lane(self.doc(), lane).count();
            commands.push(Command::SetCaptionLook {
                lane,
                look: Some(look),
            });
        }
        match commands.len() {
            0 => {}
            1 => {
                self.apply(commands.remove(0));
            }
            _ => {
                self.apply(Command::Batch { commands });
            }
        }
        self.sync_caption_effects_for(package.effect.clone());
        changed
    }

    /// One size for every caption of the project, whatever is selected: the
    /// whole line at once, on every cue of every caption lane, as one undo
    /// step. What the caption panel's size control sends, so a person who
    /// imported a subtitle file sets the size of all of it once. Returns how
    /// many cues it resized.
    pub fn set_caption_size_everywhere(&mut self, size: f64) -> usize {
        let lanes: Vec<model::LaneId> = doc_view::lanes(self.doc())
            .into_iter()
            .filter(|lane| {
                doc_view::lane(self.doc(), *lane).is_some_and(|lane| lane.captions.is_some())
            })
            .collect();
        self.set_caption_size_on(&lanes, size)
    }

    /// The size of the cues `ids` name, every one of them: their lanes' size,
    /// because a caption lane has one look and a caption's size is part of it.
    /// Returns how many cues it resized.
    pub fn set_caption_size(&mut self, ids: &[String], size: f64) -> usize {
        let mut lanes: Vec<model::LaneId> = Vec::new();
        for id in ids {
            let Some(clip) = self.clip(id) else {
                continue;
            };
            if self.lane_locked(clip.lane) {
                continue;
            }
            if !doc_view::lane(self.doc(), clip.lane)
                .is_some_and(|lane| lane.captions.is_some())
            {
                continue;
            }
            if !lanes.contains(&clip.lane) {
                lanes.push(clip.lane);
            }
        }
        self.set_caption_size_on(&lanes, size)
    }

    /// One size on every caption of `lanes`, as one undo step - one step per
    /// drag, since a slider asks on every move - and the lane's own look
    /// carries it, so a caption placed there later takes it too. Returns how
    /// many cues it resized.
    fn set_caption_size_on(&mut self, lanes: &[model::LaneId], size: f64) -> usize {
        let size = size.clamp(0.01, 0.5);
        let mut commands = Vec::new();
        let mut changed = 0;
        for lane in lanes {
            let Some(current) = doc_view::lane(self.doc(), *lane)
                .and_then(|lane| lane.captions.clone())
            else {
                continue;
            };
            let mut look = current.clone();
            look.title.font_size = size;
            if look == current {
                continue;
            }
            changed += doc_view::on_lane(self.doc(), *lane)
                .filter(|(_, item)| doc_view::title(item).is_some())
                .count();
            commands.push(Command::SetCaptionLook {
                lane: *lane,
                look: Some(look),
            });
        }
        if commands.is_empty() {
            return 0;
        }
        // A slider's gesture, folded into one step: the same key each move,
        // and `continue_gesture` says when a new drag starts.
        let key = "caption-size".to_owned();
        let now = std::time::Instant::now();
        self.continue_gesture(&key, now);
        let command = match commands.len() {
            1 => commands.remove(0),
            _ => Command::Batch { commands },
        };
        self.apply_within(&key, command);
        self.last_commit = Some((key, now));
        changed
    }

    /// How many captions the timeline shows, over every caption lane.
    pub fn caption_count(&self) -> usize {
        doc_view::lanes(self.doc())
            .into_iter()
            .filter(|lane| {
                doc_view::lane(self.doc(), *lane).is_some_and(|lane| lane.captions.is_some())
            })
            .map(|lane| doc_view::on_lane(self.doc(), lane).count())
            .sum()
    }

    /// The effect the picked caption style brings, if it brings one.
    fn picked_caption_effect(&self) -> Option<String> {
        let id = self.prefs.caption_look.as_deref()?;
        concat_host::caption_styles::find(&self.host.dirs, id)?.effect
    }

    /// Puts the picked style's effect on the captions, and takes off the one
    /// a style before it put there: a line that types itself on is the whole
    /// of what a style can do that a look cannot say, and a style with none
    /// must not leave the last one's behind. Every caption lane, since that
    /// is what a style is for; nothing at all when nothing needs changing.
    pub fn sync_caption_effects(&mut self) {
        let wanted = self.picked_caption_effect();
        self.sync_caption_effects_for(wanted);
    }

    /// [`Studio::sync_caption_effects`], for a style named rather than picked:
    /// what placing and picking know and the preferences do not yet.
    fn sync_caption_effects_for(&mut self, wanted: Option<String>) {
        let want = wanted.as_deref();
        let mut commands = Vec::new();
        for lane in doc_view::lanes(self.doc()) {
            if doc_view::lane(self.doc(), lane).is_none_or(|lane| lane.captions.is_none()) {
                continue;
            }
            for (id, item) in doc_view::on_lane(self.doc(), lane) {
                if doc_view::title(item).is_none() {
                    continue;
                }
                let worn: Vec<&str> = item
                    .effects
                    .iter()
                    .filter_map(|entry| entry.known())
                    .map(|effect| effect.package.as_str())
                    .filter(|package| CAPTION_EFFECTS.contains(package))
                    .collect();
                let settled = worn.len() == usize::from(want.is_some())
                    && want.is_none_or(|package| worn.contains(&package));
                if settled {
                    continue;
                }
                let mut effects: Vec<model::Effect> = item
                    .effects
                    .iter()
                    .filter_map(|entry| entry.known().cloned())
                    .filter(|effect| !CAPTION_EFFECTS.contains(&effect.package.as_str()))
                    .collect();
                if let Some(package) = &wanted {
                    effects.push(doc_view::new_effect(package));
                }
                commands.push(Command::UpdateClip {
                    item: id,
                    patch: concat_doc::commands::ItemPatch {
                        effects: Some(effects),
                        ..Default::default()
                    },
                });
            }
        }
        match commands.len() {
            0 => {}
            1 => {
                self.apply(commands.remove(0));
            }
            _ => {
                self.apply(Command::Batch { commands });
            }
        }
    }
}

/// The packages a caption style may put on the captions it is worn by: what
/// a style does that a look cannot say. Taken off when a style that brings
/// none is picked, so a change of style leaves nothing of the one before it.
const CAPTION_EFFECTS: &[&str] = &["concat.typewriter"];

/// The caption lanes a picked style goes to: the lane of a selected
/// caption; else every caption lane the project has.
///
/// A style is the look of the project's captions, not of the clip that
/// happens to be selected, so a pick with a video clip on screen - or with
/// nothing selected at all - still lands on the captions. Nothing selected
/// that is a caption is not a reason for a pick to do nothing.
pub(super) fn caption_style_lanes(
    doc: &model::Model,
    selection: &[String],
) -> Vec<model::LaneId> {
    let captions: Vec<model::LaneId> = doc_view::lanes(doc)
        .into_iter()
        .filter(|lane| doc_view::lane(doc, *lane).is_some_and(|lane| lane.captions.is_some()))
        .collect();
    let Some(first) = selection.first() else {
        return captions;
    };
    let lane = doc_view::parse::<ItemId>(first)
        .and_then(|item| doc_view::item(doc, item))
        .map(|clip| clip.lane);
    match lane.filter(|lane| captions.contains(lane)) {
        Some(lane) => vec![lane],
        None => captions,
    }
}

/// A caption lane's look after an edit to the clips `ids`, as `echo` has
/// them, when the edit gives it a new one.
///
/// The lane follows only an edit to every caption on it: some of them
/// restyled or moved are theirs alone. Its look is the first clip's, and
/// its place is where the captions sit when they all sit at one height;
/// with any of them apart, or riding keys, the lane keeps the place it
/// had, and applying the look moves none of them.
pub(super) fn lane_look_after(
    echo: &model::Model,
    lane: model::LaneId,
    ids: &[String],
    look: &model::CaptionLook,
) -> Option<model::CaptionLook> {
    let captions: Vec<(String, &Item)> = doc_view::on_lane(echo, lane)
        .filter(|(_, item)| doc_view::title(item).is_some())
        .map(|(id, item)| (id.to_string(), item))
        .collect();
    if captions.is_empty() || !captions.iter().all(|(id, _)| ids.contains(id)) {
        return None;
    }
    let first = doc_view::item_by(echo, ids.first()?)?;
    let style = doc_view::title(first)?;
    let height = &first.picture.offset_y;
    let together = captions.iter().all(|(_, caption)| {
        let own = &caption.picture.offset_y;
        own.keys.is_empty() && own.value == height.value
    });
    let next = model::CaptionLook::of(
        style,
        if together {
            height.value
        } else {
            look.offset_y
        },
    );
    (next != *look).then_some(next)
}
