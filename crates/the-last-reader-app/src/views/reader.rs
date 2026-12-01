//! The reading surface: paper, prose, contents drawer and type controls.

use rune::tok::TextStyle;
use rune::{
    Color, Cx, El, ScrollPos, ScrollSpec, Span, SurfaceFit, TextHighlight, col, el, row, text,
    text_input,
};

use the_last_reader_core::epub::{Block, TextKind};
use the_last_reader_core::model::{HighlightColor, ReaderTheme};

use crate::components::{self, Kind};
use crate::state::State;
use crate::theme::{self, Palette, Paper, READING_FAMILY, TITLEBAR_INSET, radius};

const COLUMN: f32 = 660.0;
const TOP_BAR: f32 = 58.0;

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let Some(reader) = &state.reader else {
        return el();
    };
    let prefs = state.prefs();
    let paper = theme::paper(prefs.theme);
    let ui = theme::palette(matches!(prefs.theme, ReaderTheme::Dark));
    let percent = state.reader_percent();

    let brightness = state.brightness();
    let inset = match cx.is_full_screen() {
        true => 0.0,
        false => TITLEBAR_INSET,
    };
    let top = row()
        .w_full()
        .h(TOP_BAR + inset)
        .pt(inset)
        .px(20.0)
        .gap(12.0)
        .center_y()
        .fill(paper.chrome)
        .border_sides([0.0, 0.0, 1.0, 0.0], paper.rule)
        .child(components::icon_button(
            "reader-back",
            components::I_BACK,
            "Back to library",
            17.0,
            &ui,
            |state: &mut State| state.close_reader(),
        ))
        .child(
            col()
                .gap(0.0)
                .min_w(0.0)
                .child(
                    text(reader.title.clone())
                        .font(theme::UI_MEDIUM)
                        .color(paper.text)
                        .max_lines(1)
                        .max_w(360.0)
                        .truncate(),
                )
                .child(
                    text(reader.chapter_title().to_string())
                        .font(theme::UI_SMALL)
                        .color(paper.muted)
                        .max_lines(1),
                ),
        )
        .child(el().grow(1.0))
        .child(components::icon_button(
            "reader-prev-top",
            components::I_LEFT,
            "Previous chapter",
            16.0,
            &ui,
            |state: &mut State| state.reader_prev(),
        ))
        .child(components::icon_button(
            "reader-next-top",
            components::I_RIGHT,
            "Next chapter",
            16.0,
            &ui,
            |state: &mut State| state.reader_next(),
        ))
        .child(components::icon_button(
            "reader-notes",
            components::I_NOTES,
            "Notes",
            17.0,
            &ui,
            |state: &mut State| state.toggle_notes(),
        ))
        .child(components::icon_button(
            "reader-toc",
            components::I_LIST,
            "Contents",
            17.0,
            &ui,
            |state: &mut State| {
                if let Some(reader) = &mut state.reader {
                    reader.toc_open = !reader.toc_open;
                    reader.notes_open = false;
                    reader.prefs_open = false;
                }
            },
        ))
        .child(aa_button(reader.prefs_open, &paper));

    let scroll = reader.scroll.clone();
    let mut column = col()
        .w_full()
        .max_w(COLUMN)
        .px(24.0)
        .pt(48.0)
        .pb(120.0)
        .gap(0.0)
        .selection_group(true)
        .on_selection_change(|state: &mut State, change, _| state.selection_changed(change));
    for (index, block) in reader.blocks.iter().enumerate() {
        column = column.child(block_el(
            index,
            block,
            state,
            &paper,
            prefs.font_size,
            prefs.line_height,
            marks_for(state, index, prefs.theme),
        ));
    }

    let body = col()
        .key("reader-scroll")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |pos: ScrollPos| {
            scroll.set([pos.offset[1], pos.max[1]]);
        })
        .child(col().w_full().items_center().child(column));

    let footer = col()
        .w_full()
        .fill(paper.chrome)
        .border_sides([1.0, 0.0, 0.0, 0.0], paper.rule)
        .child(
            el().w_full()
                .h(3.0)
                .fill(paper.rule)
                .child(el().w_frac(percent / 100.0).h(3.0).fill(paper.accent)),
        )
        .child(
            row()
                .w_full()
                .h(50.0)
                .px(24.0)
                .gap(12.0)
                .center_y()
                .child(
                    text(format!("{}%", percent.round() as u32))
                        .font(theme::UI_SMALL)
                        .color(paper.muted)
                        .w(44.0),
                )
                .child(
                    text(format!("Light {:.0}%", brightness))
                        .font(theme::UI_SMALL)
                        .color(paper.muted),
                )
                .child(
                    text(reader.chapter_title().to_string())
                        .font(theme::UI_SMALL)
                        .color(paper.muted)
                        .max_lines(1)
                        .grow(1.0),
                )
                .child(
                    text(format!("{} / {}", reader.index + 1, reader.chapters.len()))
                        .font(theme::UI_SMALL)
                        .color(paper.muted),
                )
                .child(components::icon_button(
                    "reader-prev",
                    components::I_LEFT,
                    "Previous chapter",
                    15.0,
                    &ui,
                    |state: &mut State| state.reader_prev(),
                ))
                .child(components::icon_button(
                    "reader-next",
                    components::I_RIGHT,
                    "Next chapter",
                    15.0,
                    &ui,
                    |state: &mut State| state.reader_next(),
                )),
        );

    let mut middle = row().w_full().grow(1.0).min_h(0.0);
    if reader.toc_open {
        middle = middle.child(toc_panel(state, &paper, &ui));
    }
    middle = middle.child(body);
    if reader.notes_open {
        middle = middle.child(notes_panel(state, &paper, &ui));
    }

    let mut root = col()
        .w_full()
        .h_full()
        .fill(paper.bg)
        .child(top)
        .child(middle)
        .child(footer);

    if reader.prefs_open {
        root = root.child(prefs_panel(state, &paper, &ui, inset));
    }

    if state.selection.is_some() {
        let rects = cx.selection_rects();
        if let Some(toolbar) = selection_toolbar(state, &paper, &ui, &rects, inset) {
            root = root.child(toolbar);
        }
    }

    if let Some(editor) = note_editor(state, &paper, &ui) {
        root = root.child(editor);
    }

    if state.dictionary_open {
        root = root.child(dictionary_panel(state, &paper, &ui));
    }

    // App-level brightness, since desktop platforms do not expose a per-window screen level.
    let dim = (100.0 - brightness) / 100.0 * the_last_reader_core::model::BRIGHTNESS_DIM;
    if dim > 0.001 {
        root = root.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::BLACK.alpha(dim))
                .inert(),
        );
    }

    root
}

