//! The reading surface: paper, prose, contents drawer and type controls.

use rune::tok::TextStyle;
use rune::{Color, Cx, El, ScrollPos, ScrollSpec, Span, SurfaceFit, col, el, row, text};

use the_last_reader_core::epub::{Block, TextKind};
use the_last_reader_core::model::ReaderTheme;

use crate::components;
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
            "reader-toc",
            components::I_LIST,
            "Contents",
            17.0,
            &ui,
            |state: &mut State| {
                if let Some(reader) = &mut state.reader {
                    reader.toc_open = !reader.toc_open;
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
        .gap(0.0);
    for block in &reader.blocks {
        column = column.child(block_el(
            block,
            state,
            &paper,
            prefs.font_size,
            prefs.line_height,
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
            }
        })
}

fn block_el(block: &Block, state: &State, paper: &Paper, size: f32, line_height: f32) -> El {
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
                .font(style)
                .color(paper.text)
                .w_full()
                .wrap()
                .pt(size * 1.2)
                .pb(size * 0.45)
                .spans(spans_for(spans))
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
                .font(style)
                .color(match kind {
                    TextKind::Quote => paper.muted,
                    _ => paper.text,
                })
                .w_full()
                .wrap()
                .spans(spans_for(spans));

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
