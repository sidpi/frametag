use std::time::Duration;

use futures::StreamExt;
use glassloom::gpui::{
    Animation, AnimationExt, AnyElement, Context, Div, Entity, FontWeight, Render, Task, Window,
    div, ease_out_quint, prelude::*, px, rgb,
};
use glassloom::{
    GlassButton, GlassButtonSize, GlassButtonStyle, GlassFileImporter, GlassImage, GlassImageData,
    GlassProgressView, GlassSurface, GlassTextField,
};

use crate::rune_host;
use crate::updater::{self, ReleaseUpdate};
use crate::video::{self, MediaInfo};

const INK: u32 = 0x06090D;
const TEXT: u32 = 0xE9EFF6;
const MUTED: u32 = 0x8B98A8;
const GOOD: u32 = 0x5EE6B8;
const ACCENT: u32 = 0xFFB25E;
const BAD: u32 = 0xFF7B6E;
const LINE: u32 = 0x1C252F;
const LOGO_PNG: &[u8] = include_bytes!("../assets/frametag.png");

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Probing,
    Ready,
    Saving,
    Installing,
    Updating,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Good,
    Bad,
}

struct Notice {
    text: String,
    tone: Tone,
}

struct ProgressState {
    label: String,
    fraction: Option<f64>,
}

pub struct TitleChanger {
    path_input: Entity<GlassTextField>,
    title_input: Entity<GlassTextField>,
    artist_input: Entity<GlassTextField>,
    album_input: Entity<GlassTextField>,
    comment_input: Entity<GlassTextField>,
    genre_input: Entity<GlassTextField>,
    date_input: Entity<GlassTextField>,
    info: Option<MediaInfo>,
    phase: Phase,
    notice: Option<Notice>,
    progress: Option<ProgressState>,
    notice_seq: u64,
    reveal_seq: u64,
    generation: u64,
    ffmpeg_ready: bool,
    available_update: Option<ReleaseUpdate>,
    logo: Option<GlassImage>,
    task: Option<Task<()>>,
    update_task: Option<Task<()>>,
}

impl TitleChanger {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let logo = GlassImageData::from_encoded(LOGO_PNG, 1.0)
            .ok()
            .map(|data| data.into_image(cx).scaled_to_fit());

        let update_work = cx
            .background_executor()
            .spawn(async move { updater::check_latest() });
        let update_task = cx.spawn(async move |weak, cx| {
            if let Ok(Some(update)) = update_work.await {
                let _ = weak.update(cx, |this, cx| {
                    this.available_update = Some(update);
                    cx.notify();
                });
            }
        });

