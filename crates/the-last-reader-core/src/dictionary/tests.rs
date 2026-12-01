//! Dictionary parsing, driven by small recorded replies.

use super::*;

const MERRIAM: &str = r#"[
  {
    "meta": {"id": "lantern"},
    "hwi": {"hw": "lantern", "prs": [{"mw": "\u02c8lan-t\u0259rn"}]},
    "fl": "noun",
    "shortdef": [
      "a usually portable protective case for a light with transparent openings",
      "{bc}a light inside a lantern"
    ],
    "et": [["Middle English", "lanterne"], ["from Latin", "lanterna"]]
  }
]"#;

const MERRIAM_SUGGESTIONS: &str = r#"["lanterns", "lanterned"]"#;

const FREE: &str = r#"[
  {
    "word": "lantern",
    "phonetic": "/\u02c8l\u00e6n.t\u0259n/",
    "phonetics": [{"text": "/\u02c8l\u00e6n.t\u0259n/"}],
    "origin": "Middle English lanterne, from Latin lanterna",
    "meanings": [
      {
        "partOfSpeech": "noun",
        "definitions": [
          {"definition": "A case of translucent material made to protect a flame.", "example": "a lantern on the porch"},
          {"definition": "A room with a glass roof."}
        ]
      },
      {
        "partOfSpeech": "verb",
        "definitions": [{"definition": "To furnish with a lantern."}]
      }
    ]
  }
]"#;

#[test]
fn normalizes_a_selection_to_one_word() {
    assert_eq!(
        word_of("  \u{201c}Lantern,\u{201d} she said").as_deref(),
        Some("lantern")
    );
    assert_eq!(word_of("mother-in-law").as_deref(), Some("mother-in-law"));
    assert_eq!(word_of("lantern\u{2019}s").as_deref(), Some("lantern's"));
    assert_eq!(word_of("\u{2014} \u{2014}").as_deref(), None);
    assert_eq!(word_of("").as_deref(), None);
}

#[test]
fn parses_merriam_webster_entries() {
    let definition = parse_merriam(MERRIAM).unwrap();
    assert_eq!(definition.word, "lantern");
    assert_eq!(
        definition.phonetic.as_deref(),
        Some("\u{2c8}lan-t\u{259}rn")
    );
    assert_eq!(definition.part_of_speech.as_deref(), Some("noun"));
    assert_eq!(definition.senses.len(), 2);
    assert_eq!(
        definition.senses[0],
        "a usually portable protective case for a light with transparent openings"
    );
    assert_eq!(definition.senses[1], "a light inside a lantern");
    assert_eq!(
        definition.etymology.as_deref(),
        Some("Middle English, lanterne; from Latin, lanterna")
    );
    assert_eq!(definition.source, "Merriam-Webster");
}

#[test]
fn suggestions_are_not_definitions() {
    let error = parse_merriam(MERRIAM_SUGGESTIONS).unwrap_err();
    assert!(error.to_string().contains("no dictionary entry"), "{error}");
}

#[test]
fn parses_the_keyless_dictionary() {
    let definition = parse_free(FREE).unwrap();
    assert_eq!(definition.word, "lantern");
    assert_eq!(
        definition.phonetic.as_deref(),
        Some("/\u{2c8}l\u{e6}n.t\u{259}n/")
    );
    assert_eq!(definition.part_of_speech.as_deref(), Some("noun"));
    assert_eq!(definition.senses.len(), 3);
    assert_eq!(definition.senses[2], "To furnish with a lantern.");
    assert_eq!(
        definition.example.as_deref(),
        Some("a lantern on the porch")
    );
    assert_eq!(definition.source, "dictionaryapi.dev");
}

#[test]
fn rejects_an_error_object() {
    let error = parse_free(r#"{"title":"No Definitions Found"}"#).unwrap_err();
    assert!(error.to_string().contains("invalid reply"), "{error}");
}

struct Fake {
    replies: std::sync::Mutex<Vec<Result<Vec<u8>>>>,
    calls: std::sync::Mutex<Vec<String>>,
}

impl Fake {
    fn new(replies: Vec<Result<Vec<u8>>>) -> Self {
        Self {
            replies: std::sync::Mutex::new(replies),
            calls: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl Http for Fake {
    fn get(&self, url: &str, _: Option<&str>) -> Result<Vec<u8>> {
        self.calls.lock().unwrap().push(url.to_string());
        self.replies
            .lock()
            .unwrap()
            .pop()
            .unwrap_or_else(|| Err(Error::Network("no reply".into())))
    }

    fn post_form(&self, _: &str, _: &[(&str, &str)]) -> Result<Vec<u8>> {
        unreachable!("dictionary lookups are GETs")
    }
}

#[test]
fn falls_back_when_merriam_has_no_entry() {
    let fake = Fake::new(vec![
        Ok(FREE.as_bytes().to_vec()),
        Ok(MERRIAM_SUGGESTIONS.as_bytes().to_vec()),
    ]);

    let definition = lookup(&fake, "Lantern,", "key").unwrap();
    assert_eq!(definition.source, "dictionaryapi.dev");

    let calls = fake.calls.lock().unwrap();
    assert!(calls[0].contains("collegiate"), "{}", calls[0]);
    assert!(calls[1].contains("dictionaryapi.dev"), "{}", calls[1]);
    assert!(calls[1].ends_with("/lantern"));
}
