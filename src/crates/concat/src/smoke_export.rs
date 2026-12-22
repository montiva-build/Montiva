// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! CI's export run: a project made of one clip and exported, by the same
//! messages the launch screen, the media bin and the Export sheet send, in
//! the window's event loop and from inside its events, the way a person's
//! taps start them. A launch-only smoke run never reached an export, and
//! 0.2.10 and 0.2.11 shipped with every export on every phone freezing the
//! window the moment it started (#747, #786).
//!
//! Each step waits for the one before to have landed - the project open,
//! the clip probed into the bin, the clip on the timeline - and the run
//! ends when the export does: status 0 with "smoke: export finished" in the
//! log, 1 with the reason. A step that does not land within
//! [`STEP_LIMIT`] ends it as well, with the step named; a window that has
//! stopped answering is what the caller's own clock and the system's
//! not-responding report are for, since a stuck event loop runs no timer.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use concat_doc::commands::Command;

use crate::doc_view;
use crate::host::Shell;
use crate::panes::Msg;
use crate::panes::export::ExportMsg;
use crate::panes::media_bin::MediaMsg;
use crate::panes::start::StartMsg;
use crate::ui::ExportPhase;

/// How long one step may take before the run fails on it. An export of a
/// short clip on an emulator in software is well under a minute, but the
/// scene the run exports now wears six shader packages at once, and the
/// software rasteriser the runner draws with takes minutes over it: the
/// limit is the export's own, so a slow renderer is never read as a step
/// that never landed.
const STEP_LIMIT: Duration = Duration::from_secs(900);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// The clip dropped on the launch screen, and its project made.
    Make,
    /// The project is open: waiting for the clip to be probed into the bin.
    Place,
    /// The clip is on the timeline: the effects, transitions and captions
    /// go on over it.
    Style,
    /// The scene is built: Export.
    Export,
    /// The export is running.
    Watch,
}

impl Step {
    fn waiting_for(self) -> &'static str {
        match self {
            Step::Make => "the project to open",
            Step::Place => "the clip to reach the bin",
            Step::Style => "the clip to reach the timeline",
            Step::Export => "the scene to be built",
            Step::Watch => "the export to end",
        }
    }
}

/// Starts the run's steps on a timer of the window's event loop; the timer
/// is held for as long as the loop runs.
pub(crate) fn drive(clip: PathBuf) -> slint::Timer {
    log::info!("smoke: exporting {}", clip.display());
    let step = Cell::new(Step::Make);
    let since = Cell::new(Instant::now());
    let began = RefCell::new(None::<Instant>);
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(250),
        move || {
            Shell::with(|shell, app| {
                // Something else of the window's has the studio this tick.
                let Ok(mut studio) = shell.studio.try_borrow_mut() else {
                    return;
                };
                let now = step.get();
                let next = match now {
                    Step::Make => {
                        studio.handle(Msg::Start(StartMsg::Dropped(vec![clip.clone()])));
                        studio.handle(Msg::Start(StartMsg::Create));
                        if studio.session.is_some() {
                            Some(Step::Place)
                        } else if !studio.start.error.is_empty() {
                            fail(&format!("making the project failed: {}", studio.start.error));
                        } else {
                            fail("the project was neither made nor refused");
                        }
                    }
                    Step::Place => {
                        let first = doc_view::bin(studio.doc()).next().map(|(id, _)| id.to_string());
                        first.map(|id| {
                            studio.media.selected.clear();
                            studio.media.selected.insert(id);
                            studio.handle(Msg::Media(MediaMsg::AddSelectedAtPlayhead));
                            Step::Style
                        })
                    }
                    Step::Style => (!doc_view::items(studio.doc()).is_empty()).then(|| {
                        style_scene(&mut studio);
                        Step::Export
                    }),
                    Step::Export => (!doc_view::items(studio.doc()).is_empty()).then(|| {
                        studio.handle(Msg::Export(ExportMsg::Open));
                        studio.handle(Msg::Export(ExportMsg::Start));
                        // Left from a run before on the same device.
                        if matches!(
                            studio.confirm,
                            Some(crate::studio::Confirm::ReplaceExport { .. })
                        ) {
                            studio.confirm = None;
                            studio.handle(Msg::Export(ExportMsg::Overwrite));
                        }
                        log::info!("smoke: export started");
                        *began.borrow_mut() = Some(Instant::now());
                        Step::Watch
                    }),
                    Step::Watch => match studio.export.phase {
                        ExportPhase::Done => {
                            let written = studio.export.written.clone();
                            let bytes = std::fs::metadata(&written).map(|meta| meta.len()).ok();
                            let secs = began.borrow().map_or(0.0, |at| at.elapsed().as_secs_f32());
                            match bytes {
                                Some(bytes) if bytes > 0 => {
                                    // The export travels beside the binary,
                                    // inside the bundle CI uploads, so the
                                    // picture can be looked at rather than
                                    // only counted: the one place a change
                                    // to how a title or an effect looks is
                                    // ever seen before it ships.
                                    if let Ok(exe) = std::env::current_exe()
                                        && let Some(folder) = exe.parent()
                                    {
                                        match std::fs::copy(
                                            &written,
                                            folder.join("montiva-smoke-export.mp4"),
                                        ) {
                                            Ok(_) => log::info!(
                                                "smoke: the export kept beside the binary, {}",
                                                folder.join("montiva-smoke-export.mp4").display()
                                            ),
                                            Err(error) => {
                                                log::warn!("smoke: the export was not kept: {error}")
                                            }
                                        }
                                    }
                                    log::info!(
                                        "smoke: export finished in {secs:.1} s · {written} · {bytes} bytes"
                                    );
                                    crate::leave(0);
                                }
                                _ if written.is_empty() => {
                                    log::info!("smoke: export finished in {secs:.1} s · {written}");
                                    crate::leave(0);
                                }
                                _ => fail(&format!(
                                    "the export said it was done, and {written} is missing or empty"
                                )),
                            }
                        }
                        ExportPhase::Failed => {
                            fail(&format!("the export failed: {}", studio.export.message))
                        }
                        ExportPhase::Idle | ExportPhase::Running => None,
                    },
                };
                match next {
                    Some(next) => {
                        step.set(next);
                        since.set(Instant::now());
                    }
                    None if since.get().elapsed() > STEP_LIMIT => fail(&format!(
                        "waited {} s for {}",
                        STEP_LIMIT.as_secs(),
                        now.waiting_for()
                    )),
                    None => {}
                }
                drop(studio);
                shell.studio.borrow().publish(&app, &shell.models);
            });
        },
    );
    timer
}

