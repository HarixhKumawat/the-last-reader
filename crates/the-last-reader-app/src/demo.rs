//! Bundled demo shelf. Used by `THE_LAST_READER_DEMO=1` and the "Read a sample" button.
//!
//! All five books are original text written for this project, so they ship without
//! licensing baggage and give the shelf a real look before the user imports anything.

use std::path::Path;

use the_last_reader_core::error::Result;
use the_last_reader_core::model::Location;
use the_last_reader_core::store::Store;

pub const SAMPLE: &[u8] = include_bytes!("../../../assets/sample.epub");

const DEMO: [&[u8]; 5] = [
    include_bytes!("../../../assets/demo/lantern.epub"),
    include_bytes!("../../../assets/demo/tide.epub"),
    include_bytes!("../../../assets/demo/quiet.epub"),
    include_bytes!("../../../assets/demo/cities.epub"),
    include_bytes!("../../../assets/demo/cartographer.epub"),
];

/// Imports the demo shelf once, with a few reading positions so the first launch shows the
/// continue-reading card and finished filter as they behave in use.
pub fn seed(root: &Path) -> Result<Store> {
    let mut store = Store::open(root)?;
    if !store.books().is_empty() {
        return Ok(store);
    }

    for bytes in DEMO {
        let _ = store.import_bytes(bytes.to_vec());
    }

    let ids: Vec<_> = store.books().iter().map(|book| book.id.clone()).collect();
    if let Some(first) = ids.first() {
        let _ = store.mark_opened(first);
        let _ = store.save_progress(
            first,
            Location {
                chapter: 1,
                fraction: 0.35,
            },
            45.0,
        );
    }
    if let Some(second) = ids.get(1) {
        let _ = store.mark_opened(second);
        let _ = store.save_progress(
            second,
            Location {
                chapter: 0,
                fraction: 0.2,
            },
            7.0,
        );
    }
    if let Some(third) = ids.get(2) {
        let _ = store.save_progress(
            third,
            Location {
                chapter: 2,
                fraction: 1.0,
            },
            100.0,
        );
    }

    Ok(store)
}
