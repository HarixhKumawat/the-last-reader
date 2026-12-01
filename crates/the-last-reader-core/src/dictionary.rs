//! Word lookups for the reader's Define action.
//!
//! Merriam-Webster is used when a key is configured; otherwise the keyless
//! `dictionaryapi.dev` endpoint answers. Both are parsed into one shape.
//!
//! ```text
//! selection ──▶ normalize ──▶ Merriam-Webster (optional) ──▶ Definition
//!                                   │ no key or no entry
//!                                   ▼
//!                            dictionaryapi.dev
//! ```

use serde::Deserialize;
use serde_json::Value;

use crate::books_api::Http;
use crate::error::{Error, Result};

const MERRIAM_ROOT: &str = "https://dictionaryapi.com/api/v3/references/collegiate/json";
const FREE_ROOT: &str = "https://api.dictionaryapi.dev/api/v2/entries/en";
const MAX_SENSES: usize = 6;

/// One dictionary entry, flattened for the reader's panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Definition {
    pub word: String,
    pub phonetic: Option<String>,
    pub part_of_speech: Option<String>,
    pub senses: Vec<String>,
    pub example: Option<String>,
    pub etymology: Option<String>,
    pub source: String,
}

/// Looks up the first word in `text`. Falls back to the free API when Merriam-Webster
/// is not configured or has no entry.
pub fn lookup(net: &impl Http, text: &str, merriam_key: &str) -> Result<Definition> {
    let word = word_of(text).ok_or_else(|| Error::Book("select a word to define".into()))?;
    let key = merriam_key.trim();

    if !key.is_empty()
        && let Ok(definition) = merriam(&word, key, net)
    {
        return Ok(definition);
    }

    free(&word, net)
}

/// The first word of a selection, lowercased and stripped of punctuation.
pub fn word_of(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?;
    let word = word
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
        .replace(['\u{2018}', '\u{2019}'], "'");
    (!word.is_empty()).then(|| word.to_lowercase())
}

fn merriam(word: &str, key: &str, net: &impl Http) -> Result<Definition> {
    let url = format!("{MERRIAM_ROOT}/{}?key={key}", encode(word));
    let text = fetch(net, &url)?;
    parse_merriam(&text)
}

fn free(word: &str, net: &impl Http) -> Result<Definition> {
    let url = format!("{FREE_ROOT}/{}", encode(word));
    let text = fetch(net, &url)?;
    parse_free(&text)
}

fn fetch(net: &impl Http, url: &str) -> Result<String> {
    let body = match net.get(url, None) {
        Ok(body) => body,
        Err(Error::Http(message)) if message.starts_with("HTTP 404") => {
            return Err(Error::Book("no dictionary entry for that word".into()));
        }
        Err(error) => return Err(error),
    };
    String::from_utf8(body)
        .map_err(|_| Error::Book("the dictionary returned unreadable text".into()))
}

fn encode(word: &str) -> String {
    percent_encoding::utf8_percent_encode(word, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn array(text: &str) -> Result<Vec<Value>> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| Error::Book("the dictionary returned an invalid reply".into()))?;
    match value {
        Value::Array(items) => Ok(items),
        _ => Err(Error::Book(
            "the dictionary returned an invalid reply".into(),
        )),
    }
}

fn parse_merriam(text: &str) -> Result<Definition> {
    let items = array(text)?;

    // Bad keys and missing words come back as a string or a list of suggestions.
    if items.iter().all(Value::is_string) {
        return Err(Error::Book("no dictionary entry for that word".into()));
    }

    #[derive(Deserialize)]
    struct Entry {
        #[serde(default)]
        hwi: Head,
        #[serde(default)]
        fl: Option<String>,
        #[serde(default)]
        shortdef: Vec<String>,
        #[serde(default)]
        et: Vec<Vec<String>>,
    }

    #[derive(Default, Deserialize)]
    struct Head {
        #[serde(default)]
        hw: Option<String>,
        #[serde(default)]
        prs: Vec<Pron>,
    }

    #[derive(Default, Deserialize)]
    struct Pron {
        #[serde(default)]
        mw: Option<String>,
    }

    let entry: Entry = serde_json::from_value(items[0].clone())
        .map_err(|_| Error::Book("no dictionary entry for that word".into()))?;
    let word = entry
        .hwi
        .hw
        .as_deref()
        .map(clean_headword)
        .filter(|word| !word.is_empty());

    let Some(word) = word else {
        return Err(Error::Book("no dictionary entry for that word".into()));
    };

    Ok(Definition {
        word,
        phonetic: entry.hwi.prs.iter().find_map(|pron| pron.mw.clone()),
        part_of_speech: entry.fl,
        senses: entry
            .shortdef
            .into_iter()
            .map(|sense| clean_markup(&sense))
            .filter(|sense| !sense.is_empty())
            .take(MAX_SENSES)
            .collect(),
        example: None,
        etymology: join_etymology(&entry.et),
        source: "Merriam-Webster".into(),
    })
}