        Self {
            path_input: cx.new(|cx| GlassTextField::new("Path to a video file", window, cx)),
            title_input: cx.new(|cx| GlassTextField::new("Title", window, cx)),
            artist_input: cx.new(|cx| GlassTextField::new("Artist", window, cx)),
            album_input: cx.new(|cx| GlassTextField::new("Album", window, cx)),
            comment_input: cx.new(|cx| GlassTextField::new("Comment", window, cx)),
            genre_input: cx.new(|cx| GlassTextField::new("Genre", window, cx)),
            date_input: cx.new(|cx| GlassTextField::new("Year", window, cx)),
            info: None,
            phase: Phase::Idle,
            notice: None,
            progress: None,
            notice_seq: 0,
            reveal_seq: 0,
            generation: 0,
            ffmpeg_ready: video::ffmpeg_ready(),
            available_update: None,
            logo,
            task: None,
            update_task: Some(update_task),
        }
    }

    fn set_notice(&mut self, text: impl Into<String>, tone: Tone) {
        self.notice = Some(Notice {
            text: text.into(),
            tone,
        });
        self.notice_seq = self.notice_seq.wrapping_add(1);
    }

    fn begin_progress(&mut self, label: &str) {
        self.notice = None;
        self.progress = Some(ProgressState {
            label: label.to_string(),
            fraction: None,
        });
    }

    fn set_progress_fraction(&mut self, fraction: f64) {
        if let Some(progress) = self.progress.as_mut() {
            progress.fraction = Some(fraction.clamp(0.0, 1.0));
        }
    }

    fn apply_info(&mut self, info: MediaInfo, cx: &mut Context<Self>) {
        self.title_input
            .update(cx, |field, cx| field.set_text(&info.title, cx));
        self.artist_input
            .update(cx, |field, cx| field.set_text(&info.artist, cx));
        self.album_input
            .update(cx, |field, cx| field.set_text(&info.album, cx));
        self.comment_input
            .update(cx, |field, cx| field.set_text(&info.comment, cx));
        self.genre_input
            .update(cx, |field, cx| field.set_text(&info.genre, cx));
        self.date_input
            .update(cx, |field, cx| field.set_text(&info.date, cx));
        self.info = Some(info);
        self.reveal_seq = self.reveal_seq.wrapping_add(1);
    }

    fn start_probe(&mut self, cx: &mut Context<Self>) {
        let path = self.path_input.read(cx).text().trim().to_string();
        if path.is_empty() {
            self.set_notice("Enter a video file path first.", Tone::Bad);
            cx.notify();
            return;
        }

        let generation = self.generation.wrapping_add(1);
        self.generation = generation;
        self.phase = Phase::Probing;
        self.begin_progress("Reading metadata");

        let work = cx
            .background_executor()
            .spawn(async move { video::probe(std::path::Path::new(&path)) });

        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.phase = Phase::Ready;
                this.progress = None;
                match result {
                    Ok(info) => {
                        this.apply_info(info, cx);
                        this.set_notice("Metadata loaded.", Tone::Good);
                    }
                    Err(message) => {
                        this.info = None;
                        this.ffmpeg_ready = video::ffmpeg_ready();
                        this.set_notice(message, Tone::Bad);
                    }
                }
                cx.notify();
            });
        }));

        cx.notify();
    }

    fn start_pick_file(&mut self, cx: &mut Context<Self>) {
        let task = GlassFileImporter::new(Vec::<String>::new()).prompt(cx);

        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.first() {
                        let text = path.display().to_string();
                        this.path_input
                            .update(cx, |field, cx| field.set_text(&text, cx));
                        this.start_probe(cx);
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    this.set_notice(
                        format!("Could not open the file picker: {error}"),
                        Tone::Bad,
                    );
                    cx.notify();
                }
            });
        }));

        cx.notify();
    }

    fn start_save(&mut self, cx: &mut Context<Self>) {
        if self.info.is_none() {
            return;
        }

        let path = self.path_input.read(cx).text().trim().to_string();
        let tags = vec![
            (
                "title".to_string(),
                self.title_input.read(cx).text().to_string(),
            ),
            (
                "artist".to_string(),
                self.artist_input.read(cx).text().to_string(),
            ),
            (
                "album".to_string(),
                self.album_input.read(cx).text().to_string(),
            ),
            (
                "comment".to_string(),
                self.comment_input.read(cx).text().to_string(),
            ),
            (
                "genre".to_string(),
                self.genre_input.read(cx).text().to_string(),
            ),
            (
                "date".to_string(),
                self.date_input.read(cx).text().to_string(),
            ),
        ];

        let generation = self.generation.wrapping_add(1);
        self.generation = generation;
        self.phase = Phase::Saving;
        self.begin_progress("Writing tags");

        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<f64>();

        let work = cx.background_executor().spawn(async move {
            rune_host::run(
                rune_host::APPLY_SCRIPT,
                &path,
                &tags,
                move |fraction| {
                    let _ = sender.unbounded_send(fraction);
                },
            )
        });

        self.task = Some(cx.spawn(async move |weak, cx| {
            while let Some(fraction) = receiver.next().await {
                let _ = weak.update(cx, |this, cx| {
                    if this.generation != generation {
                        return;
                    }
                    this.set_progress_fraction(fraction);
                    cx.notify();
                });
            }

            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.phase = Phase::Ready;
                this.progress = None;
                match result {
                    Ok(()) => this.set_notice("Saved. The tags are now written into the file.", Tone::Good),
                    Err(message) => this.set_notice(message, Tone::Bad),
                }
                cx.notify();
            });
        }));

        cx.notify();
    }

    fn start_install(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation.wrapping_add(1);
        self.generation = generation;
        self.phase = Phase::Installing;
        self.begin_progress("Downloading FFmpeg");
        self.set_progress_fraction(0.0);

        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<f64>();

        let work = cx.background_executor().spawn(async move {
            video::install_ffmpeg_with_progress(move |fraction| {
                let _ = sender.unbounded_send(fraction);
            })
        });

        self.task = Some(cx.spawn(async move |weak, cx| {
            while let Some(fraction) = receiver.next().await {
                let _ = weak.update(cx, |this, cx| {
                    if this.generation != generation {
                        return;
                    }
                    this.set_progress_fraction(fraction);
                    cx.notify();
                });
            }

            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.phase = Phase::Ready;
                this.progress = None;
                this.ffmpeg_ready = video::ffmpeg_ready();
                match result {
                    Ok(()) if this.ffmpeg_ready => {
                        this.set_notice("FFmpeg is ready.", Tone::Good);
                    }
                    Ok(()) => {
                        this.set_notice("FFmpeg was installed but could not be found. Restart the app.", Tone::Bad);
                    }
                    Err(message) => this.set_notice(message, Tone::Bad),
                }
                cx.notify();
            });
        }));

        cx.notify();
    }

    fn start_check_update(&mut self, cx: &mut Context<Self>) {
        let work = cx
            .background_executor()
            .spawn(async move { updater::check_latest() });

        self.update_task = Some(cx.spawn(async move |weak, cx| {
            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                match result {
                    Ok(Some(update)) => {
                        let tag = update.tag.clone();
                        this.available_update = Some(update);
                        this.set_notice(format!("Update available: {tag}"), Tone::Good);
                    }
                    Ok(None) => {
                        this.available_update = None;
                        this.set_notice("Up to date", Tone::Good);
                    }
                    Err(message) => this.set_notice(message, Tone::Bad),
                }
                cx.notify();
            });
        }));

        cx.notify();
    }

    fn start_update(&mut self, cx: &mut Context<Self>) {
        let Some(update) = self.available_update.clone() else {
            return;
        };

        let generation = self.generation.wrapping_add(1);
        self.generation = generation;
        self.phase = Phase::Updating;
        self.begin_progress(&format!("Updating to {}", update.tag));
        self.set_progress_fraction(0.0);

        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<f64>();

        let work = cx.background_executor().spawn(async move {
            updater::apply_update_with_progress(&update, move |fraction| {
                let _ = sender.unbounded_send(fraction);
            })
        });

        self.task = Some(cx.spawn(async move |weak, cx| {
            while let Some(fraction) = receiver.next().await {
                let _ = weak.update(cx, |this, cx| {
                    if this.generation != generation {
                        return;
                    }
                    this.set_progress_fraction(fraction);
                    cx.notify();
                });
            }

            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(()) => cx.quit(),
                    Err(message) => {
                        this.phase = Phase::Ready;
                        this.progress = None;
                        this.set_notice(message, Tone::Bad);
                        cx.notify();
                    }
                }
            });
        }));

        cx.notify();
    }

    fn facts(&self) -> AnyElement {
        let Some(info) = &self.info else {
            return div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .text_size(px(13.))
                .text_color(rgb(MUTED))
                .child("Load a file to see its format, duration and streams.")
                .into_any_element();
        };

        let mut rows: Vec<Div> = Vec::new();
        rows.push(spec_row("Format", info.container.clone()));
        rows.push(spec_row("Duration", video::format_duration(info.duration)));
        rows.push(spec_row("Size", video::format_size(info.size_bytes)));
        rows.push(spec_row("Bitrate", video::format_bitrate(info.bitrate)));

        if !info.video_codec.is_empty() {
            rows.push(spec_row(
                "Video",
                format!("{} · {}×{}", info.video_codec, info.width, info.height),
            ));
        }
        if !info.audio_codec.is_empty() {
            rows.push(spec_row("Audio", info.audio_codec.clone()));
        }

        let streams: Vec<Div> = info
            .streams
            .iter()
            .map(|stream| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(TEXT))
                            .child(format!("{} · {}", stream.kind, stream.codec)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child(stream.detail.clone()),
                    )
            })
            .collect();

        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().h(px(1.)).w_full().bg(rgb(LINE)))
            .child(div().flex().flex_col().gap(px(8.)).children(rows))
            .when(!streams.is_empty(), |element| {
                element
                    .child(div().h(px(1.)).w_full().bg(rgb(LINE)))
                    .child(div().flex().flex_col().gap(px(6.)).children(streams))
            });

        appear(("facts", self.reveal_seq), body)
    }

    fn metadata_body(&self) -> AnyElement {
        if self.info.is_none() {
            return div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .py(px(18.))
                .child(div().text_size(px(15.)).text_color(rgb(TEXT)).child("No file loaded"))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(MUTED))
                        .child("Enter the path to a video on the left, then choose Read metadata."),
                )
                .into_any_element();
        }

        let form = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(div().flex_1().child(tag_field("Title", self.title_input.clone())))
                    .child(div().flex_1().child(tag_field("Artist", self.artist_input.clone()))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(div().flex_1().child(tag_field("Album", self.album_input.clone())))
                    .child(div().w(px(180.)).child(tag_field("Genre", self.genre_input.clone()))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .child(tag_field("Comment", self.comment_input.clone())),
                    )
                    .child(div().w(px(180.)).child(tag_field("Year", self.date_input.clone()))),
            );

        appear(("metadata", self.reveal_seq), form)
    }

    fn notice_view(&self) -> AnyElement {
        match &self.notice {
            Some(notice) => {
                let color = match notice.tone {
                    Tone::Good => GOOD,
                    Tone::Bad => BAD,
                };
                appear(
                    ("notice", self.notice_seq),
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(color))
                        .child(notice.text.clone()),
                )
            }
            None => div().into_any_element(),
        }
    }
}

