//! App state, background jobs and the poll loop that folds job results into the library.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use rune::{Image, ImageCache, Latest, Live, SelectionChange, TextEdit, Tx, Waker};

use the_last_reader_core::auth::{self, Tokens};
use the_last_reader_core::books_api::{self, Http, Net, Shelf, Volume};
use the_last_reader_core::dictionary::{self, Definition};
use the_last_reader_core::epub::{Block, ChapterInfo, Epub};
use the_last_reader_core::model::{
    Book, BookId, DictionaryConfig, GoogleConfig, Highlight, HighlightColor, Location, ReaderPrefs,
    now_secs,
};
use the_last_reader_core::remote::{
    self, DEFAULT_REMOTE_PORT, DEFAULT_S3_REGION, Entry, Folder, FolderConfig, Listing, OAuthApp,
    Provider, RemoteConfig, S3Addressing, S3Config, ServerConfig, TokenVault, oauth,
};
use the_last_reader_core::store::{Imported, Store};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SaveMode {
    Auto,
    Force,
}

pub const AUTOSAVE_SECS: f64 = 2.5;
pub const TOAST_SECS: f64 = 3.6;
pub const COVER_SCALE: f32 = 2.0;
pub const READER_IMAGE_WIDTH: f32 = 680.0;
const CACHE_DIR: &str = "cache";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Library,
    Search,
    Sources,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Reading,
    Finished,
    Downloads,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Reading => "Reading",
            Self::Finished => "Finished",
            Self::Downloads => "Downloaded",
        }
    }
}

/// A running EPUB. The package stays in memory so chapter turns are instant.
pub struct Reader {
    pub book: BookId,
    pub title: String,
    pub epub: Epub,
    pub chapters: Vec<ChapterInfo>,
    pub index: usize,
    pub blocks: Vec<Block>,
    /// Scroll offset and maximum, written by the viewport handler.
    pub scroll: Live<[f32; 2]>,
    /// Fraction to restore after the new chapter lays out.
    pub pending: Option<f32>,
    pub images: HashMap<String, Image>,
    pub toc_open: bool,
    pub notes_open: bool,
    pub prefs_open: bool,
    pub saved_at: f64,
}

impl Reader {
    pub fn chapter_title(&self) -> &str {
        self.chapters
            .get(self.index)
            .map(|chapter| chapter.title.as_str())
            .unwrap_or("Chapter")
    }

    /// 0–1 through this chapter, from the last scroll report.
    pub fn fraction(&self) -> f32 {
        let [offset, max] = self.scroll.get();
        if max <= 0.5 {
            return self.pending.unwrap_or(0.0);
        }
        (offset / max).clamp(0.0, 1.0)
    }
}

/// One paragraph's piece of a text selection.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionPiece {
    pub block: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// A live selection in the reader, keyed by chapter and block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub chapter: usize,
    pub pieces: Vec<SelectionPiece>,
}

impl Selection {
    fn from_rune(selection: &rune::TextSelection, chapter: usize) -> Option<Self> {
        let pieces: Vec<SelectionPiece> = selection
            .texts()
            .iter()
            .filter_map(|text| {
                let block = text
                    .key()
                    .and_then(|key| key.strip_prefix("block-"))
                    .and_then(|index| index.parse().ok())?;
                let range = text.range();
                if range.is_empty() {
                    return None;
                }
                Some(SelectionPiece {
                    block,
                    start: range.start,
                    end: range.end,
                    text: text.text().to_string(),
                })
            })
            .collect();

        (!pieces.is_empty()).then_some(Self { chapter, pieces })
    }