fn aa_button(open: bool, paper: &Paper) -> El {
    el().key("reader-aa")
        .size(32.0, 32.0)
        .radius(radius::SM)
        .center()
        .fill(match open {
            true => paper.rule,
            false => Color::TRANSPARENT,
        })
        .hover_fill(paper.rule)
        .cursor(rune::Cursor::Pointer)
        .role("button")
        .focusable(true)
        .label("Text settings")
        .child(text("Aa").font(theme::serif(15.0)).color(paper.text))
        .on_press(|state: &mut State| {
            if let Some(reader) = &mut state.reader {
                reader.prefs_open = !reader.prefs_open;
                reader.toc_open = false;
                reader.notes_open = false;
            }
        })
}

fn block_el(
    index: usize,
    block: &Block,
    state: &State,
    paper: &Paper,
    size: f32,
    line_height: f32,
    marks: Vec<TextHighlight>,
) -> El {
    match block {
        Block::Heading {
            level,
            text: body,
            spans,
        } => {
            let step = match level {
                1 => 1.65,
                2 => 1.4,
                _ => 1.2,
            };
            let heading = size * step;
            let style = TextStyle::new(heading, 600.0)
                .family(READING_FAMILY)
                .lh(heading * 1.2);
            text(body.clone())
                .key(format!("block-{index}"))
                .font(style)
                .color(paper.text)
                .w_full()
                .wrap()
                .pt(size * 1.2)
                .pb(size * 0.45)
                .spans(spans_for(spans))
                .text_highlights(marks)
                .selectable(true)
        }
        Block::Paragraph {
            kind,
            text: body,
            spans,
        } => {
            let style = match kind {
                TextKind::Quote => theme::prose(size, line_height).italic(),
                TextKind::Pre => {
                    theme::prose(size * 0.85, line_height).family(rune::tok::Family::Mono)
                }
                _ => theme::prose(size, line_height),
            };
            let body_el = text(body.clone())
                .key(format!("block-{index}"))
                .font(style)
                .color(match kind {
                    TextKind::Quote => paper.muted,
                    _ => paper.text,
                })
                .w_full()
                .wrap()
                .spans(spans_for(spans))
                .text_highlights(marks)
                .selectable(true);

            match kind {
                TextKind::Quote => row()
                    .w_full()
                    .gap(16.0)
                    .pb(size * 0.6)
                    .child(el().w(2.0).fill(paper.rule))
                    .child(body_el.grow(1.0)),
                TextKind::ListItem => row()
                    .w_full()
                    .gap(10.0)
                    .pb(size * 0.35)
                    .child(
                        text("•")
                            .font(theme::prose(size, line_height))
                            .color(paper.muted)
                            .w(14.0),
                    )
                    .child(body_el.grow(1.0)),
                _ => body_el.pb(size * 0.62),
            }
        }
        Block::Image { href, alt } => {
            let image = state
                .reader
                .as_ref()
                .and_then(|reader| reader.images.get(href))
                .filter(|image| image.size().is_some());

            match image {
                Some(image) => col()
                    .w_full()
                    .items_center()
                    .pt(size * 0.5)
                    .pb(size * 0.8)
                    .child(
                        el().w_full()
                            .radius(3.0)
                            .pixels_fit(image.pixels(), SurfaceFit::Fit),
                    ),
                None => text(alt.clone())
                    .font(theme::UI_SMALL)
                    .color(paper.muted)
                    .pb(size * 0.6),
            }
        }
    }
}