impl Render for TitleChanger {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.weak_entity();
        let read_entity = entity.clone();
        let save_entity = entity.clone();
        let install_entity = entity.clone();
        let choose_entity = entity.clone();
        let check_entity = entity.clone();
        let update_entity = entity.clone();

        let busy = matches!(
            self.phase,
            Phase::Probing | Phase::Saving | Phase::Installing | Phase::Updating
        );
        let can_save = !busy && self.info.is_some();

        let choose_button = GlassButton::new("choose-file", "Choose file…", move |_, cx| {
            let _ = choose_entity.update(cx, |this, cx| this.start_pick_file(cx));
        });

        let read_button = GlassButton::new("read-metadata", "Read metadata", move |_, cx| {
            let _ = read_entity.update(cx, |this, cx| this.start_probe(cx));
        })
        .disabled(busy);

        let save_button = GlassButton::new("save-changes", "Save changes", move |_, cx| {
            let _ = save_entity.update(cx, |this, cx| this.start_save(cx));
        })
        .prominent(true)
        .disabled(!can_save);

        let install_button = GlassButton::new("install-ffmpeg", "Get FFmpeg", move |_, cx| {
            let _ = install_entity.update(cx, |this, cx| this.start_install(cx));
        })
        .disabled(busy);

        let version_button = GlassButton::new("version-check", updater::CURRENT_TAG, move |_, cx| {
            let _ = check_entity.update(cx, |this, cx| this.start_check_update(cx));
        })
        .style(GlassButtonStyle::Bordered)
        .control_size(GlassButtonSize::Regular)
        .disabled(busy);

