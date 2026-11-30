//! Prints what the reader sees for an EPUB, and optionally imports it into a library.
//!
//!     cargo run -p the-last-reader-core --example epub_info -- book.epub
//!     cargo run -p the-last-reader-core --example epub_info -- book.epub target/library

use std::path::PathBuf;

use the_last_reader_core::Epub;
use the_last_reader_core::store::Store;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next().map(PathBuf::from) else {
        eprintln!("usage: epub_info <book.epub> [library-dir]");
        std::process::exit(2);
    };

    let epub = match Epub::open(&path) {
        Ok(epub) => epub,
        Err(error) => {
            eprintln!("open: {error}");
            std::process::exit(1);
        }
    };

    println!("title:      {}", epub.title());
    println!("authors:    {}", epub.authors().join(", "));
    println!("language:   {}", epub.language().unwrap_or("-"));
    println!("publisher:  {}", epub.publisher().unwrap_or("-"));
    println!("published:  {}", epub.published().unwrap_or("-"));
    println!("drm:        {}", epub.is_drm());
    println!(
        "cover:      {}",
        epub.cover().map_or("none".into(), |(bytes, ext)| format!(
            "{ext}, {} bytes",
            bytes.len()
        ))
    );

    let chapters = epub.chapters();
    println!("chapters:   {}", chapters.len());
    for chapter in chapters.iter().take(6) {
        println!(
            "  {:>2}. {:<40} {}",
            chapter.index + 1,
            chapter.title,
            chapter.href
        );
    }

    let empty = chapters
        .iter()
        .filter(|chapter| {
            epub.chapter(chapter.index)
                .map(|body| body.blocks.is_empty())
                .unwrap_or(true)
        })
        .count();
    println!("empty sections: {empty}");

    if let Ok(first) = epub.chapter(0) {
        println!("first blocks: {}", first.blocks.len());
        for block in first.blocks.iter().take(3) {
            println!("  {}", block.text());
        }
    }

    let Some(root) = args.next().map(PathBuf::from) else {
        return;
    };
    let mut store = match Store::open(&root) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("store: {error}");
            std::process::exit(1);
        }
    };
    match store.import_epub(&path) {
        Ok(imported) => println!("imported:   {} (new: {})", imported.id, imported.added),
        Err(error) => eprintln!("import: {error}"),
    }
}