    pub fn text(&self) -> String {
        self.pieces
            .iter()
            .map(|piece| piece.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The open note editor, bound to one highlight by index.
pub struct NoteEdit {
    pub index: usize,
    pub chapter: usize,
    pub excerpt: String,
    pub draft: TextEdit,
}

pub struct SettingsForm {
    pub client_id: TextEdit,
    pub client_secret: TextEdit,
    pub api_key: TextEdit,
    pub port: TextEdit,
    pub merriam_key: TextEdit,
}

impl SettingsForm {
    fn from_config(config: &GoogleConfig, dictionary: &DictionaryConfig) -> Self {
        Self {
            client_id: TextEdit::new(config.client_id.clone()),
            client_secret: TextEdit::new(config.client_secret.clone()),
            api_key: TextEdit::new(config.api_key.clone()),
            port: TextEdit::new(config.port.to_string()),
            merriam_key: TextEdit::new(dictionary.merriam_key.clone()),
        }
    }

    pub fn dictionary_config(&self) -> DictionaryConfig {
        DictionaryConfig {
            merriam_key: self.merriam_key.text.trim().to_string(),
        }
    }

    pub fn config(&self) -> GoogleConfig {
        GoogleConfig {
            client_id: self.client_id.text.trim().to_string(),
            client_secret: self.client_secret.text.trim().to_string(),
            api_key: self.api_key.text.trim().to_string(),
            port: self
                .port
                .text
                .trim()
                .parse()
                .unwrap_or(the_last_reader_core::model::DEFAULT_PORT),
        }
    }
}

#[derive(Default)]
pub struct GoogleState {
    pub tokens: Option<Tokens>,
    pub shelves: Vec<Shelf>,
    pub last_sync: Option<String>,
}

pub struct OAuthFields {
    pub id: TextEdit,
    pub secret: TextEdit,
}

impl OAuthFields {
    fn new(app: &OAuthApp) -> Self {
        Self {
            id: TextEdit::new(app.client_id.clone()),
            secret: TextEdit::new(app.client_secret.clone()),
        }
    }

    fn app(&self) -> OAuthApp {
        OAuthApp {
            client_id: self.id.text.trim().to_string(),
            client_secret: self.secret.text.trim().to_string(),
        }
    }

    fn clear(&mut self) {
        self.id = TextEdit::new("");
        self.secret = TextEdit::new("");
    }
}

pub struct HttpFields {
    pub url: TextEdit,
    pub user: TextEdit,
    pub password: TextEdit,
}

impl HttpFields {
    fn new(config: &ServerConfig) -> Self {
        Self {
            url: TextEdit::new(config.url.clone()),
            user: TextEdit::new(config.username.clone()),
            password: TextEdit::new(config.password.clone()),
        }
    }

    pub fn config(&self) -> ServerConfig {
        ServerConfig {
            url: self.url.text.trim().to_string(),
            username: self.user.text.trim().to_string(),
            password: self.password.text.clone(),
        }
    }

    fn clear(&mut self) {
        self.url = TextEdit::new("");
        self.user = TextEdit::new("");
        self.password = TextEdit::new("");
    }
}

pub struct S3Fields {
    pub endpoint: TextEdit,
    pub region: TextEdit,
    pub bucket: TextEdit,
    pub prefix: TextEdit,
    pub access_key: TextEdit,
    pub secret_key: TextEdit,
    pub session_token: TextEdit,
    pub addressing: S3Addressing,
}

impl S3Fields {
    fn new(config: &S3Config) -> Self {
        Self {
            endpoint: TextEdit::new(config.endpoint.clone()),
            region: TextEdit::new(config.region.clone()),
            bucket: TextEdit::new(config.bucket.clone()),
            prefix: TextEdit::new(config.prefix.clone()),
            access_key: TextEdit::new(config.access_key.clone()),
            secret_key: TextEdit::new(config.secret_key.clone()),
            session_token: TextEdit::new(config.session_token.clone()),
            addressing: config.addressing,
        }
    }

    pub fn config(&self) -> S3Config {
        S3Config {
            endpoint: self.endpoint.text.trim().to_string(),
            region: match self.region.text.trim().is_empty() {
                true => DEFAULT_S3_REGION.to_string(),
                false => self.region.text.trim().to_string(),
            },
            bucket: self.bucket.text.trim().to_string(),
            prefix: self.prefix.text.trim().to_string(),
            access_key: self.access_key.text.trim().to_string(),
            secret_key: self.secret_key.text.trim().to_string(),
            session_token: self.session_token.text.trim().to_string(),
            addressing: self.addressing,
        }
    }

    fn clear(&mut self) {
        self.endpoint = TextEdit::new("");
        self.region = TextEdit::new(DEFAULT_S3_REGION);
        self.bucket = TextEdit::new("");
        self.prefix = TextEdit::new("");
        self.access_key = TextEdit::new("");
        self.secret_key = TextEdit::new("");
        self.session_token = TextEdit::new("");
        self.addressing = S3Addressing::Auto;
    }
}

/// Source credentials, edited on the Sources page. Passwords live with the library,
/// which is owner-only.
pub struct RemoteForm {
    oauth: BTreeMap<Provider, OAuthFields>,
    pub server: HttpFields,
    pub opds: HttpFields,
    pub s3: S3Fields,
    pub folder_path: TextEdit,
    pub port: TextEdit,
}

impl RemoteForm {
    fn from_config(config: &RemoteConfig) -> Self {
        let mut oauth = BTreeMap::new();
        for provider in Provider::ALL.into_iter().filter(|p| p.is_oauth()) {
            let app = config.app(provider).cloned().unwrap_or_default();
            oauth.insert(provider, OAuthFields::new(&app));
        }

        Self {
            oauth,
            server: HttpFields::new(&config.server),
            opds: HttpFields::new(&config.opds),
            s3: S3Fields::new(&config.s3),
            folder_path: TextEdit::new(config.folder.path.clone()),
            port: TextEdit::new(config.port.to_string()),
        }
    }

    pub fn oauth(&self, provider: Provider) -> &OAuthFields {
        &self.oauth[&provider]
    }

    pub fn oauth_mut(&mut self, provider: Provider) -> &mut OAuthFields {
        self.oauth.get_mut(&provider).expect("known OAuth provider")
    }

    pub fn config(&self) -> RemoteConfig {
        let mut config = RemoteConfig {
            port: self.port.text.trim().parse().unwrap_or(DEFAULT_REMOTE_PORT),
            server: self.server.config(),
            opds: self.opds.config(),
            s3: self.s3.config(),
            folder: FolderConfig {
                path: self.folder_path.text.trim().to_string(),
            },
            ..RemoteConfig::default()
        };

        for provider in Provider::ALL.into_iter().filter(|p| p.is_oauth()) {
            let app = self.oauth(provider).app();
            match provider {
                Provider::Drive => config.drive = app,
                Provider::OneDrive => config.onedrive = app,
                Provider::Dropbox => config.dropbox = app,
                Provider::Box => config.box_app = app,
                Provider::Pcloud => config.pcloud = app,
                Provider::Yandex => config.yandex = app,
                _ => {}
            }
        }
        config
    }

    pub fn clear(&mut self, provider: Provider) {
        match provider {
            Provider::Server => self.server.clear(),
            Provider::Opds => self.opds.clear(),
            Provider::S3 => self.s3.clear(),
            Provider::Folder => self.folder_path = TextEdit::new(""),
            _ => self.oauth_mut(provider).clear(),
        }
    }
}

/// A folder being browsed, from the root down to the current level.
pub struct Browse {
    pub provider: Provider,
    pub levels: Vec<Folder>,
    pub entries: Vec<Entry>,
    pub busy: bool,
    pub error: Option<String>,
    pub downloading: Option<String>,
}

impl Browse {
    pub fn folder(&self) -> Option<&Folder> {
        self.levels.last()
    }
}

#[derive(Default)]
pub struct RemoteState {
    pub tokens: HashMap<Provider, Tokens>,
    pub signing_in: Option<Provider>,
    pub browse: Option<Browse>,
}

#[derive(Default)]
struct Jobs {
    import: Latest<Result<BookId, String>>,
    search: Latest<Result<Vec<Volume>, String>>,
    sync: Latest<Result<SyncResult, String>>,
    signin: Latest<Result<Tokens, String>>,
    download: Latest<Result<Vec<u8>, String>>,
    covers: Latest<Vec<CoverImage>>,
    remote_list: Latest<Result<RemoteList, String>>,
    remote_get: Latest<Result<RemoteGet, String>>,
    remote_signin: Latest<Result<(Provider, Tokens), String>>,
    define: Latest<Result<Definition, String>>,
}

pub struct State {
    pub root: PathBuf,
    pub store: Option<Store>,
    pub fatal: Option<String>,

    pub page: Page,
    pub filter: Filter,
    pub filter_text: TextEdit,
    pub search_text: TextEdit,
    pub detail: Option<BookId>,
    pub confirm_remove: Option<BookId>,
    pub reader: Option<Reader>,
    pub selection: Option<Selection>,
    pub note_edit: Option<NoteEdit>,
    pub dictionary_open: bool,
    pub dictionary_busy: bool,
    pub dictionary_entry: Option<Definition>,
    pub dictionary_error: Option<String>,
    pub dictionary_cache: HashMap<String, Definition>,

    pub settings: SettingsForm,
    pub google: GoogleState,
    pub remote_form: RemoteForm,
    pub remote: RemoteState,

    pub catalog: Vec<Volume>,
    pub search_busy: bool,
    pub search_error: Option<String>,

    pub cache: Option<ImageCache>,
    pub covers: HashMap<BookId, Image>,
    pub covers_ready: HashSet<BookId>,
    reader_ready: usize,

    pub toast: Option<(String, f64)>,
    pub import_busy: bool,
    pub sync_busy: bool,
    pub signin_busy: bool,
    pub download_busy: bool,
    pub downloading: Option<String>,
    pending_download: Option<BookId>,

    pub now: f64,
    pending_full_screen: Option<bool>,

    pub url_open: bool,
    pub url_text: TextEdit,
    pub url_busy: bool,

    jobs: Jobs,
}

impl State {
    pub fn bootstrap() -> Self {
        let root = env_path("THE_LAST_READER_HOME", "PLAYBOOKS_HOME")
            .unwrap_or_else(Store::bootstrap_root);
        let opened = match env_flag("THE_LAST_READER_DEMO", "PLAYBOOKS_DEMO") {
            true => crate::demo::seed(&root),
            false => Store::open(&root),
        };
        match opened {
            Ok(store) => Self::new(store),
            Err(error) => {
                let mut state = Self::blank(root);
                state.fatal = Some(error.to_string());
                state
            }
        }
    }

    fn blank(root: PathBuf) -> Self {
        let config = GoogleConfig::default();
        let dictionary = DictionaryConfig::default();
        let tokens = auth::TokenStore::new(&root).load();
        let remote_config = RemoteConfig::default();
        let remote_tokens = TokenVault::new(&root).load().into_iter().collect();
        Self {
            root,
            store: None,
            fatal: None,
            page: Page::Library,
            filter: Filter::All,
            filter_text: TextEdit::new(""),
            search_text: TextEdit::new(""),
            detail: None,
            confirm_remove: None,
            reader: None,
            selection: None,
            note_edit: None,
            dictionary_open: false,
            dictionary_busy: false,
            dictionary_entry: None,
            dictionary_error: None,
            dictionary_cache: HashMap::new(),
            settings: SettingsForm::from_config(&config, &dictionary),
            google: GoogleState {
                tokens,
                ..GoogleState::default()
            },
            remote_form: RemoteForm::from_config(&remote_config),
            remote: RemoteState {
                tokens: remote_tokens,
                ..RemoteState::default()
            },
            catalog: Vec::new(),
            search_busy: false,
            search_error: None,
            cache: None,
            covers: HashMap::new(),
            covers_ready: HashSet::new(),
            reader_ready: 0,
            toast: None,
            import_busy: false,
            sync_busy: false,
            signin_busy: false,
            download_busy: false,
            downloading: None,
            pending_download: None,
            now: 0.0,
            pending_full_screen: None,
            url_open: false,
            url_text: TextEdit::new(""),
            url_busy: false,
            jobs: Jobs::default(),
        }
    }

    pub fn new(store: Store) -> Self {
        let root = store.root().to_path_buf();
        let config = store.google_config().clone();
        let dictionary = store.dictionary_config().clone();
        let remote = store.remote_config().clone();
        let mut state = Self::blank(root);
        state.store = Some(store);
        state.settings = SettingsForm::from_config(&config, &dictionary);
        state.remote_form = RemoteForm::from_config(&remote);
        state
    }

    pub fn setup(&mut self, waker: Waker) {
        self.jobs.import.set_waker(waker.clone());
        self.jobs.search.set_waker(waker.clone());
        self.jobs.sync.set_waker(waker.clone());
        self.jobs.signin.set_waker(waker.clone());
        self.jobs.download.set_waker(waker.clone());
        self.jobs.covers.set_waker(waker.clone());
        self.jobs.remote_list.set_waker(waker.clone());
        self.jobs.remote_get.set_waker(waker.clone());
        self.jobs.remote_signin.set_waker(waker.clone());
        self.jobs.define.set_waker(waker.clone());
        self.cache = Some(ImageCache::new(waker));
    }

    pub fn books(&self) -> &[Book] {
        self.store
            .as_ref()
            .map(|store| store.books())
            .unwrap_or(&[])
    }

    pub fn prefs(&self) -> ReaderPrefs {
        self.store
            .as_ref()
            .map(|store| store.prefs().clone())
            .unwrap_or_default()
    }

    pub fn book(&self, id: &BookId) -> Option<&Book> {
        self.store.as_ref()?.book(id)
    }

    pub fn finished_count(&self) -> usize {
        self.store
            .as_ref()
            .map(|store| store.library().finished_count())
            .unwrap_or(0)
    }

    pub fn has_api_key(&self) -> bool {
        self.store
            .as_ref()
            .is_some_and(|store| !store.google_config().api_key.trim().is_empty())
    }

    pub fn progress(&self, id: &BookId) -> the_last_reader_core::model::Progress {
        self.store
            .as_ref()
            .map(|store| store.progress(id))
            .unwrap_or_default()
    }

    /// Books matching the header filter and its typed text, newest first.
    pub fn visible_books(&self) -> Vec<&Book> {
        let needle = self.filter_text.text.trim().to_lowercase();
        let mut books: Vec<&Book> = self
            .books()
            .iter()
            .filter(|book| match self.filter {
                Filter::All => true,
                Filter::Reading => {
                    let progress = self.progress(&book.id);
                    progress.percent > 0.0 && !progress.finished
                }
                Filter::Finished => self.progress(&book.id).finished,
                Filter::Downloads => book.is_downloaded(),
            })
            .filter(|book| {
                needle.is_empty()
                    || book.title.to_lowercase().contains(&needle)
                    || book
                        .authors
                        .iter()
                        .any(|author| author.to_lowercase().contains(&needle))
            })
            .collect();
        books.sort_by_key(|book| std::cmp::Reverse(book.opened_at.unwrap_or(book.added_at)));
        books
    }

    pub fn continue_reading(&self) -> Option<Book> {
        self.store.as_ref()?.library().continue_reading().cloned()
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), self.now + TOAST_SECS));
    }