fn spans_for(spans: &[the_last_reader_core::epub::InlineSpan]) -> Vec<Span> {
    spans
        .iter()
        .map(|span| {
            let mut out = Span::new(span.start, span.end);
            if span.bold {
                out = out.bold();
            }
            if span.italic {
                out = out.italic();
            }
            if span.mono {
                out = out.mono();
            }
            out
        })
        .collect()
}

fn marks_for(state: &State, block: usize, theme: ReaderTheme) -> Vec<TextHighlight> {
    let Some(reader) = &state.reader else {
        return Vec::new();
    };
    state
        .highlights()
        .iter()
        .filter(|highlight| highlight.chapter == reader.index && highlight.block == block)
        .filter(|highlight| highlight.start < highlight.end)
        .map(|highlight| {
            TextHighlight::new(
                highlight.start..highlight.end,
                crate::theme::highlight(highlight.color, theme),
            )
        })
        .collect()
}

const TOOLBAR_W: f32 = 318.0;
const NOTE_PANEL_W: f32 = 310.0;

fn selection_toolbar(
    state: &State,
    paper: &Paper,
    ui: &Palette,
    rects: &[[f32; 4]],
    inset: f32,
) -> Option<El> {
    let first = rects.first()?;
    let left = (first[0] + first[2] / 2.0 - TOOLBAR_W / 2.0).max(12.0);
    let top = (first[1] - 46.0).max(TOP_BAR + inset + 6.0);
    let theme = state.prefs().theme;

    let mut colors = row().gap(6.0).center_y();
    for color in [
        HighlightColor::Gold,
        HighlightColor::Rose,
        HighlightColor::Sage,
        HighlightColor::Sky,
    ] {
        colors = colors.child(
            el().key(format!("mark-{color:?}"))
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(crate::theme::highlight(color, theme))
                .border(1.0, paper.rule)
                .cursor(rune::Cursor::Pointer)
                .role("button")
                .label(format!("Highlight {color:?}"))
                .on_press_tx(move |state: &mut State, tx| state.highlight_selection(color, tx)),
        );
    }

    Some(
        el().pin(Some(left), Some(top), None, None)
            .key("selection-toolbar")
            .w(TOOLBAR_W)
            .h(38.0)
            .px(8.0)
            .gap(6.0)
            .center_y()
            .radius(radius::MD)
            .fill(paper.chrome)
            .border(1.0, paper.rule)
            .shadow(12.0, 28.0, Color::BLACK.alpha(0.18))
            .keeps_text_selection()
            .child(colors)
            .child(el().w(1.0).h(20.0).fill(paper.rule))
            .child(
                components::button_tx(
                    "selection-note",
                    "Note",
                    Kind::Quiet,
                    ui,
                    |state: &mut State, tx| state.note_selection(tx),
                )
                .h(30.0)
                .px(8.0)
                .keeps_text_selection(),
            )
            .child(
                components::button_tx(
                    "selection-define",
                    "Define",
                    Kind::Quiet,
                    ui,
                    |state: &mut State, tx| state.define_selection(tx),
                )
                .h(30.0)
                .px(8.0)
                .keeps_text_selection(),
            ),
    )
}