        let update_button = self.available_update.as_ref().map(|update| {
            GlassButton::new("apply-update", format!("Update {}", update.tag), move |_, cx| {
                let _ = update_entity.update(cx, |this, cx| this.start_update(cx));
            })
            .prominent(true)
            .disabled(busy)
        });

        let facts = self.facts();
        let metadata_body = self.metadata_body();
        let notice = self.notice_view();

        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(INK))
            .child(backdrop())
            .child(
                div()
                    .id("app-scroll")
                    .relative()
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .p(px(28.))
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .child(header(
                                self.logo.as_ref(),
                                self.ffmpeg_ready,
                                install_button,
                                version_button,
                                update_button,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(18.))
                                    .child(
                                        div()
                                            .relative()
                                            .w(px(384.))
                                            .min_h(px(430.))
                                            .flex_none()
                                            .child(GlassSurface::at_strength(0.42, px(24.)))
                                            .child(
                                                div()
                                                    .relative()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(14.))
                                                    .p(px(22.))
                                                    .child(section_title("File"))
                                                    .child(self.path_input.clone())
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(10.))
                                                            .child(choose_button)
                                                            .child(read_button),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.))
                                                            .text_color(rgb(MUTED))
                                                            .child("Paste a path or choose a file. Any format FFmpeg reads."),
                                                    )
                                                    .child(facts),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .min_h(px(430.))
                                            .child(GlassSurface::at_strength(0.32, px(24.)))
                                            .child(
                                                div()
                                                    .relative()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(16.))
                                                    .p(px(22.))
                                                    .child(section_title("Metadata"))
                                                    .child(metadata_body)
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(12.))
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .child(save_button)
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(12.))
                                                                            .text_color(rgb(MUTED))
                                                                            .child("Edits run through a Rune script"),
                                                                    ),
                                                            )
                                                            .child(progress_view(
                                                                self.progress.as_ref(),
                                                                self.generation,
                                                            )),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(footer(notice)),
                    ),
            )
    }
}