    pub fn retry(&mut self) {
        self.fatal = None;
        match Store::open(&self.root) {
            Ok(store) => self.store = Some(store),
            Err(error) => self.fatal = Some(error.to_string()),
        }
    }

    pub fn reload(&mut self) {
        match Store::open(&self.root) {
            Ok(store) => self.store = Some(store),
            Err(error) => {
                self.fatal = Some(error.to_string());
                self.store = None;
            }
        }
    }

    /// All book covers become image handles; decoding runs off thread.
    fn load_covers(&mut self) -> bool {
        let Some(cache) = &self.cache else {
            return false;
        };
        let Some(store) = &self.store else {
            return false;
        };
        let missing: Vec<(BookId, PathBuf)> = store
            .books()
            .iter()
            .filter(|book| !self.covers.contains_key(&book.id))
            .filter_map(|book| store.cover_path(book).map(|path| (book.id.clone(), path)))
            .filter(|(_, path)| path.exists())
            .collect();

        for (id, path) in missing {
            let image = cache.file(path, theme::COVER_W, COVER_SCALE);
            self.covers.insert(id, image);
        }

        let mut changed = false;
        for (id, image) in &self.covers {
            if image.size().is_some() && self.covers_ready.insert(id.clone()) {
                changed = true;
            }
        }
        changed
    }

