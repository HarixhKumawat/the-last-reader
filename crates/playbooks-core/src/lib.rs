//! Play Books domain core: library, EPUB engine, Google Books client and OAuth.

#![forbid(unsafe_code)]

pub mod auth;
pub mod books_api;
pub mod epub;
pub mod error;
pub mod html_import;
pub mod model;
pub mod remote;
pub mod store;

pub use epub::{Block, Chapter, ChapterInfo, Epub, InlineSpan, TextKind};
pub use error::{Error, Result};