fn backdrop() -> Div {
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left(px(-180.))
                .top(px(-240.))
                .w(px(720.))
                .h(px(720.))
                .rounded_full()
                .bg(rgb(0x0C3742))
                .opacity(0.46),
        )
        .child(
            div()
                .absolute()
                .right(px(-200.))
                .bottom(px(-280.))
                .w(px(680.))
                .h(px(680.))
                .rounded_full()
                .bg(rgb(0x3B2410))
                .opacity(0.4),
        )
        .child(
            div()
                .absolute()
                .right(px(220.))
                .top(px(-160.))
                .w(px(420.))
                .h(px(420.))
                .rounded_full()
                .bg(rgb(0x12303A))
                .opacity(0.35),
        )
}

fn header(
    logo: Option<&GlassImage>,
    ffmpeg_ready: bool,
    install_button: GlassButton,
    version_button: GlassButton,
    update_button: Option<GlassButton>,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .when_some(logo.cloned(), |element, image| {
                    element.child(div().size(px(44.)).flex_none().child(image))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(22.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT))
                                .child("FrameTag"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(MUTED))
                                .child("Read and edit the metadata of any video file, driven by Rune scripts"),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(version_button)
                .when(ffmpeg_ready, |element| {
                    element.child(
                        div()
                            .px(px(12.))
                            .py(px(6.))
                            .rounded_full()
                            .bg(rgb(0x10251F))
                            .text_size(px(12.))
                            .text_color(rgb(GOOD))
                            .child("FFmpeg ready"),
                    )
                })
                .when(!ffmpeg_ready, |element| {
                    element
                        .child(
                            div()
                                .px(px(12.))
                                .py(px(6.))
                                .rounded_full()
                                .bg(rgb(0x2A1B12))
                                .text_size(px(12.))
                                .text_color(rgb(ACCENT))
                                .child("FFmpeg missing"),
                        )
                        .child(install_button)
                })
                .when_some(update_button, |element, button| element.child(button)),
        )
}

fn footer(notice: AnyElement) -> Div {
    div().flex().items_center().child(notice)
}

fn progress_view(progress: Option<&ProgressState>, generation: u64) -> AnyElement {
    let Some(progress) = progress else {
        return div().into_any_element();
    };

    let text = match progress.fraction {
        Some(fraction) => format!("{} · {:.0}%", progress.label, fraction * 100.0),
        None => progress.label.clone(),
    };

    let control = match progress.fraction {
        Some(fraction) => {
            GlassProgressView::new(("progress", generation), progress.label.clone(), fraction)
                .tint(rgb(ACCENT))
        }
        None => GlassProgressView::indeterminate(("progress", generation), progress.label.clone())
            .tint(rgb(ACCENT)),
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_size(px(12.)).text_color(rgb(TEXT)).child(text))
        .child(control)
        .into_any_element()
}

fn section_title(text: &'static str) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(TEXT))
        .child(text)
}

fn spec_row(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(label))
        .child(div().text_size(px(13.)).text_color(rgb(TEXT)).child(value))
}

fn tag_field(label: &'static str, input: Entity<GlassTextField>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(MUTED))
                .child(label),
        )
        .child(input)
}

fn appear<E: IntoElement + 'static>(id: (&'static str, u64), child: E) -> AnyElement {
    div()
        .child(child)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(420)).with_easing(ease_out_quint()),
            |element, delta| element.opacity(delta).mt(px(8.0 * (1.0 - delta))),
        )
        .into_any_element()
}