    /// Chapter images are extracted on first sight; the cache deduplicates by content.
    fn load_reader_images(&mut self) -> bool {
        let Some(cache) = &self.cache else {
            return false;
        };
        let Some(reader) = &mut self.reader else {
            return false;
        };

        let wanted: Vec<String> = reader
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Image { href, .. } if !reader.images.contains_key(href) => {
                    Some(href.clone())
                }
                _ => None,
            })
            .collect();

        for href in wanted {
            let Ok(bytes) = reader.epub.resource(&href) else {
                continue;
            };
            let Some(path) = cache_path(&self.root, &reader.book, &href) else {
                continue;
            };
            let image = match std::fs::write(&path, bytes) {
                Ok(()) => cache.file(&path, READER_IMAGE_WIDTH, COVER_SCALE),
                Err(_) => continue,
            };
            reader.images.insert(href, image);
        }

        let ready = reader
            .images
            .values()
            .filter(|image| image.size().is_some())
            .count();
        if ready != self.reader_ready {
            self.reader_ready = ready;
            return true;
        }
        false
    }

    // --- Library actions -----------------------------------------------------

    pub fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
    }

    pub fn open_detail(&mut self, id: BookId) {
        self.detail = Some(id);
    }

    pub fn close_detail(&mut self) {
        self.detail = None;
    }

    pub fn open_reader(&mut self, id: BookId) {
        let Some(store) = &self.store else {
            return;
        };
        let Some(book) = store.book(&id).cloned() else {
            return;
        };
        if book.drm {
            self.toast("This copy is DRM-locked. Open it in Play Books.");
            return;
        }
        let Some(path) = store.file_path(&book) else {
            self.toast("Download or import this book first.");
            return;
        };

        let epub = match Epub::open(&path) {
            Ok(epub) => epub,
            Err(error) => {
                self.toast(format!("Could not open book: {error}"));
                return;
            }
        };
        let chapters = epub.chapters();
        if chapters.is_empty() {
            self.toast("This book has no readable chapters.");
            return;
        }

        let progress = store.progress(&id);
        let index = progress.location.chapter.min(chapters.len() - 1);
        let blocks = match epub.chapter(index) {
            Ok(chapter) => chapter.blocks,
            Err(error) => {
                self.toast(format!("Could not read chapter: {error}"));
                return;
            }
        };

        let _ = self.store.as_mut().map(|store| store.mark_opened(&id));
        if self.prefs().auto_full_screen {
            self.pending_full_screen = Some(true);
        }
        self.reader_ready = 0;
        self.selection = None;
        self.note_edit = None;
        self.dictionary_open = false;
        self.reader = Some(Reader {
            book: id,
            title: book.title,
            epub,
            chapters,
            index,
            blocks,
            scroll: Live::new([0.0, 0.0]),
            pending: Some(progress.location.fraction),
            images: HashMap::new(),
            toc_open: false,
            notes_open: false,
            prefs_open: false,
            saved_at: self.now,
        });
        self.detail = None;
        self.page = Page::Library;
    }

    pub fn close_reader(&mut self) {
        self.save_reader(SaveMode::Force);
        self.reader = None;
        self.selection = None;
        self.note_edit = None;
        self.dictionary_open = false;
        self.pending_full_screen = Some(false);
    }

    /// Persists the reader position. Returns true when a write happened.
    pub fn save_reader(&mut self, mode: SaveMode) -> bool {
        let now = self.now;
        let (Some(store), Some(reader)) = (&mut self.store, &mut self.reader) else {
            return false;
        };
        if mode == SaveMode::Auto && (now - reader.saved_at) < AUTOSAVE_SECS {
            return false;
        }

        let fraction = reader.fraction();
        let percent = percent_through(reader.index, fraction, reader.chapters.len());
        let location = Location {
            chapter: reader.index,
            fraction,
        };
        reader.saved_at = now;
        let _ = store.save_progress(&reader.book, location, percent);
        true
    }

    pub fn reader_next(&mut self) {
        let Some(reader) = &self.reader else {
            return;
        };
        let next = reader.index + 1;
        let last = reader.chapters.len();
        if next >= last {
            if let Some(reader) = &mut self.reader {
                reader.index = last.saturating_sub(1);
            }
            self.finish_book();
            return;
        }
        self.reader_goto(next);
    }

    pub fn reader_prev(&mut self) {
        let Some(reader) = &self.reader else {
            return;
        };
        if reader.index == 0 {
            return;
        }
        self.reader_goto(reader.index - 1);
    }

    pub fn reader_goto(&mut self, index: usize) {
        self.save_reader(SaveMode::Force);
        let Some(reader) = &mut self.reader else {
            return;
        };
        if index >= reader.chapters.len() {
            return;
        }
        let blocks = match reader.epub.chapter(index) {
            Ok(chapter) => chapter.blocks,
            Err(error) => {
                let message = format!("Could not read chapter: {error}");
                self.toast(message);
                return;
            }
        };
        reader.index = index;
        reader.blocks = blocks;
        reader.images.clear();
        reader.pending = Some(0.0);
        reader.scroll.set([0.0, 0.0]);
        reader.toc_open = false;
        self.selection = None;
        self.note_edit = None;
        self.reader_ready = 0;

        let percent = percent_through(index, 0.0, reader.chapters.len());
        let book = reader.book.clone();
        if let Some(store) = &mut self.store {
            let _ = store.save_progress(
                &book,
                Location {
                    chapter: index,
                    fraction: 0.0,
                },
                percent,
            );
        }
    }

    fn finish_book(&mut self) {
        let Some(reader) = &self.reader else {
            return;
        };
        let (book, chapter) = (reader.book.clone(), reader.index);
        if let Some(store) = &mut self.store {
            let _ = store.save_progress(
                &book,
                Location {
                    chapter,
                    fraction: 1.0,
                },
                100.0,
            );
        }
        self.toast("Finished. Nicely read.");
    }

    pub fn reader_percent(&self) -> f32 {
        let Some(reader) = &self.reader else {
            return 0.0;
        };
        if self.progress(&reader.book).finished {
            return 100.0;
        }
        percent_through(reader.index, reader.fraction(), reader.chapters.len())
    }

    pub fn jump_to_chapter(&mut self, index: usize) {
        self.reader_goto(index);
    }

    /// Highlights for the open book, in creation order.
    pub fn highlights(&self) -> &[Highlight] {
        let (Some(reader), Some(store)) = (&self.reader, &self.store) else {
            return &[];
        };
        store.highlights(&reader.book)
    }

    /// Rebuilds the live selection when Rune reports a change. Dragging hides the toolbar
    /// until the press releases.
    pub fn selection_changed(&mut self, change: &SelectionChange) {
        let chapter = match (&change.dragging(), &self.reader) {
            (false, Some(reader)) => reader.index,
            _ => {
                self.selection = None;
                return;
            }
        };
        self.selection = change
            .selection()
            .and_then(|selection| Selection::from_rune(selection, chapter));
    }

    pub fn highlight_selection(&mut self, color: HighlightColor, tx: &mut Tx) {
        let _ = self.save_selection(color);
        tx.clear_text_selection();
        self.selection = None;
    }

    pub fn note_selection(&mut self, tx: &mut Tx) {
        let index = self.save_selection(HighlightColor::Gold);
        tx.clear_text_selection();
        self.selection = None;
        if let Some(index) = index {
            self.open_note(index);
        }
    }

    /// Turns the live selection into one highlight per block. Returns the first new index.
    fn save_selection(&mut self, color: HighlightColor) -> Option<usize> {
        let selection = self.selection.take()?;
        let (book, chapter) = {
            let reader = self.reader.as_ref()?;
            (reader.book.clone(), reader.index)
        };
        if selection.chapter != chapter {
            return None;
        }

        let highlights = {
            let reader = self.reader.as_ref()?;
            selection
                .pieces
                .into_iter()
                .filter_map(|piece| {
                    let block = reader.blocks.get(piece.block)?;
                    let text = block.text().get(piece.start..piece.end)?;
                    if text.trim().is_empty() {
                        return None;
                    }
                    Some(Highlight {
                        chapter,
                        block: piece.block,
                        start: piece.start,
                        end: piece.end,
                        text: text.to_string(),
                        note: String::new(),
                        color,
                        created_at: now_secs(),
                    })
                })
                .collect::<Vec<_>>()
        };

        if highlights.is_empty() {
            return None;
        }
        let result = self.store.as_mut()?.add_highlights(&book, highlights);
        match result {
            Ok(first) => first,
            Err(error) => {
                self.toast(format!("Could not save highlight: {error}"));
                None
            }
        }
    }

    pub fn remove_highlight(&mut self, index: usize) {
        let Some(book) = self.reader.as_ref().map(|reader| reader.book.clone()) else {
            return;
        };
        let Some(store) = &mut self.store else {
            return;
        };
        match store.remove_highlight(&book, index) {
            Ok(true) => {
                self.note_edit = None;
                self.toast("Highlight removed.");
            }
            Ok(false) => {}
            Err(error) => self.toast(format!("Could not remove highlight: {error}")),
        }
    }

    pub fn open_note(&mut self, index: usize) {
        let Some(reader) = &self.reader else {
            return;
        };
        let Some(highlight) = self
            .store
            .as_ref()
            .and_then(|store| store.highlights(&reader.book).get(index))
        else {
            return;
        };
        self.note_edit = Some(NoteEdit {
            index,
            chapter: highlight.chapter,
            excerpt: highlight.text.clone(),
            draft: TextEdit::new(highlight.note.clone()),
        });
        self.dictionary_open = false;
    }

    pub fn close_note(&mut self) {
        self.note_edit = None;
    }

    pub fn save_note(&mut self) {
        let Some(edit) = self.note_edit.take() else {
            return;
        };
        let note = edit.draft.text.trim().to_string();
        let Some(book) = self.reader.as_ref().map(|reader| reader.book.clone()) else {
            return;
        };
        let Some(store) = &mut self.store else {
            return;
        };
        match store.set_highlight_note(&book, edit.index, note) {
            Ok(true) => self.toast("Note saved."),
            Ok(false) => {}
            Err(error) => self.toast(format!("Could not save note: {error}")),
        }
    }

    /// Jumps to a highlight's chapter and scrolls to its block.
    pub fn jump_to_highlight(&mut self, index: usize) {
        let Some(reader) = &self.reader else {
            return;
        };
        let Some(highlight) = self
            .store
            .as_ref()
            .and_then(|store| store.highlights(&reader.book).get(index))
            .cloned()
        else {
            return;
        };
        let blocks = reader.blocks.len().max(1);
        self.reader_goto(highlight.chapter);

        if let Some(reader) = &mut self.reader {
            let fraction = (highlight.block as f32 / blocks as f32).clamp(0.0, 1.0);
            reader.notes_open = true;
            reader.pending = Some(fraction);
            reader.scroll.set([0.0, 0.0]);
        }
    }

    pub fn toggle_notes(&mut self) {
        if let Some(reader) = &mut self.reader {
            reader.notes_open = !reader.notes_open;
            reader.toc_open = false;
            reader.prefs_open = false;
        }
    }

    pub fn dictionary_config(&self) -> DictionaryConfig {
        self.settings.dictionary_config()
    }

    /// Defines the first word of the live selection.
    pub fn define_selection(&mut self, tx: &mut Tx) {
        let Some(selection) = self.selection.take() else {
            self.toast("Select a word to define.");
            return;
        };
        tx.clear_text_selection();
        self.define_word(&selection.text());
    }

    fn define_word(&mut self, text: &str) {
        let Some(word) = dictionary::word_of(text) else {
            self.toast("Select a word to define.");
            return;
        };

        self.dictionary_open = true;
        self.dictionary_error = None;

        if let Some(definition) = self.dictionary_cache.get(&word).cloned() {
            self.dictionary_busy = false;
            self.dictionary_entry = Some(definition);
            return;
        }

        self.dictionary_busy = true;
        self.dictionary_entry = None;
        let key = self.dictionary_config().merriam_key;
        self.jobs.define.request((word, key), |(word, key)| {
            dictionary::lookup(&Net::new(), &word, &key).map_err(|error| error.to_string())
        });
    }

    pub fn close_dictionary(&mut self) {
        self.dictionary_open = false;
        self.dictionary_error = None;
    }

    pub fn set_font_size(&mut self, delta: f32) {
        let mut prefs = self.prefs();
        prefs.font_size = (prefs.font_size + delta).clamp(
            the_last_reader_core::model::MIN_FONT_SIZE,
            the_last_reader_core::model::MAX_FONT_SIZE,
        );
        self.save_prefs(prefs);
    }

    pub fn set_reading_theme(&mut self, theme: the_last_reader_core::model::ReaderTheme) {
        let mut prefs = self.prefs();
        prefs.theme = theme;
        self.save_prefs(prefs);
    }

    pub fn set_line_height(&mut self, line_height: f32) {
        let mut prefs = self.prefs();
        prefs.line_height = line_height;
        self.save_prefs(prefs);
    }

    pub fn set_auto_full_screen(&mut self, on: bool) {
        let mut prefs = self.prefs();
        prefs.auto_full_screen = on;
        self.save_prefs(prefs);
    }

    /// App-level dimming. A normal press is five points, ⌘ is one. At the floor, one more
    /// press takes the rest.
    pub fn adjust_brightness(&mut self, delta: f32) {
        let mut prefs = self.prefs();
        let current = prefs.brightness;
        let step = match current <= the_last_reader_core::model::BRIGHTNESS_FLOOR && delta < 0.0 {
            true => -the_last_reader_core::model::BRIGHTNESS_FLOOR,
            false => delta,
        };
        prefs.brightness = (current + step).clamp(
            the_last_reader_core::model::MIN_BRIGHTNESS,
            the_last_reader_core::model::MAX_BRIGHTNESS,
        );
        self.save_prefs(prefs);
    }

    pub fn brightness(&self) -> f32 {
        self.prefs().brightness
    }

    pub fn open_url_dialog(&mut self) {
        self.url_open = true;
        self.url_busy = false;
    }

    pub fn close_url_dialog(&mut self) {
        self.url_open = false;
    }

    pub fn import_url(&mut self) {
        let url = self.url_text.text.trim().to_string();
        if url.is_empty() {
            return;
        }
        self.url_busy = true;
        self.start_import(ImportInput::Url(url));
    }

    fn save_prefs(&mut self, prefs: ReaderPrefs) {
        if let Some(store) = &mut self.store {
            let _ = store.set_prefs(prefs);
        }
    }

    pub fn ask_remove(&mut self, id: BookId) {
        self.confirm_remove = Some(id);
    }

    pub fn cancel_remove(&mut self) {
        self.confirm_remove = None;
    }

    pub fn remove_book(&mut self, id: BookId) {
        if let Some(store) = &mut self.store {
            let _ = store.remove(&id);
        }
        self.covers.remove(&id);
        self.covers_ready.remove(&id);
        self.detail = None;
        self.confirm_remove = None;
        self.toast("Removed from library.");
    }

    // --- Import, search, Google ---------------------------------------------

    pub fn import_path(&mut self, path: PathBuf) {
        self.start_import(ImportInput::Path(path));
    }

    pub fn import_sample(&mut self) {
        self.start_import(ImportInput::Bytes(crate::demo::SAMPLE.to_vec()));
    }

    fn start_import(&mut self, input: ImportInput) {
        self.import_busy = true;
        let root = self.root.clone();
        self.jobs.import.request((root, input), |(root, input)| {
            let mut store = Store::open(root).map_err(|error| error.to_string())?;
            let imported = match input {
                ImportInput::Path(path) => store.import_epub(path),
                ImportInput::Bytes(bytes) => store.import_bytes(bytes),
                ImportInput::Url(url) => {
                    let bytes = Net::new()
                        .get(&url, None)
                        .map_err(|error| error.to_string())?;
                    let epub = match bytes.starts_with(b"PK") {
                        true => bytes,
                        false => the_last_reader_core::html_import::epub_from_html(
                            &String::from_utf8_lossy(&bytes),
                            &url,
                        )
                        .map_err(|error| error.to_string())?,
                    };
                    store.import_bytes(epub)
                }
            };
            imported
                .map(|imported| imported.id)
                .map_err(|error| error.to_string())
        });
    }

    pub fn search_google(&mut self) {
        let query = self.search_text.text.trim().to_string();
        if query.is_empty() {
            return;
        }

        let api_key = self
            .store
            .as_ref()
            .map(|store| store.google_config().api_key.clone())
            .unwrap_or_default();
        self.search_busy = true;
        self.search_error = None;
        self.jobs
            .search
            .request((api_key, query), |(api_key, query)| {
                books_api::Client::new(Net::new(), api_key)
                    .search(&query)
                    .map_err(|error| error.to_string())
            });
    }

    pub fn add_catalog(&mut self, volume: &Volume) {
        let Some(store) = &mut self.store else {
            return;
        };
        let added = store.upsert_catalog(&volume.id, volume.draft());
        match added {
            Ok(id) => {
                self.toast("Added to library.");
                self.start_cover(id, volume.thumbnail.clone());
            }
            Err(error) => self.toast(format!("Could not add book: {error}")),
        }
    }

    pub fn download_catalog(&mut self, volume: &Volume) {
        let Some(url) = volume.epub_download.clone() else {
            self.toast("Google offers no readable EPUB for this title.");
            return;
        };
        let Some(store) = &mut self.store else {
            return;
        };
        let id = match store.upsert_catalog(&volume.id, volume.draft()) {
            Ok(id) => id,
            Err(error) => {
                self.toast(format!("Could not add book: {error}"));
                return;
            }
        };

        self.start_cover(id.clone(), volume.thumbnail.clone());
        self.download_busy = true;
        self.downloading = Some(volume.id.clone());
        self.pending_download = Some(id);
        self.jobs.download.request(url, |url| {
            books_api::Client::new(Net::new(), "")
                .download(&url)
                .map_err(|error| error.to_string())
        });
    }

    fn start_cover(&mut self, id: BookId, url: Option<String>) {
        let Some(url) = url else {
            return;
        };
        self.jobs
            .covers
            .request(vec![CoverRequest { id, url }], fetch_covers);
    }

    pub fn save_settings(&mut self) {
        let config = self.settings.config();
        let dictionary = self.settings.dictionary_config();
        if let Some(store) = &mut self.store {
            let _ = store.set_google_config(config);
            let _ = store.set_dictionary_config(dictionary);
        }
        self.toast("Settings saved.");
    }

    pub fn sign_in(&mut self) {
        if self.remote.signing_in.is_some() {
            self.toast("Finish the cloud sign-in first.");
            return;
        }
        let config = self.settings.config();
        if !config.is_configured() {
            self.toast("Add your Google client id and secret first.");
            return;
        }
        if let Some(store) = &mut self.store {
            let _ = store.set_google_config(config.clone());
        }
        self.signin_busy = true;
        self.jobs.signin.request(config, |config| {
            let (login, code) = auth::sign_in(&config).map_err(|error| error.to_string())?;
            let net = Net::new();
            auth::exchange(&net, &config, &login, &code).map_err(|error| error.to_string())
        });
    }

    pub fn sign_out(&mut self) {
        let _ = auth::TokenStore::new(&self.root).clear();
        self.google.tokens = None;
        self.google.shelves.clear();
        self.toast("Disconnected from Google.");
    }

    pub fn start_sync(&mut self) {
        let Some(tokens) = self.google.tokens.clone() else {
            self.toast("Connect Google first.");
            self.page = Page::Settings;
            return;
        };
        let config = self.settings.config();
        let api_key = config.api_key.clone();
        self.sync_busy = true;
        self.jobs
            .sync
            .request((config, tokens, api_key), |(config, tokens, api_key)| {
                sync_library(&config, tokens, &api_key)
            });
    }

    // --- Connected shelves --------------------------------------------------

    pub fn remote_config(&self) -> RemoteConfig {
        self.store
            .as_ref()
            .map(|store| store.remote_config().clone())
            .unwrap_or_else(|| self.remote_form.config())
    }

    pub fn save_remote_form(&mut self) {
        let config = self.remote_form.config();
        let saved = self
            .store
            .as_mut()
            .map(|store| store.set_remote_config(config));
        match saved {
            Some(Err(error)) => self.toast(format!("Could not save sources: {error}")),
            Some(Ok(())) => self.toast("Sources saved."),
            None => self.toast("Library is unavailable."),
        }
    }

    pub fn source_connected(&self, provider: Provider) -> bool {
        match provider.is_oauth() {
            true => self.remote.tokens.contains_key(&provider),
            false => self.remote_config().is_configured(provider),
        }
    }

    pub fn connected_sources(&self) -> usize {
        Provider::ALL
            .into_iter()
            .filter(|provider| self.source_connected(*provider))
            .count()
    }

    pub fn connect_source(&mut self, provider: Provider) {
        if !provider.is_oauth() {
            if let Some(store) = &mut self.store {
                let _ = store.set_remote_config(self.remote_form.config());
            }
            self.browse_source(provider);
            return;
        }
        if self.remote.signing_in.is_some() {
            return;
        }
        if self.signin_busy {
            self.toast("Finish the Google Books sign-in first.");
            return;
        }

        let config = self.remote_form.config();
        if !config.is_configured(provider) {
            self.toast(format!(
                "Add your {} app credentials first.",
                provider.name()
            ));
            return;
        }
        if let Some(store) = &mut self.store {
            let _ = store.set_remote_config(config.clone());
        }
        if self.remote.tokens.contains_key(&provider) {
            self.browse_source(provider);
            return;
        }

        self.remote.signing_in = Some(provider);
        self.jobs
            .remote_signin
            .request((provider, config), |(provider, config)| {
                let app = config
                    .app(provider)
                    .cloned()
                    .ok_or_else(|| format!("{} needs no OAuth", provider.name()))?;
                let (login, callback) = oauth::sign_in(provider, &app, config.port)
                    .map_err(|error| error.to_string())?;
                let wire = remote::Net::new();
                oauth::exchange(&wire, provider, &app, &login, &callback)
                    .map(|tokens| (provider, tokens))
                    .map_err(|error| error.to_string())
            });
    }

    pub fn disconnect_source(&mut self, provider: Provider) {
        let _ = TokenVault::new(&self.root).clear(provider);
        self.remote.tokens.remove(&provider);

        if !provider.is_oauth() {
            self.remote_form.clear(provider);
            if let Some(store) = &mut self.store {
                let _ = store.set_remote_config(self.remote_form.config());
            }
        }
        if self
            .remote
            .browse
            .as_ref()
            .is_some_and(|browse| browse.provider == provider)
        {
            self.remote.browse = None;
        }
        self.toast(match provider {
            Provider::Server => "Server folder removed.".to_string(),
            Provider::Opds => "Catalog removed.".to_string(),
            Provider::S3 => "S3 storage removed.".to_string(),
            Provider::Folder => "Local folder removed.".to_string(),
            cloud => format!("Disconnected {}.", cloud.name()),
        });
    }

    pub fn browse_source(&mut self, provider: Provider) {
        let config = self.remote_form.config();
        if let Some(store) = &mut self.store {
            let _ = store.set_remote_config(config.clone());
        }

        if !config.is_configured(provider) {
            self.toast(format!("Add your {} settings first.", provider.name()));
            return;
        }
        if provider.is_oauth() && !self.remote.tokens.contains_key(&provider) {
            self.toast(format!("Connect {} first.", provider.name()));
            return;
        }

        let root = match Folder::root(provider, &config) {
            Ok(root) => root,
            Err(error) => {
                self.toast(error.to_string());
                return;
            }
        };

        self.remote.browse = Some(Browse {
            provider,
            levels: vec![root],
            entries: Vec::new(),
            busy: true,
            error: None,
            downloading: None,
        });
        self.start_remote_list();
    }

    pub fn browse_open(&mut self, entry: Entry) {
        let Some(browse) = &self.remote.browse else {
            return;
        };
        if browse.busy || browse.downloading.is_some() {
            return;
        }
        if entry.folder {
            if let Some(browse) = &mut self.remote.browse {
                browse.levels.push(Folder {
                    id: entry.id,
                    name: entry.name,
                });
                browse.entries.clear();
            }
            self.start_remote_list();
            return;
        }
        if !entry.is_epub() {
            self.toast("Only EPUBs open in this reader.");
            return;
        }
        self.start_remote_download(entry);
    }

    pub fn browse_up(&mut self) {
        let Some(browse) = &mut self.remote.browse else {
            return;
        };
        if browse.levels.len() <= 1 {
            self.close_browse();
            return;
        }
        browse.levels.pop();
        browse.entries.clear();
        self.start_remote_list();
    }

    pub fn browse_level(&mut self, index: usize) {
        let Some(browse) = &mut self.remote.browse else {
            return;
        };
        if index >= browse.levels.len() || index + 1 == browse.levels.len() {
            return;
        }
        browse.levels.truncate(index + 1);
        browse.entries.clear();
        self.start_remote_list();
    }

    pub fn close_browse(&mut self) {
        self.remote.browse = None;
    }

    pub fn retry_browse(&mut self) {
        self.start_remote_list();
    }

    /// Fills the browser with sample rows for headless renders. No network.
    pub fn preview_browse(&mut self) {
        self.page = Page::Sources;
        self.remote.browse = Some(Browse {
            provider: Provider::Drive,
            levels: vec![Folder {
                id: "preview".into(),
                name: "My Drive".into(),
            }],
            entries: vec![
                Entry {
                    id: "folders".into(),
                    name: "Novels".into(),
                    folder: true,
                    size: None,
                    modified: None,
                    link: None,
                },
                Entry {
                    id: "plays".into(),
                    name: "Plays".into(),
                    folder: true,
                    size: None,
                    modified: None,
                    link: None,
                },
                Entry {
                    id: "idiot".into(),
                    name: "The Idiot.epub".into(),
                    folder: false,
                    size: Some(2_408_448),
                    modified: Some("2 Jan 2026".into()),
                    link: None,
                },
                Entry {
                    id: "meditations".into(),
                    name: "Meditations.epub".into(),
                    folder: false,
                    size: Some(1_048_576),
                    modified: Some("28 Dec 2025".into()),
                    link: None,
                },
                Entry {
                    id: "night".into(),
                    name: "Night Train.epub".into(),
                    folder: false,
                    size: Some(684_032),
                    modified: Some("14 Nov 2025".into()),
                    link: None,
                },
            ],
            busy: false,
            error: None,
            downloading: None,
        });
    }

    fn start_remote_list(&mut self) {
        let Some(browse) = &mut self.remote.browse else {
            return;
        };
        let Some(folder) = browse.folder().cloned() else {
            return;
        };
        let provider = browse.provider;
        let token = self.remote.tokens.get(&provider).cloned();
        if provider.is_oauth() && token.is_none() {
            browse.busy = false;
            browse.error = Some(format!("Connect {} first.", provider.name()));
            return;
        }

        browse.busy = true;
        browse.error = None;
        let config = self.remote_config();
        self.jobs.remote_list.request(
            (folder, config, provider, token),
            |(folder, config, provider, token)| {
                let wire = remote::Net::new();
                let tokens = refresh_remote(&wire, provider, &config, token)?;
                let listing = remote::list(&wire, provider, tokens.as_ref(), &config, &folder)
                    .map_err(|error| error.to_string())?;
                Ok(RemoteList {
                    provider,
                    listing,
                    tokens,
                })
            },
        );
    }

    fn start_remote_download(&mut self, entry: Entry) {
        let Some(browse) = &mut self.remote.browse else {
            return;
        };
        let provider = browse.provider;
        let token = self.remote.tokens.get(&provider).cloned();
        if provider.is_oauth() && token.is_none() {
            browse.error = Some(format!("Connect {} first.", provider.name()));
            return;
        }

        browse.downloading = Some(entry.name.clone());
        browse.error = None;
        let root = self.root.clone();
        let config = self.remote_config();
        self.jobs.remote_get.request(
            (root, config, provider, token, entry),
            |(root, config, provider, token, entry)| {
                let wire = remote::Net::new();
                let tokens = refresh_remote(&wire, provider, &config, token)?;
                let bytes = remote::download(&wire, provider, tokens.as_ref(), &config, &entry)
                    .map_err(|error| error.to_string())?;
                let mut store = Store::open(root).map_err(|error| error.to_string())?;
                let imported = store
                    .import_bytes(bytes)
                    .map_err(|error| error.to_string())?;
                Ok(RemoteGet {
                    imported,
                    tokens,
                    provider,
                })
            },
        );
    }

    pub fn local_covers_for(&self, id: &BookId) -> Option<&Image> {
        self.covers.get(id)
    }

    pub fn has_google(&self, volume_id: &str) -> bool {
        self.books()
            .iter()
            .any(|book| book.google_id.as_deref() == Some(volume_id))
    }

    pub fn set_page(&mut self, page: Page) {
        self.page = page;
    }
}