fn parse_free(text: &str) -> Result<Definition> {
    let items = array(text)?;

    #[derive(Deserialize)]
    struct Entry {
        #[serde(default)]
        word: String,
        #[serde(default)]
        phonetic: Option<String>,
        #[serde(default)]
        phonetics: Vec<Phonetic>,
        #[serde(default)]
        meanings: Vec<Meaning>,
        #[serde(default)]
        origin: Option<String>,
    }

    #[derive(Deserialize)]
    struct Phonetic {
        #[serde(default)]
        text: Option<String>,
    }

    #[derive(Deserialize)]
    struct Meaning {
        #[serde(default, rename = "partOfSpeech")]
        part_of_speech: String,
        #[serde(default)]
        definitions: Vec<Sense>,
    }

    #[derive(Deserialize)]
    struct Sense {
        #[serde(default)]
        definition: String,
        #[serde(default)]
        example: Option<String>,
    }

    let entry: Entry = serde_json::from_value(
        items
            .into_iter()
            .next()
            .ok_or_else(|| Error::Book("no dictionary entry for that word".into()))?,
    )
    .map_err(|_| Error::Book("no dictionary entry for that word".into()))?;

    if entry.word.trim().is_empty() {
        return Err(Error::Book("no dictionary entry for that word".into()));
    }

    let part_of_speech = entry
        .meanings
        .first()
        .map(|meaning| meaning.part_of_speech.clone())
        .filter(|kind| !kind.is_empty());
    let senses: Vec<String> = entry
        .meanings
        .iter()
        .flat_map(|meaning| &meaning.definitions)
        .map(|sense| clean_markup(&sense.definition))
        .filter(|sense| !sense.is_empty())
        .take(MAX_SENSES)
        .collect();
    let example = entry
        .meanings
        .iter()
        .flat_map(|meaning| &meaning.definitions)
        .find_map(|sense| sense.example.clone())
        .map(|example| clean_markup(&example));

    Ok(Definition {
        word: entry.word,
        phonetic: entry.phonetic.filter(|text| !text.is_empty()).or_else(|| {
            entry
                .phonetics
                .into_iter()
                .find_map(|phonetic| phonetic.text)
        }),
        part_of_speech,
        senses,
        example,
        etymology: entry.origin.map(|origin| clean_markup(&origin)),
        source: "dictionaryapi.dev".into(),
    })
}

/// M-W headwords carry stress markers such as `{h,1}` and `*`.
fn clean_headword(raw: &str) -> String {
    let mut word = String::with_capacity(raw.len());
    let mut depth = 0;
    for c in raw.chars() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            '*' => {}
            _ if depth == 0 => word.push(c),
            _ => {}
        }
    }
    word.trim().to_string()
}

/// Strips the small markup set M-W puts in short definitions (`{bc}`, `{it}`, ...).
fn clean_markup(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut depth = 0;
    for c in raw.chars() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => text.push(c),
            _ => {}
        }
    }
    text.replace("  ", " ").trim().to_string()
}

fn join_etymology(parts: &[Vec<String>]) -> Option<String> {
    let joined = parts
        .iter()
        .filter_map(|part| {
            let text = part.join(", ");
            (!text.is_empty()).then_some(text)
        })
        .collect::<Vec<_>>()
        .join("; ");
    (!joined.is_empty()).then(|| clean_markup(&joined))
}

#[cfg(test)]
mod tests;