fn notes_panel(state: &State, paper: &Paper, ui: &Palette) -> El {
    let Some(reader) = &state.reader else {
        return el();
    };
    let highlights = state.highlights();

    let mut list = col().w_full().gap(10.0);
    if highlights.is_empty() {
        list = list.child(
            text("Select a passage, then choose a colour or add a note.")
                .font(theme::UI_SMALL)
                .color(paper.muted)
                .wrap(),
        );
    }

    for (index, highlight) in highlights.iter().enumerate() {
        let chapter = reader
            .chapters
            .get(highlight.chapter)
            .map(|chapter| chapter.title.clone())
            .unwrap_or_else(|| format!("Chapter {}", highlight.chapter + 1));
        let tint = crate::theme::highlight(highlight.color, state.prefs().theme);
        let mut card = col()
            .key(format!("note-card-{index}"))
            .w_full()
            .padding(10.0)
            .gap(6.0)
            .radius(radius::SM)
            .fill(paper.bg)
            .border(1.0, paper.rule)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(el().w(3.0).h(30.0).radius(2.0).fill(tint))
                    .child(
                        text(chapter)
                            .font(theme::UI_SMALL)
                            .color(paper.muted)
                            .max_lines(1)
                            .truncate()
                            .grow(1.0),
                    )
                    .child(components::icon_button(
                        format!("note-delete-{index}"),
                        components::I_CLOSE,
                        "Remove highlight",
                        12.0,
                        ui,
                        move |state: &mut State| state.remove_highlight(index),
                    )),
            )
            .child(
                text(highlight.text.clone())
                    .font(theme::prose(13.5, 1.45))
                    .color(paper.text)
                    .max_lines(3)
                    .wrap(),
            );

        if !highlight.note.is_empty() {
            card = card.child(
                text(highlight.note.clone())
                    .font(theme::UI_SMALL)
                    .color(paper.muted)
                    .max_lines(3)
                    .wrap(),
            );
        }

        card = card.child(
            row()
                .gap(6.0)
                .child(
                    el().key(format!("note-go-{index}"))
                        .h(24.0)
                        .px(6.0)
                        .radius(4.0)
                        .center()
                        .cursor(rune::Cursor::Pointer)
                        .role("button")
                        .label(format!("Go to highlight {index}"))
                        .on_press(move |state: &mut State| state.jump_to_highlight(index))
                        .child(text("Go").font(theme::UI_SMALL).color(paper.text)),
                )
                .child(
                    el().key(format!("note-edit-{index}"))
                        .h(24.0)
                        .px(6.0)
                        .radius(4.0)
                        .center()
                        .cursor(rune::Cursor::Pointer)
                        .role("button")
                        .label(format!("Edit note {index}"))
                        .on_press(move |state: &mut State| state.open_note(index))
                        .child(
                            text(match highlight.note.is_empty() {
                                true => "Add note",
                                false => "Edit note",
                            })
                            .font(theme::UI_SMALL)
                            .color(paper.text),
                        ),
                ),
        );

        list = list.child(card);
    }

    col()
        .key("reader-notes-panel")
        .w(NOTE_PANEL_W)
        .h_full()
        .px(16.0)
        .pt(18.0)
        .pb(16.0)
        .gap(12.0)
        .fill(paper.chrome)
        .border_sides([1.0, 0.0, 0.0, 0.0], paper.rule)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Notes").font(theme::serif(22.0)).color(paper.text))
                .child(components::icon_button(
                    "notes-close",
                    components::I_CLOSE,
                    "Close notes",
                    14.0,
                    ui,
                    |state: &mut State| state.toggle_notes(),
                )),
        )
        .child(
            text(match highlights.len() {
                1 => "1 highlight".to_string(),
                count => format!("{count} highlights"),
            })
            .font(theme::UI_SMALL)
            .color(paper.muted),
        )
        .child(
            col()
                .key("notes-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(list),
        )
}