/// The effect and transition packages the run lays over the clip, each by
/// the message a card dragged out of the library sends: a package whose
/// manifest or shader the window cannot take fails the run here, in the
/// log, rather than in someone's export.
/// All six shader packages, so the export a release carries is a picture of
/// every one of them and not of two: each layer is another pass on every
/// frame, and the software renderer the CI runs on needs the longer limit
/// the smoke script gives it for this. The seventh - Bounce - is a caption
/// style, and the scene wears it on every cue below.
const LAID_DOWN: [(&str, &str, &str); 6] = [
    ("filter", "concat.black-noise", "Black Noise"),
    ("filter", "concat.rgb-split", "RGB Split"),
    ("filter", "concat.camera-shake", "Camera Shake"),
    ("filter", "concat.swing", "Swing"),
    ("filter", "concat.slow-zoom", "Slow Zoom"),
    ("transition", "concat.crossfade", "Crossfade"),
];

/// The scene the export proves: the added packages on the clip, and a real
/// SubRip file imported the way the sheet imports one.
///
/// The captions are read and placed by the same two functions "Import
/// SRT…" runs, and the styles are picked by the same call the panel's pick
/// makes - with nothing selected, a clip, one caption and the whole track,
/// every one of which must reach every cue of the file. Then the panel's
/// one action, which knows nothing of the selection, must change every
/// caption on the timeline and say how many. A pick that only remembered
/// itself would fail here, naming the count. It is checked before the
/// export starts, so a slow renderer costs the checks nothing.
fn style_scene(studio: &mut crate::studio::Studio) {
    // Nothing selected: what a person has when they import a subtitle file
    // and pick a style for it, and what the run means to prove.
    studio.selection.clear();
    for (sort, id, label) in LAID_DOWN {
        studio.place_at_playhead(&format!("{sort}:{id}:{label}"));
    }
    // What the scene needs of the styles is read before the first edit, and
    // owned: the packages are owned and so is the list, so no borrow of the
    // studio is still alive when the calls that change it run.
    let (styles, bounce, typewriter) = {
        let dirs = &studio.host.dirs;
        let Some(bounce) = concat_host::caption_styles::find(dirs, "concat.bounce") else {
            fail("the Bounce caption style is not installed");
        };
        let Some(typewriter) = concat_host::caption_styles::find(dirs, "concat.typewriter") else {
            fail("the Typewriter caption style is not installed");
        };
        (concat_host::caption_styles::all(dirs), bounce, typewriter)
    };
    // What a style sets and what a caption keeps: the face, the weight, the
    // fill, the plate and the outline. The size is the lane's own, which the
    // style scales and does not replace, so it is not asked here.
    let wears = |title: &concat_doc::model::Title, package: &concat_host::caption_styles::CaptionPackage| {
        let want = package.title(title.font_size);
        title.font_family == want.font_family
            && title.font_weight == want.font_weight
            && title.color == want.color
            && title.plate == want.plate
            && title.stroke_color == want.stroke_color
            && title.stroke_width == want.stroke_width
    };
    // A real SubRip file, read and placed by the same two functions the
    // sheet's "Import SRT…" runs, and styled by the same call the panel's
    // pick makes: three cues, each with two words. Nothing here is
    // synthetic - what the run proves is what a person does with a file.
    let path = std::env::temp_dir().join("montiva-smoke-captions.srt");
    let file = "1\n00:00:00,500 --> 00:00:02,400\nأهلاً بيك\n\n\
                2\n00:00:02,600 --> 00:00:03,600\nكلام عربي\n\n\
                3\n00:00:03,700 --> 00:00:04,600\nعلى الفيديو\n";
    if let Err(error) = std::fs::write(&path, file) {
        fail(&format!("the subtitle file was not written: {error}"));
    }
    let cues = match crate::panes::captions::read_subtitles(&path) {
        Ok(cues) => cues,
        Err(error) => fail(&format!("the subtitle file was not read: {error}")),
    };
    let read = cues.len();
    let (base, scale) = crate::panes::captions::caption_base(studio);
    let commands = crate::panes::captions::srt_commands(cues, (0.09, 0.09 * scale), base.as_ref());
    let imported = match commands.len() {
        0 => fail("the subtitle file placed no captions"),
        1 => commands.into_iter().next().expect("one"),
        _ => Command::Batch { commands },
    };
    // `apply` answers with the id it touched, or none when the edit touched
    // nothing, so what the import did is read back off the timeline below,
    // where it is counted, rather than off this call.
    studio.apply(imported);
    if read < 2 {
        fail(&format!("the subtitle file reads as {read} cues, and must read as more"));
    }
    // What the style panel's pick does, in each of the states a person can
    // be in when they click one: nothing selected, the clip selected, one
    // caption selected, the whole track selected. Every cue of the imported
    // file must come out in the style in all four.
    // The lane the import filled: the caption lane holding the most, so a
    // lane that was already there and empty is not mistaken for it.
    let caption_lane = doc_view::lanes(studio.doc())
        .into_iter()
        .filter(|lane| {
            doc_view::lane(studio.doc(), *lane).is_some_and(|lane| lane.captions.is_some())
        })
        .max_by_key(|lane| doc_view::on_lane(studio.doc(), *lane).count())
        .unwrap_or_else(|| fail("the imported captions are on no caption lane"));
    let cue_ids: Vec<String> = doc_view::on_lane(studio.doc(), caption_lane)
        .map(|(id, _)| id.to_string())
        .collect();
    if cue_ids.len() != read {
        fail(&format!(
            "the subtitle file's {read} cues became {} captions on the timeline",
            cue_ids.len()
        ));
    }
    let elsewhere = doc_view::items(studio.doc())
        .into_iter()
        .map(|(id, _)| id.to_string())
        .find(|id| !cue_ids.contains(id))
        .unwrap_or_default();
    let states: [(&str, Vec<String>); 4] = [
        ("nothing selected", Vec::new()),
        ("a clip selected", vec![elsewhere.clone()]),
        ("one caption selected", cue_ids.iter().take(1).cloned().collect()),
        ("the whole track selected", cue_ids.clone()),
    ];
    for (what, selection) in states {
        studio.selection = selection;
        studio.apply_caption_style("concat.bounce");
        let styled = doc_view::on_lane(studio.doc(), caption_lane)
            .filter(|(_, item)| doc_view::title(item).is_some_and(|title| wears(title, &bounce)))
            .count();
        if styled != cue_ids.len() {
            fail(&format!(
                "the picked style reached {styled} of the {} cues with {what}",
                cue_ids.len()
            ));
        }
    }
    studio.selection.clear();
    // And the one that carries an effect: picked with nothing selected, it
    // must reach every cue of the file too.
    studio.apply_caption_style("concat.typewriter");
    let typed = doc_view::on_lane(studio.doc(), caption_lane)
        .filter(|(_, item)| doc_view::title(item).is_some_and(|title| wears(title, &typewriter)))
        .count();
    if typed != cue_ids.len() {
        fail(&format!(
            "the Typewriter pick reached {typed} of the {} cues of the subtitle file",
            cue_ids.len()
        ));
    }
    // And the one action the panel offers, which knows nothing of the
    // selection: it puts the style on every cue and says how many.
    studio.selection.clear();
    let everywhere = studio.apply_caption_style_everywhere("concat.bounce");
    let all: usize = doc_view::lanes(studio.doc())
        .into_iter()
        .filter(|lane| {
            doc_view::lane(studio.doc(), *lane).is_some_and(|lane| lane.captions.is_some())
        })
        .map(|lane| doc_view::on_lane(studio.doc(), lane).count())
        .sum();
    if everywhere != all || all == 0 {
        fail(&format!(
            "the one action changed {everywhere} captions of the {all} on the timeline"
        ));
    }
    log::info!(
        "smoke: the subtitle file's {read} cues took the style with nothing selected, a clip, one cue and the whole track, and the one action changed {everywhere}"
    );
    // One size for every caption of the project, which is what a person
    // does after importing a subtitle file: drag the size once and expect
    // every cue to take it. A caption's size is its lane's, so one change
    // reaches every cue of it, and no cue keeps the old one.
    let sizes = |studio: &crate::studio::Studio| -> Vec<f64> {
        doc_view::items(studio.doc())
            .into_iter()
            .filter_map(|(_, item)| doc_view::title(item).map(|title| title.font_size))
            .collect()
    };
    let before = sizes(studio);
    let wanted = if (before.first().copied().unwrap_or(0.09) - 0.16).abs() < 1e-6 {
        0.11
    } else {
        0.16
    };
    let resized = studio.set_caption_size_everywhere(wanted);
    studio.flush_commit();
    if resized != before.len() || before.is_empty() {
        fail(&format!(
            "one size for every caption reached {resized} of the {} on the timeline",
            before.len()
        ));
    }
    let kept = sizes(studio)
        .into_iter()
        .filter(|size| (*size - wanted).abs() > 1e-6)
        .count();
    if kept > 0 {
        fail(&format!(
            "{kept} of the {} captions kept the old size after one size was set for all of them",
            before.len()
        ));
    }
    // The lane's own look carries it, so a caption placed on it later takes
    // the new size rather than the one it was imported with.
    let carried = doc_view::lane(studio.doc(), caption_lane)
        .and_then(|lane| lane.captions.as_ref())
        .map(|look| look.title.font_size)
        .unwrap_or(0.0);
    if (carried - wanted).abs() > 1e-6 {
        fail(&format!(
            "the lane kept {carried} for the captions placed on it later, not {wanted}"
        ));
    }
    // And the same size from one cue selected, the way the Text tab's slider
    // reaches it: the whole line, every cue on its lane, in one step.
    let one = wanted + 0.02;
    studio.selection = cue_ids.iter().take(1).cloned().collect();
    studio.clip_set(crate::ui::ClipField::FontSize, one as f32);
    studio.flush_commit();
    let kept = sizes(studio)
        .into_iter()
        .filter(|size| (*size - one).abs() > 1e-6)
        .count();
    if kept > 0 {
        fail(&format!(
            "{kept} captions did not take the size set from one selected cue"
        ));
    }
    studio.selection.clear();
    log::info!(
        "smoke: one size resized {resized} captions and the lane kept it, and a size set from one selected cue reached every cue of its line"
    );

    // Every cue wears the style the one action put there, and the styles
    // are different enough to tell apart: a panel where two of them differ
    // by nothing a person can see is a panel where picking one looks like
    // nothing happened, which is what sent this run here.
    let mut off = 0;
    for lane in doc_view::lanes(studio.doc()) {
        if doc_view::lane(studio.doc(), lane).is_none_or(|lane| lane.captions.is_none()) {
            continue;
        }
        for (_, item) in doc_view::on_lane(studio.doc(), lane) {
            let Some(title) = doc_view::title(item) else {
                continue;
            };
            if !wears(title, &bounce) {
                off += 1;
            }
        }
    }
    if off > 0 {
        fail(&format!(
            "{off} of the {all} captions are not in the style the one action put there"
        ));
    }
    // The faces this build carries that read Arabic, which is the language
    // the captions are in: a style set in a face without it is no style for
    // the person who asked for these.
    const ARABIC: [&str; 6] = [
        "Cairo",
        "Rubik",
        "Amiri",
        "Noto Kufi Arabic",
        "Lalezar",
        "Alexandria",
    ];
    for style in &styles {
        let family = style.title(0.09).font_family;
        if !ARABIC.contains(&family.as_str()) {
            fail(&format!(
                "the caption style {} is set in {family}, which this build does not carry for Arabic",
                style.id
            ));
        }
    }
    for (index, a) in styles.iter().enumerate() {
        for b in styles.iter().skip(index + 1) {
            let (x, y) = (a.title(0.09), b.title(0.09));
            let alike = x.font_family == y.font_family
                && x.font_weight == y.font_weight
                && (x.font_size - y.font_size).abs() < 1e-6
                && x.color == y.color
                && x.plate == y.plate
                && x.stroke_color == y.stroke_color
                && x.stroke_width == y.stroke_width
                && x.align == y.align;
            if alike {
                fail(&format!(
                    "the caption styles {} and {} look the same",
                    a.id, b.id
                ));
            }
        }
    }
    log::info!(
        "smoke: the subtitle file's {read} cues took the style with nothing selected, a clip, one cue and the whole track; the one action changed {everywhere} of {all}; and the {} styles are each their own",
        styles.len()
    );
    // The picture the release carries: two lines of Arabic, each in a style
    // of its own on a lane of its own, one after the other so neither covers
    // the other. What a person opening the export sees is that two styles
    // are two styles, which is what this run was sent here to show.
    let picture = [
        ("1\n00:00:00,500 --> 00:00:02,100\nأهلاً بيك\n", "concat.flash"),
        ("1\n00:00:02,700 --> 00:00:04,300\nعلى الفيديو\n", "concat.box"),
    ];
    // The checked file's cues come off first: the picture is the two below,
    // and a caption lane left empty is the lane the first of them lands on.
    let checked: Vec<concat_doc::model::ItemId> = cue_ids
        .iter()
        .filter_map(|id| doc_view::parse::<concat_doc::model::ItemId>(id))
        .collect();
    studio.apply(Command::RemoveClips {
        items: checked,
        ripple: false,
    });
    let mut picture_lanes: Vec<concat_doc::model::LaneId> = Vec::new();
    for (index, (words, style)) in picture.iter().enumerate() {
        let path = std::env::temp_dir().join(format!("montiva-smoke-picture-{index}.srt"));
        if let Err(error) = std::fs::write(&path, words) {
            fail(&format!("the picture's subtitle file was not written: {error}"));
        }
        let cues = match crate::panes::captions::read_subtitles(&path) {
            Ok(cues) => cues,
            Err(error) => fail(&format!("the picture's subtitle file was not read: {error}")),
        };
        let commands =
            crate::panes::captions::srt_commands(cues, (0.09, 0.09 * scale), base.as_ref());
        if commands.is_empty() {
            fail("the picture's subtitle file placed no captions");
        }
        studio.apply(Command::Batch { commands });
        let said = words.lines().nth(2).unwrap_or_default().trim().to_owned();
        let lane = doc_view::lanes(studio.doc())
            .into_iter()
            .find(|lane| {
                doc_view::lane(studio.doc(), *lane).is_some_and(|lane| lane.captions.is_some())
                    && doc_view::on_lane(studio.doc(), *lane).any(|(_, item)| {
                        doc_view::title(item).is_some_and(|title| title.content.contains(&said))
                    })
            })
            .unwrap_or_else(|| fail(&format!("the picture's cue {said} is on no caption lane")));
        if picture_lanes.contains(&lane) {
            fail(&format!(
                "the picture's cue {said} landed on a lane another of the picture's cues is on"
            ));
        }
        picture_lanes.push(lane);
        let Some((id, _)) = doc_view::on_lane(studio.doc(), lane).next() else {
            fail("the picture's cue is not on its lane");
        };
        studio.selection = vec![id.to_string()];
        studio.apply_caption_style(style);
        studio.selection.clear();
    }
    log::info!(
        "smoke: the export shows two Arabic lines in two styles, {} on one lane and {} on another",
        picture[0].1,
        picture[1].1
    );
}

/// Ends the run as failed, with the reason in the log and on stderr: the
/// caller reads both, and a log line written just before the process goes
/// can still be in the writer's hands when it does.
fn fail(why: &str) -> ! {
    log::error!("smoke: the export run failed: {why}");
    eprintln!("smoke: the export run failed: {why}");
    log::Log::flush(log::logger());
    crate::leave(1)
}