fn env_path(primary: &str, legacy: &str) -> Option<PathBuf> {
    std::env::var_os(primary)
        .or_else(|| std::env::var_os(legacy))
        .map(PathBuf::from)
}

fn env_flag(primary: &str, legacy: &str) -> bool {
    std::env::var_os(primary)
        .or_else(|| std::env::var_os(legacy))
        .is_some()
}

/// Whole-book percent for a chapter and fraction.
pub fn percent_through(chapter: usize, fraction: f32, total: usize) -> f32 {
    if total == 0 {
        return 0.0;
    }
    if chapter + 1 == total && fraction >= 0.985 {
        return 100.0;
    }
    ((chapter as f32 + fraction.clamp(0.0, 1.0)) / total as f32 * 100.0).clamp(0.0, 99.0)
}

// --- Background work --------------------------------------------------------

struct SyncResult {
    tokens: Tokens,
    volumes: Vec<Volume>,
    shelves: usize,
}

struct RemoteList {
    provider: Provider,
    listing: Listing,
    tokens: Option<Tokens>,
}

struct RemoteGet {
    imported: Imported,
    tokens: Option<Tokens>,
    provider: Provider,
}

fn refresh_remote(
    wire: &remote::Net,
    provider: Provider,
    config: &RemoteConfig,
    token: Option<Tokens>,
) -> Result<Option<Tokens>, String> {
    if !provider.is_oauth() {
        return Ok(None);
    }

    let tokens = token.ok_or_else(|| format!("Connect {} first.", provider.name()))?;
    remote::fresh(wire, provider, config, tokens)
        .map(Some)
        .map_err(|error| error.to_string())
}