fn note_editor(state: &State, paper: &Paper, ui: &Palette) -> Option<El> {
    let edit = state.note_edit.as_ref()?;
    let chapter = state
        .reader
        .as_ref()
        .and_then(|reader| reader.chapters.get(edit.chapter))
        .map(|chapter| chapter.title.clone())
        .unwrap_or_else(|| format!("Chapter {}", edit.chapter + 1));
    let field = text_input(&edit.draft, theme::prose(14.0, 1.5))
        .key("note-input")
        .label("Note")
        .placeholder("What did this passage make you think?", paper.muted)
        .color(paper.text)
        .w_full()
        .h(120.0)
        .padding(10.0)
        .radius(radius::SM)
        .fill(paper.bg)
        .border(1.0, paper.rule)
        .on_edit(|state: &mut State| {
            &mut state.note_edit.as_mut().expect("note editor is open").draft
        });

    let card = col()
        .key("note-editor")
        .w_full()
        .max_w(520.0)
        .padding(24.0)
        .gap(12.0)
        .radius(radius::LG)
        .fill(paper.chrome)
        .border(1.0, paper.rule)
        .shadow(24.0, 70.0, Color::BLACK.alpha(0.28))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Note").font(theme::serif(24.0)).color(paper.text))
                .child(components::icon_button(
                    "note-cancel-x",
                    components::I_CLOSE,
                    "Close note",
                    14.0,
                    ui,
                    |state: &mut State| state.close_note(),
                )),
        )
        .child(text(chapter).font(theme::OVERLINE).color(paper.muted))
        .child(
            text(edit.excerpt.clone())
                .font(theme::prose(14.0, 1.5).italic())
                .color(paper.muted)
                .max_lines(3)
                .wrap(),
        )
        .child(field)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(components::button(
                    "note-delete",
                    "Delete highlight",
                    Kind::Quiet,
                    ui,
                    |state: &mut State| {
                        let index = state.note_edit.as_ref().map(|edit| edit.index);
                        if let Some(index) = index {
                            state.remove_highlight(index);
                        }
                    },
                ))
                .child(
                    row()
                        .gap(8.0)
                        .child(components::button(
                            "note-cancel",
                            "Cancel",
                            Kind::Outline,
                            ui,
                            |state: &mut State| state.close_note(),
                        ))
                        .child(components::button(
                            "note-save",
                            "Save note",
                            Kind::Primary,
                            ui,
                            |state: &mut State| state.save_note(),
                        )),
                ),
        );

    Some(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(ui.scrim)
            .center()
            .modal(true, |state: &mut State| state.close_note())
            .child(card),
    )
}

