//! XHTML/HTML to blocks. One paragraph in the file becomes one text element in the reader.
//!
//! ```text
//! <body>                        blocks
//!   <h1>Title</h1>       ──▶    Heading(1, "Title")
//!   <p>Some <em>word</em>.</p>  Paragraph("Some word.", spans[5..9] italic)
//!   <img src="map.png">  ──▶    Image("OEBPS/Text/map.png")
//! ```
//!
//! Parsing is HTML5, not strict XML. Real EPUBs ship unclosed `<p>`, bare `&nbsp;` and HTML
//! entities; an XML parser turns one bad tag into a whole chapter of stripped text.

use html5ever::tendril::TendrilSink;
use html5ever::{ParseOpts, parse_document};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use super::clean_text;
use super::resolve_href;

/// A paragraph's visual role. Headings stay separate because they carry a level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextKind {
    #[default]
    Body,
    Quote,
    ListItem,
    Pre,
}

/// A styled byte range inside a block's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlineSpan {
    pub start: usize,
    pub end: usize,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
}

/// One renderable piece of a chapter.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
        spans: Vec<InlineSpan>,
    },
    Paragraph {
        kind: TextKind,
        text: String,
        spans: Vec<InlineSpan>,
    },
    Image {
        href: String,
        alt: String,
    },
}

impl Block {
    pub fn text(&self) -> &str {
        match self {
            Self::Heading { text, .. } | Self::Paragraph { text, .. } => text,
            Self::Image { alt, .. } => alt,
        }
    }
}

/// Tags that never contribute reading text.
const SKIPPED: [&str; 10] = [
    "head", "script", "style", "title", "svg", "math", "noscript", "template", "iframe",
    "nav",
];

/// Container tags: walk through them without forcing a paragraph break.
const CONTAINERS: [&str; 17] = [
    "div", "section", "article", "main", "body", "html", "ul", "ol", "dl", "table", "tbody",
    "thead", "tr", "td", "th", "figure", "header",
];

struct Context {
    kind: TextKind,
    heading: Option<u8>,
    bold: bool,
    italic: bool,
    mono: bool,
}

impl Context {
    fn body() -> Self {
        Self {
            kind: TextKind::Body,
            heading: None,
            bold: false,
            italic: false,
            mono: false,
        }
    }

    fn inline(&self, bold: bool, italic: bool, mono: bool) -> Self {
        Self {
            kind: self.kind,
            heading: self.heading,
            bold: self.bold || bold,
            italic: self.italic || italic,
            mono: self.mono || mono,
        }
    }