struct CoverRequest {
    id: BookId,
    url: String,
}

struct CoverImage {
    id: BookId,
    bytes: Vec<u8>,
}

enum ImportInput {
    Path(PathBuf),
    Bytes(Vec<u8>),
    Url(String),
}

fn sync_library(
    config: &GoogleConfig,
    tokens: Tokens,
    api_key: &str,
) -> Result<SyncResult, String> {
    let net = Net::new();
    let tokens = if tokens.is_valid(the_last_reader_core::model::now_secs()) {
        tokens
    } else if tokens.can_refresh() {
        auth::refresh(&net, config, &tokens).map_err(|error| error.to_string())?
    } else {
        return Err("Google session expired. Sign in again.".into());
    };

    let client = books_api::Client::new(net, api_key);
    let fetched = client
        .library(&tokens.access_token)
        .map_err(|error| error.to_string())?;
    if fetched.shelves.is_empty() {
        return Err("Google returned no shelves. Check the books scope and API key.".into());
    }

    Ok(SyncResult {
        tokens,
        volumes: fetched.volumes,
        shelves: fetched.shelves.len(),
    })
}

fn fetch_covers(requests: Vec<CoverRequest>) -> Vec<CoverImage> {
    const MAX_COVERS: usize = 60;
    let net = Net::new();
    requests
        .into_iter()
        .take(MAX_COVERS)
        .filter_map(|request| {
            let bytes = net.get(&request.url, None).ok()?;
            (bytes.len() > 512).then_some(CoverImage {
                id: request.id,
                bytes,
            })
        })
        .collect()
}