fn dictionary_panel(state: &State, paper: &Paper, ui: &Palette) -> El {
    let body = match (
        &state.dictionary_busy,
        &state.dictionary_error,
        &state.dictionary_entry,
    ) {
        (true, _, _) => components::spinner("Looking up…", ui),
        (false, Some(error), _) => col()
            .gap(6.0)
            .child(text("Not found.").font(theme::UI_MEDIUM).color(paper.text))
            .child(
                text(error.clone())
                    .font(theme::UI_SMALL)
                    .color(paper.muted)
                    .max_lines(3)
                    .wrap(),
            ),
        (false, None, Some(entry)) => {
            let mut definitions = col().w_full().gap(8.0);
            for (index, sense) in entry.senses.iter().enumerate() {
                definitions = definitions.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            text(format!("{}", index + 1))
                                .font(theme::UI_SMALL)
                                .color(paper.muted)
                                .w(14.0),
                        )
                        .child(
                            text(sense.clone())
                                .font(theme::UI_SMALL)
                                .color(paper.text)
                                .wrap()
                                .grow(1.0),
                        ),
                );
            }

            let mut content = col().w_full().gap(6.0).child(
                text(entry.word.clone())
                    .font(theme::serif(26.0))
                    .color(paper.text),
            );
            if let Some(phonetic) = &entry.phonetic {
                content = content.child(
                    text(phonetic.clone())
                        .font(theme::UI_SMALL)
                        .color(paper.muted),
                );
            }
            if let Some(kind) = &entry.part_of_speech {
                content =
                    content.child(text(kind.clone()).font(theme::OVERLINE).color(paper.muted));
            }
            content = content.child(
                col()
                    .w_full()
                    .max_h(260.0)
                    .scroll(ScrollSpec::default())
                    .child(definitions),
            );
            if let Some(example) = &entry.example {
                content = content.child(
                    text(format!("\u{201c}{example}\u{201d}"))
                        .font(theme::prose(12.5, 1.5).italic())
                        .color(paper.muted)
                        .wrap(),
                );
            }
            if let Some(etymology) = &entry.etymology {
                content = content.child(
                    text(etymology.clone())
                        .font(theme::UI_SMALL)
                        .color(paper.muted)
                        .max_lines(3)
                        .wrap(),
                );
            }
            content.child(
                text(entry.source.clone())
                    .font(theme::UI_SMALL)
                    .color(paper.muted),
            )
        }
        _ => text("Select a word to define.")
            .font(theme::UI_SMALL)
            .color(paper.muted),
    };

    col()
        .key("dictionary-panel")
        .pin(None, None, Some(24.0), Some(76.0))
        .w(380.0)
        .padding(18.0)
        .gap(8.0)
        .radius(radius::LG)
        .fill(paper.chrome)
        .border(1.0, paper.rule)
        .shadow(18.0, 44.0, Color::BLACK.alpha(0.24))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Dictionary").font(theme::OVERLINE).color(paper.muted))
                .child(components::icon_button(
                    "dictionary-close",
                    components::I_CLOSE,
                    "Close dictionary",
                    14.0,
                    ui,
                    |state: &mut State| state.close_dictionary(),
                )),
        )
        .child(body)
}

fn prefs_panel(state: &State, paper: &Paper, ui: &Palette, inset: f32) -> El {
    let prefs = state.prefs();
    let size = prefs.font_size.round() as u32;

    let mut themes = row().gap(8.0);
    for (theme, label) in [
        (ReaderTheme::Sepia, "Sepia"),
        (ReaderTheme::Light, "Paper"),
        (ReaderTheme::Dark, "Night"),
    ] {
        let swatch = theme::paper(theme);
        let selected = prefs.theme == theme;
        themes = themes.child(
            el().key(format!("reader-theme-{:?}", theme))
                .size(34.0, 34.0)
                .radius(6.0)
                .fill(swatch.bg)
                .border(
                    match selected {
                        true => 2.0,
                        false => 1.0,
                    },
                    match selected {
                        true => paper.accent,
                        false => paper.rule,
                    },
                )
                .cursor(rune::Cursor::Pointer)
                .role("radio")
                .label(label)
                .on_press(move |state: &mut State| state.set_reading_theme(theme)),
        );
    }

    let mut heights = row().gap(6.0);
    for (height, label) in [(1.5, "Tight"), (1.7, "Normal"), (1.9, "Airy")] {
        let selected = (prefs.line_height - height).abs() < 0.01;
        heights = heights.child(
            el().key(format!("reader-lh-{height}"))
                .h(30.0)
                .px(10.0)
                .radius(radius::SM)
                .center()
                .fill(match selected {
                    true => paper.rule,
                    false => Color::TRANSPARENT,
                })
                .hover_fill(paper.rule)
                .cursor(rune::Cursor::Pointer)
                .role("radio")
                .label(label)
                .on_press(move |state: &mut State| state.set_line_height(height))
                .child(text(label).font(theme::UI_SMALL).color(paper.text)),
        );
    }

    col()
        .pin(None, Some(66.0 + inset), Some(20.0), None)
        .w(292.0)
        .padding(18.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(paper.chrome)
        .border(1.0, paper.rule)
        .shadow(16.0, 40.0, Color::BLACK.alpha(0.22))
        .modal(true, |state: &mut State| {
            if let Some(reader) = &mut state.reader {
                reader.prefs_open = false;
            }
        })
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Reading").font(theme::UI_MEDIUM).color(paper.text))
                .child(components::icon_button(
                    "reader-prefs-close",
                    components::I_CLOSE,
                    "Close text settings",
                    14.0,
                    ui,
                    |state: &mut State| {
                        if let Some(reader) = &mut state.reader {
                            reader.prefs_open = false;
                        }
                    },
                )),
        )
        .child(components::divider(paper.rule))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Text size").font(theme::UI_SMALL).color(paper.muted))
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(components::icon_button(
                            "reader-font-minus",
                            components::I_MINUS,
                            "Smaller text",
                            14.0,
                            ui,
                            |state: &mut State| {
                                state.set_font_size(-the_last_reader_core::model::FONT_STEP)
                            },
                        ))
                        .child(
                            text(format!("{size}"))
                                .font(theme::UI_MEDIUM)
                                .color(paper.text)
                                .w(26.0)
                                .center(),
                        )
                        .child(components::icon_button(
                            "reader-font-plus",
                            components::I_PLUS,
                            "Larger text",
                            14.0,
                            ui,
                            |state: &mut State| {
                                state.set_font_size(the_last_reader_core::model::FONT_STEP)
                            },
                        )),
                ),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Brightness").font(theme::UI_SMALL).color(paper.muted))
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(components::icon_button(
                            "reader-bright-down",
                            components::I_MINUS,
                            "Dim",
                            14.0,
                            ui,
                            |state: &mut State| {
                                state.adjust_brightness(
                                    -the_last_reader_core::model::BRIGHTNESS_STEP,
                                )
                            },
                        ))
                        .child(
                            text(format!("{:.0}%", state.brightness()))
                                .font(theme::UI_MEDIUM)
                                .color(paper.text)
                                .w(40.0)
                                .center(),
                        )
                        .child(components::icon_button(
                            "reader-bright-up",
                            components::I_PLUS,
                            "Brighten",
                            14.0,
                            ui,
                            |state: &mut State| {
                                state
                                    .adjust_brightness(the_last_reader_core::model::BRIGHTNESS_STEP)
                            },
                        )),
                ),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Line height").font(theme::UI_SMALL).color(paper.muted))
                .child(heights),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Paper").font(theme::UI_SMALL).color(paper.muted))
                .child(themes),
        )
}

