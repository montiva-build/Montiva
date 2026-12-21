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

use concat_doc::commands::{Command, Cue};
use concat_doc::model::CaptionLook;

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

/// The scene the export proves: the added packages on the clip, and two
/// imported caption tracks, each with a style picked for it.
///
/// The captions are placed the way an SRT import places them - one command,
/// one lane, a look of its own - and a style is picked with that track
/// selected, so it lands on that lane and no other. Two lanes, because the
/// two styles prove different things: Bounce is a look, and Typewriter is a
/// look and an effect, and a picture that showed one would say nothing
/// about the other. Every cue of each must come out in its lane's style,
/// which is what a pick that only remembered itself never did: the run
/// fails, naming the count, if any cue is left in the look it was imported
/// in. It is checked before the export starts, so a slow renderer costs the
/// check nothing.
fn style_scene(studio: &mut crate::studio::Studio) {
    // Nothing selected: what a person has when they import a subtitle file
    // and pick a style for it, and what the run means to prove.
    studio.selection.clear();
    for (sort, id, label) in LAID_DOWN {
        studio.place_at_playhead(&format!("{sort}:{id}:{label}"));
    }
    let dirs = &studio.host.dirs;
    let Some(classic) = concat_host::caption_styles::find(dirs, "concat.classic") else {
        fail("the Classic caption style is not installed");
    };
    let Some(bounce) = concat_host::caption_styles::find(dirs, "concat.bounce") else {
        fail("the Bounce caption style is not installed");
    };
    let Some(typewriter) = concat_host::caption_styles::find(dirs, "concat.typewriter") else {
        fail("the Typewriter caption style is not installed");
    };
    // Two words a cue, so a line that lost its last word would show in the
    // picture rather than pass for a complete one, and one cue after the
    // other so the two lanes never cover each other on screen.
    let cue = |start: f64, words: &str| Cue {
        start: doc_view::tick(start),
        len: doc_view::len(2.0),
        words: words.to_owned(),
        times: Vec::new(),
        heard: None,
    };
    let imported = CaptionLook::of(&classic.title(0.09), 0.3);
    let caption_lanes = |studio: &crate::studio::Studio| -> Vec<_> {
        doc_view::lanes(studio.doc())
            .into_iter()
            .filter(|lane| {
                doc_view::lane(studio.doc(), *lane).is_some_and(|lane| lane.captions.is_some())
            })
            .collect()
    };
    for (start, words, style) in [
        (0.5, "first line", "concat.bounce"),
        (2.7, "second line", "concat.typewriter"),
    ] {
        let before = caption_lanes(studio);
        let _ = studio.apply(Command::PlaceCaptions {
            cues: vec![cue(start, words)],
            look: imported.clone(),
            lane: None,
        });
        let Some(lane) = caption_lanes(studio)
            .into_iter()
            .find(|lane| !before.contains(lane))
        else {
            fail("the cue the run placed is on no new caption lane");
        };
        let Some((id, _)) = doc_view::on_lane(studio.doc(), lane).next() else {
            fail("the cue the run placed is not on its lane");
        };
        // The pick lands on the lane the selection is on, as it does for a
        // person with that cue selected.
        studio.selection = vec![id.to_string()];
        studio.apply_caption_style(style);
    }
    studio.selection.clear();
    let want_bounce = bounce.title(0.09).font_weight;
    let want_typing = typewriter.title(0.09).font_weight;
    let (mut cues, mut looked, mut typed, mut wearing, mut thin) = (0, 0, 0, 0, 0);
    for lane in doc_view::lanes(studio.doc()) {
        if doc_view::lane(studio.doc(), lane).is_none_or(|lane| lane.captions.is_none()) {
            continue;
        }
        for (_, item) in doc_view::on_lane(studio.doc(), lane) {
            let Some(title) = doc_view::title(item) else {
                continue;
            };
            cues += 1;
            if title.font_weight == want_bounce {
                looked += 1;
            }
            if title.font_weight == want_typing {
                typed += 1;
            }
            if item
                .effects
                .iter()
                .filter_map(|entry| entry.known())
                .any(|effect| effect.package == "concat.typewriter")
            {
                wearing += 1;
            }
            if title.content.split_whitespace().count() < 2 {
                thin += 1;
            }
        }
    }
    if cues == 0 {
        fail("the captions the run placed are on no caption lane");
    }
    if thin > 0 {
        fail(&format!("{thin} of the {cues} cues carry fewer than two words"));
    }
    if looked != 1 || typed != 1 {
        fail(&format!(
            "the picks reached {looked} cues of Bounce and {typed} of Typewriter, of {cues}"
        ));
    }
    // One caption effect for the document, as the app keeps it: the style
    // that carries it puts it on every caption, whichever lane it sits on.
    if wearing != cues {
        fail(&format!(
            "the Typewriter effect is on {wearing} of the {cues} cues, and a style's effect reaches every caption"
        ));
    }
    log::info!(
        "smoke: a lane each for Bounce and Typewriter, the pick on every cue, and the effect the style carries on every one"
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