/// Folds finished jobs into state. Runs before input routing each frame.
pub fn poll(state: &mut State, now: f64, tx: &mut Tx) -> bool {
    state.now = now;
    let mut changed = false;

    if let Some(result) = state.jobs.signin.take() {
        state.signin_busy = false;
        changed = true;
        match result {
            Ok(tokens) => {
                let _ = auth::TokenStore::new(&state.root).save(&tokens);
                state.google.tokens = Some(tokens);
                state.toast("Connected to Google.");
                state.start_sync();
            }
            Err(error) => state.toast(error),
        }
    }

    if let Some(result) = state.jobs.remote_signin.take() {
        state.remote.signing_in = None;
        changed = true;
        match result {
            Ok((provider, tokens)) => {
                let _ = TokenVault::new(&state.root).save(provider, &tokens);
                state.remote.tokens.insert(provider, tokens);
                state.toast(format!("Connected {}.", provider.name()));
                state.browse_source(provider);
            }
            Err(error) => state.toast(error),
        }
    }

    if let Some(result) = state.jobs.remote_list.take() {
        changed = true;
        if let Ok(list) = &result
            && let Some(tokens) = &list.tokens
        {
            let _ = TokenVault::new(&state.root).save(list.provider, tokens);
            state.remote.tokens.insert(list.provider, tokens.clone());
        }
        if let Some(browse) = &mut state.remote.browse {
            browse.busy = false;
            match result {
                Ok(list) => {
                    browse.entries = list.listing.entries;
                    browse.error = None;
                }
                Err(error) => browse.error = Some(error),
            }
        }
    }

    if let Some(result) = state.jobs.remote_get.take() {
        changed = true;
        if let Some(browse) = &mut state.remote.browse {
            browse.downloading = None;
            if let Err(error) = &result {
                browse.error = Some(error.clone());
            }
        }
        match result {
            Ok(get) => {
                if let Some(tokens) = &get.tokens {
                    let _ = TokenVault::new(&state.root).save(get.provider, tokens);
                    state.remote.tokens.insert(get.provider, tokens.clone());
                }
                state.reload();
                state.detail = Some(get.imported.id);
                state.covers.clear();
                state.covers_ready.clear();
                state.toast(match get.imported.added {
                    true => "Added to your library.",
                    false => "Already in your library.",
                });
            }
            Err(error) => state.toast(format!("Download failed: {error}")),
        }
    }

    if let Some(result) = state.jobs.search.take() {
        state.search_busy = false;
        changed = true;
        match result {
            Ok(volumes) => {
                state.catalog = volumes;
                state.search_error = None;
            }
            Err(error) => {
                state.search_error = Some(error.clone());
                state.toast(error);
            }
        }
    }

    if let Some(result) = state.jobs.define.take() {
        state.dictionary_busy = false;
        changed = true;
        match result {
            Ok(definition) => {
                if let Some(word) = dictionary::word_of(&definition.word) {
                    state.dictionary_cache.insert(word, definition.clone());
                }
                state.dictionary_entry = Some(definition);
                state.dictionary_error = None;
            }
            Err(error) => state.dictionary_error = Some(error),
        }
    }

    if let Some(result) = state.jobs.sync.take() {
        state.sync_busy = false;
        changed = true;
        match result {
            Ok(sync) => {
                let _ = auth::TokenStore::new(&state.root).save(&sync.tokens);
                state.google.tokens = Some(sync.tokens);
                state.google.shelves = Vec::new();
                state.google.last_sync = Some(format!("{} shelves", sync.shelves));

                let mut covers = Vec::new();
                let mut added = 0;
                if let Some(store) = &mut state.store {
                    for volume in &sync.volumes {
                        let Ok(id) = store.upsert_catalog(&volume.id, volume.draft()) else {
                            continue;
                        };
                        added += 1;
                        if let Some(url) = &volume.thumbnail {
                            covers.push(CoverRequest {
                                id,
                                url: url.clone(),
                            });
                        }
                    }
                }

                if !covers.is_empty() {
                    state.jobs.covers.request(covers, fetch_covers);
                }
                state.toast(format!("Synced {added} books."));
            }
            Err(error) => state.toast(error),
        }
    }

    if let Some(result) = state.jobs.import.take() {
        state.import_busy = false;
        state.url_busy = false;
        changed = true;
        match result {
            Ok(id) => {
                state.reload();
                state.detail = Some(id);
                state.url_open = false;
                state.covers.clear();
                state.covers_ready.clear();
                state.toast("Book imported.");
            }
            Err(error) => state.toast(format!("Import failed: {error}")),
        }
    }

    if let Some(result) = state.jobs.download.take() {
        state.download_busy = false;
        state.downloading = None;
        changed = true;
        let target = state.pending_download.take();
        match (result, target) {
            (Ok(bytes), Some(id)) => match state
                .store
                .as_mut()
                .map(|store| store.attach_file(&id, bytes))
            {
                Some(Ok(id)) => {
                    state.detail = Some(id);
                    state.toast("Downloaded. Ready to read.");
                }
                Some(Err(error)) => state.toast(format!("Could not attach EPUB: {error}")),
                None => state.toast("Library is unavailable."),
            },
            (Ok(_), None) => {}
            (Err(error), _) => state.toast(format!("Download failed: {error}")),
        }
    }

    if let Some(covers) = state.jobs.covers.take() {
        changed = true;
        if let Some(store) = &mut state.store {
            for cover in covers {
                let _ = store.save_cover(&cover.id, &cover.bytes, "jpg");
                state.covers.remove(&cover.id);
                state.covers_ready.remove(&cover.id);
            }
        }
    }

    changed |= state.load_covers();
    changed |= state.load_reader_images();

    // Restore a saved position once the new chapter has a measured scroll range.
    if let Some(reader) = &mut state.reader
        && let Some(fraction) = reader.pending
    {
        let max = reader.scroll.get()[1];
        if max > 0.5 {
            tx.scroll_to_instant("reader-scroll", 0.0, fraction * max);
            reader.pending = None;
        }
    }

    if state
        .reader
        .as_ref()
        .is_some_and(|reader| reader.pending.is_none())
        && state.save_reader(SaveMode::Auto)
    {
        changed = true;
    }

    if let Some((_, until)) = &state.toast
        && now >= *until
    {
        state.toast = None;
        changed = true;
    }

    changed
}

/// Extracts a chapter image once and loads it as a file, which the decoder handles off thread.
fn cache_path(root: &std::path::Path, book: &BookId, href: &str) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    href.hash(&mut hasher);
    let stem = format!("{:x}", hasher.finish());
    let ext = href
        .rsplit('.')
        .next()
        .filter(|ext| ext.len() <= 5)
        .unwrap_or("img");
    let dir = root.join(CACHE_DIR).join(book.as_str().replace(':', "_"));
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(format!("{stem}.{ext}")))
}

/// Deterministic cover colour index, stable for the life of a book.
pub fn cloth_index(id: &BookId) -> usize {
    // FNV-1a spreads short hex ids across the six cloth colours better than a sum.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_str().bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash % 6) as usize
}

use crate::theme;