    fn style(&self) -> InlineStyle {
        InlineStyle {
            bold: self.bold,
            italic: self.italic,
            mono: self.mono,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    mono: bool,
}

impl InlineStyle {
    fn plain(self) -> bool {
        !self.bold && !self.italic && !self.mono
    }
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    text: String,
    spans: Vec<InlineSpan>,
    last_space: bool,
    kind: TextKind,
    heading: Option<u8>,
}

impl Builder {
    fn start(&mut self, kind: TextKind, heading: Option<u8>) {
        if self.heading.is_some() || !self.text.is_empty() {
            return;
        }
        self.kind = kind;
        self.heading = heading;
        self.last_space = true;
    }

    fn append(&mut self, input: &str, style: InlineStyle) {
        let start = self.text.len();
        for ch in input.chars() {
            if ch == '\u{a0}' {
                self.text.push(ch);
                self.last_space = false;
                continue;
            }
            if ch.is_whitespace() {
                if !self.text.is_empty() && !self.last_space {
                    self.text.push(' ');
                    self.last_space = true;
                }
                continue;
            }
            self.text.push(ch);
            self.last_space = false;
        }

        let end = self.text.len();
        if start < end && !style.plain() {
            self.push_span(start, end, style);
        }
    }

    fn newline(&mut self) {
        if self.text.is_empty() {
            return;
        }
        if !self.last_space {
            self.text.push('\n');
            self.last_space = true;
        }
    }

    fn push_span(&mut self, start: usize, end: usize, style: InlineStyle) {
        let merge = self.spans.last().is_some_and(|span| {
            span.end == start
                && span.bold == style.bold
                && span.italic == style.italic
                && span.mono == style.mono
        });
        if merge {
            if let Some(last) = self.spans.last_mut() {
                last.end = end;
            }
            return;
        }
        self.spans.push(InlineSpan {
            start,
            end,
            bold: style.bold,
            italic: style.italic,
            mono: style.mono,
        });
    }

    fn flush(&mut self) {
        if self.text.trim().is_empty() {
            self.reset();
            return;
        }

        trim(&mut self.text, &mut self.spans);
        let text = std::mem::take(&mut self.text);
        let spans = std::mem::take(&mut self.spans);
        let block = match self.heading.take() {
            Some(level) => Block::Heading { level, text, spans },
            None => Block::Paragraph {
                kind: self.kind,
                text,
                spans,
            },
        };
        self.blocks.push(block);
        self.reset();
    }

    fn image(&mut self, href: String, alt: String) {
        self.flush();
        self.blocks.push(Block::Image { href, alt });
    }

    fn reset(&mut self) {
        self.text.clear();
        self.spans.clear();
        self.last_space = true;
        self.kind = TextKind::Body;
        self.heading = None;
    }
}

/// Converts chapter HTML into blocks. `chapter_href` anchors relative image references.
pub fn parse_chapter(html: &str, chapter_href: &str) -> Vec<Block> {
    let document = html.trim_start_matches('\u{feff}');

    // A spine entry that is an SVG page draws as one image.
    if document.trim_start().starts_with("<svg") || document.trim_start().starts_with("<?xml")
        && document.contains("<svg")
        && !document.contains("<body")
    {
        return vec![Block::Image {
            href: chapter_href.to_string(),
            alt: "Page".into(),
        }];
    }

    let dom: RcDom = parse_document(RcDom::default(), ParseOpts::default()).one(document);
    let base = super::parent_dir(chapter_href);
    let mut builder = Builder::default();
    walk(&dom.document, &Context::body(), &base, &mut builder);
    builder.flush();
    builder.blocks
}

fn walk(node: &Handle, ctx: &Context, base: &str, builder: &mut Builder) {
    for child in node.children.borrow().iter() {
        match &child.data {
            NodeData::Text { contents } => {
                builder.start(ctx.kind, ctx.heading);
                builder.append(&contents.borrow(), ctx.style());
            }
            NodeData::Element { name, attrs, .. } => {
                let tag = name.local.as_ref();
                if SKIPPED.contains(&tag) {
                    continue;
                }

                if tag == "img" || tag == "image" {
                    if let Some(src) = attr(attrs, "src")
                        .or_else(|| attr(attrs, "href"))
                        .or_else(|| attr(attrs, "xlink:href"))
                    {
                        let alt = attr(attrs, "alt").unwrap_or_default();
                        builder.image(resolve_href(base, &src), clean_text(alt));
                    }
                    continue;
                }

                if tag == "br" {
                    builder.newline();
                    continue;
                }

                if let Some(level) = heading_level(tag) {
                    builder.flush();
                    let inner = Context {
                        kind: ctx.kind,
                        heading: Some(level),
                        bold: ctx.bold,
                        italic: ctx.italic,
                        mono: ctx.mono,
                    };
                    walk(child, &inner, base, builder);
                    builder.flush();
                    continue;
                }

                if tag == "blockquote" {
                    builder.flush();
                    let inner = Context {
                        kind: TextKind::Quote,
                        heading: None,
                        bold: ctx.bold,
                        italic: ctx.italic,
                        mono: ctx.mono,
                    };
                    walk(child, &inner, base, builder);
                    builder.flush();
                    continue;
                }

                if tag == "pre" {
                    builder.flush();
                    let inner = Context {
                        kind: TextKind::Pre,
                        heading: None,
                        bold: ctx.bold,
                        italic: ctx.italic,
                        mono: ctx.mono,
                    };
                    walk(child, &inner, base, builder);
                    builder.flush();
                    continue;
                }

                if matches!(tag, "p" | "li" | "figcaption" | "dt" | "dd") {
                    builder.flush();
                    let kind = match tag {
                        "li" => TextKind::ListItem,
                        "figcaption" => TextKind::Body,
                        _ => ctx.kind,
                    };
                    let inner = Context {
                        kind,
                        heading: None,
                        bold: ctx.bold,
                        italic: ctx.italic,
                        mono: ctx.mono,
                    };
                    walk(child, &inner, base, builder);
                    builder.flush();
                    continue;
                }

                if CONTAINERS.contains(&tag) {
                    walk(child, ctx, base, builder);
                    continue;
                }

                let inline = match tag {
                    "b" | "strong" => ctx.inline(true, false, false),
                    "i" | "em" | "cite" => ctx.inline(false, true, false),
                    "code" | "kbd" | "samp" | "tt" => ctx.inline(false, false, true),
                    _ => ctx.inline(false, false, false),
                };
                walk(child, &inline, base, builder);
            }
            _ => {}
        }
    }
}

fn attr(attrs: &std::cell::RefCell<Vec<html5ever::Attribute>>, key: &str) -> Option<String> {
    attrs
        .borrow()
        .iter()
        .find(|attr| attr.name.local.as_ref() == key)
        .map(|attr| attr.value.to_string())
}

fn heading_level(tag: &str) -> Option<u8> {
    let digit = tag.strip_prefix('h')?;
    let level = digit.parse::<u8>().ok()?;
    (1..=6).contains(&level).then_some(level)
}

/// Drops surrounding whitespace and rebases span offsets after trimming the head.
fn trim(text: &mut String, spans: &mut Vec<InlineSpan>) {
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len();
    if start == 0 && end == text.len() {
        return;
    }

    let trimmed = text[start..end].to_string();
    for span in spans.iter_mut() {
        span.start = span.start.saturating_sub(start).min(trimmed.len());
        span.end = span.end.saturating_sub(start).min(trimmed.len());
    }
    spans.retain(|span| span.start < span.end);
    *text = trimmed;
}

/// Strips markup without parsing it, inserting breaks at block boundaries.
pub fn plain_text(html: &str) -> String {
    let decoded = super::entities::decode(html, super::entities::Mode::Text);
    let mut out = String::new();
    let mut in_tag = false;
    let mut closing = false;

    for ch in decoded.chars() {
        match ch {
            '<' => {
                in_tag = true;
                closing = false;
            }
            '>' if in_tag => {
                in_tag = false;
                if closing && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            '/' if in_tag => {
                closing = true;
            }
            _ if in_tag => {}
            _ => out.push(ch),
        }
    }

    clean_text(out)
}