fn toc_panel(state: &State, paper: &Paper, ui: &Palette) -> El {
    let Some(reader) = &state.reader else {
        return el();
    };

    let mut list = col().w_full().gap(2.0);
    for chapter in &reader.chapters {
        let active = chapter.index == reader.index;
        let index = chapter.index;
        list = list.child(
            el().key(format!("toc-{}", chapter.index))
                .w_full()
                .py(9.0)
                .px(10.0)
                .radius(radius::SM)
                .fill(match active {
                    true => paper.rule,
                    false => Color::TRANSPARENT,
                })
                .hover_fill(paper.rule)
                .cursor(rune::Cursor::Pointer)
                .role("link")
                .focusable(true)
                .label(chapter.title.clone())
                .on_press(move |state: &mut State| state.jump_to_chapter(index))
                .child(
                    text(chapter.title.clone())
                        .font(match active {
                            true => theme::UI_MEDIUM,
                            false => theme::UI,
                        })
                        .color(match active {
                            true => paper.text,
                            false => paper.muted,
                        })
                        .max_lines(2)
                        .wrap(),
                ),
        );
    }

    col()
        .key("reader-toc-panel")
        .w_frac(0.34)
        .min_w(260.0)
        .max_w(320.0)
        .h_full()
        .px(16.0)
        .pt(18.0)
        .pb(16.0)
        .gap(14.0)
        .fill(paper.chrome)
        .border_sides([0.0, 0.0, 1.0, 0.0], paper.rule)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Contents").font(theme::serif(22.0)).color(paper.text))
                .child(components::icon_button(
                    "toc-close",
                    components::I_CLOSE,
                    "Close contents",
                    14.0,
                    ui,
                    |state: &mut State| {
                        if let Some(reader) = &mut state.reader {
                            reader.toc_open = false;
                        }
                    },
                )),
        )
        .child(
            text(format!("{} chapters", reader.chapters.len()))
                .font(theme::UI_SMALL)
                .color(paper.muted),
        )
        .child(
            col()
                .key("toc-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(list),
        )
}
