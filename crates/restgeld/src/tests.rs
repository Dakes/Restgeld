//! GPUI tests of the application shell (app-shell spec scenarios).

use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};
use restgeld_core::{AccountKind, Currency};
use restgeld_store::{DbState, Passphrase, Store};

use crate::{
    app::{AppEnv, Gate, RestgeldApp, SecurityForm, Tab},
    i18n::Language,
    settings::{DecorationsMode, Settings, SettingsFile},
    text_input::TextInput,
    theme::ThemeId,
};

/// A temporary data and config directory for one test. Shared by every `tests_*` module.
pub(crate) struct Fixture {
    _dir: tempfile::TempDir,
    pub(crate) settings_path: std::path::PathBuf,
    pub(crate) data_dir: std::path::PathBuf,
    /// The app's "today"; `None` follows the wall clock.
    pub(crate) today: Option<chrono::NaiveDate>,
    pub(crate) settings: Settings,
    /// The banks; a scripted service without banks when `None`, so no test reaches the network.
    pub(crate) banking: Option<std::sync::Arc<dyn crate::banking::BankService>>,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self {
            settings_path: dir.path().join("config/settings.toml"),
            data_dir: dir.path().join("data"),
            _dir: dir,
            today: None,
            settings: settings(Language::De),
            banking: None,
        }
    }

    /// A fixture whose data directory already holds a plain database.
    pub(crate) fn with_plain_db() -> Self {
        let f = Self::new();
        drop(Store::create(&f.data_dir, None).unwrap());
        f
    }

    /// A plain database filled by `seed` (accounts, imports, decisions, planned entries).
    pub(crate) fn seeded(seed: impl FnOnce(&mut Store)) -> Self {
        let f = Self::new();
        let mut store = Store::create(&f.data_dir, None).unwrap();
        seed(&mut store);
        drop(store);
        f
    }

    pub(crate) fn with_encrypted_db(pw: &str) -> Self {
        let f = Self::new();
        drop(Store::create(&f.data_dir, Some(Passphrase::new(pw))).unwrap());
        f
    }

    /// Callers hold [`crate::i18n::locale_lock`], since the app activates its language.
    pub(crate) fn open(&self, cx: &mut TestAppContext) -> (Entity<RestgeldApp>, VisualTestContext) {
        let mut env =
            AppEnv::load(self.data_dir.clone(), SettingsFile::new(&self.settings_path), self.settings.clone()).unwrap();
        env.today = self.today;
        env.banking = self
            .banking
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(crate::banking::scripted::ScriptedService::new()));
        let window = cx.add_window(|window, cx| RestgeldApp::new(env, window, cx));
        let view = window.root(cx).unwrap();
        let vcx = VisualTestContext::from_window(window.into(), cx);
        // The app focuses itself (root or first password field) on its first frames.
        vcx.run_until_parked();
        (view, vcx)
    }

    /// Opens a fresh start and continues past the welcome screen to the storage choice.
    pub(crate) fn open_setup(&self, cx: &mut TestAppContext) -> (Entity<RestgeldApp>, VisualTestContext) {
        let (view, mut vcx) = self.open(cx);
        assert!(matches!(view.read_with(&vcx, |a, _| a.gate().clone()), Gate::Welcome { .. }));
        click(&mut vcx, "welcome-continue");
        (view, vcx)
    }
}

pub(crate) fn settings(lang: Language) -> Settings {
    Settings {
        language: Some(lang),
        theme: Some(ThemeId::RgLight),
        decorations: DecorationsMode::Auto,
        ..Settings::default()
    }
}

pub(crate) fn click(cx: &mut VisualTestContext, selector: &'static str) {
    cx.run_until_parked();
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} not rendered"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

pub(crate) fn type_into(cx: &mut VisualTestContext, input: &Entity<TextInput>, text: &str) {
    let focus = input.read_with(cx, Focusable::focus_handle);
    cx.update(|window, cx| window.focus(&focus, cx));
    let keys: Vec<String> = text.chars().map(|c| if c == ' ' { "space".into() } else { c.to_string() }).collect();
    cx.simulate_keystrokes(&keys.join(" "));
}

fn gate(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> Gate {
    view.read_with(cx, |a, _| a.gate().clone())
}

fn inputs(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> (Entity<TextInput>, Entity<TextInput>) {
    view.read_with(cx, |a, _| (a.pw1.clone(), a.pw2.clone()))
}

// ------------------------------------------------------------------ shell

/// Drags the scrollbar `name` from its top to its bottom; returns the scroll offset of `area`.
pub(crate) fn drag_scrollbar(
    view: &Entity<RestgeldApp>,
    cx: &mut VisualTestContext,
    name: &'static str,
    area: impl Fn(&RestgeldApp) -> crate::scrollbar::ScrollArea,
) -> f32 {
    use gpui::{Modifiers, MouseButton, point, px};
    cx.run_until_parked();
    let bar = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} not rendered"));
    let (top, bottom) = (point(bar.center().x, bar.top() + px(2.)), point(bar.center().x, bar.bottom()));
    cx.simulate_mouse_down(top, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(bottom, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(bottom, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    f32::from(view.read_with(cx, |a, _| area(a).offset()))
}

// app-shell: Scrollbars (every scrolling area has one)
#[gpui::test]
fn every_scrolling_area_scrolls_by_its_scrollbar(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = with_demo();
    let (view, mut cx) = f.open(cx);
    // Low enough that dialogs and the panel scroll too.
    cx.simulate_resize(gpui::size(gpui::px(1320.), gpui::px(420.)));

    assert!(drag_scrollbar(&view, &mut cx, "main-scrollbar", |a| a.main_scroll.clone()) < 0., "overview");

    cx.simulate_keystrokes("ctrl-4");
    assert!(drag_scrollbar(&view, &mut cx, "tx-list-scrollbar", |a| a.tx_scroll.clone()) < 0., "transactions");
    let id = view.read_with(&cx, |a, _| a.ledger.transactions.iter().find(|t| !t.is_transfer).unwrap().id);
    view.update(&mut cx, |a, cx| a.open_recurring(id, cx));
    let recurring = |a: &RestgeldApp| a.tx_recurring.as_ref().unwrap().scroll.clone();
    assert!(drag_scrollbar(&view, &mut cx, "recurring-scrollbar", recurring) < 0., "make recurring");
    cx.simulate_keystrokes("escape");

    cx.simulate_keystrokes("ctrl-3");
    view.update_in(&mut cx, |a, window, cx| a.open_planned_panel(None, window, cx));
    // The panel slides in from the right.
    cx.executor().advance_clock(crate::motion::MOVE);
    cx.update(gpui::Window::simulate_next_frame);
    let panel = |a: &RestgeldApp| a.planned.panel.as_ref().unwrap().scroll.clone();
    assert!(drag_scrollbar(&view, &mut cx, "planned-panel-scrollbar", panel) < 0., "planned entry");
    cx.simulate_keystrokes("escape");

    cx.simulate_keystrokes("ctrl-2");
    let key = view.read_with(&cx, |a, _| a.analysis.series.iter().find(|s| s.is_group()).unwrap().key().clone());
    view.update_in(&mut cx, |a, window, cx| a.open_series_merge(&key, window, cx));
    // The list first, while its top is in view; the dialog around it stays.
    let list = |a: &RestgeldApp| a.review.merge.as_ref().unwrap().list_scroll.clone();
    let dialog = |a: &RestgeldApp| a.review.merge.as_ref().unwrap().scroll.clone();
    assert!(drag_scrollbar(&view, &mut cx, "merge-list-scrollbar", list) < 0., "merge list");
    assert_eq!(view.read_with(&cx, |a, _| dialog(a).offset()), gpui::px(0.), "the dialog stays");
    assert!(drag_scrollbar(&view, &mut cx, "review-dialog-scrollbar", dialog) < 0., "merge dialog");
}

#[gpui::test]
fn starts_on_overview_and_rail_order_is_fixed(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, cx) = f.open(cx);
    assert_eq!(gate(&view, &cx), Gate::Ready);
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Overview);
    let labels: Vec<_> = Tab::ALL.iter().map(|t| t.label().to_string()).collect();
    assert_eq!(labels, ["Übersicht", "Erkannt", "Geplant", "Umsätze", "Konten", "Einstellungen"]);
}

#[gpui::test]
fn keyboard_switching(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-4");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Transactions);
    cx.simulate_keystrokes("ctrl-6");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Settings);
    cx.simulate_keystrokes("ctrl-1");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Overview);
}

#[gpui::test]
fn clicking_a_tab_selects_it(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    click(&mut cx, "tab-accounts");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Accounts);
}

#[gpui::test]
fn review_badge_hides_at_zero(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    assert_eq!(view.read_with(&cx, |a, _| a.review_count()), 0);
    assert!(cx.debug_bounds("review-badge").is_none());
}

#[gpui::test]
fn review_badge_counts_undecided_series(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let mut f = Fixture::seeded(|s| {
        crate::demo::seed(s, today).unwrap();
    });
    f.today = Some(today);
    let (view, mut cx) = f.open(cx);
    let n = view.read_with(&cx, |a, _| a.review_count());
    assert!(n > 0);
    assert!(cx.debug_bounds("review-badge").is_some());
}

#[gpui::test]
fn theme_and_language_persist(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    view.update(&mut cx, |a, cx| {
        a.set_theme(ThemeId::CtpMocha, cx);
        a.set_language(Language::En, cx);
    });
    assert_eq!(view.read_with(&cx, |a, _| a.theme.id), ThemeId::CtpMocha);
    assert_eq!(rust_i18n::t!("nav.overview"), "Overview");
    let saved = SettingsFile::new(&f.settings_path).load();
    assert_eq!(saved.theme, Some(ThemeId::CtpMocha));
    assert_eq!(saved.language, Some(Language::En));
    Language::De.activate();
}

#[gpui::test]
fn theme_swatch_click_changes_theme(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-6");
    click(&mut cx, "theme-CtpMocha");
    assert_eq!(view.read_with(&cx, |a, _| a.theme.id), ThemeId::CtpMocha);
}

// app-shell: App version / Version in the settings; Problem report from the settings / Report link
#[gpui::test]
fn settings_end_with_the_app_version_and_a_report_link(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (_view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-6");
    cx.run_until_parked();
    let version = cx.debug_bounds("app-version").expect("the version line is shown");
    let forecast = cx.debug_bounds("forecast-advanced").expect("the last section is shown");
    assert!(version.top() > forecast.bottom(), "below the last section");
    let text = rust_i18n::t!("settings.version", version = env!("CARGO_PKG_VERSION"));
    assert_eq!(text, format!("Restgeld {}", env!("CARGO_PKG_VERSION")));

    // statement-import's report link needs an error; this one is always there. A tall window
    // shows the end of the settings, so the click lands on the link.
    cx.simulate_resize(gpui::size(gpui::px(1320.), gpui::px(3000.)));
    click(&mut cx, "settings-report");
    let url = cx.opened_url().expect("the link opens the issue form");
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let build = format!("Restgeld%20{}%20%28{os}%20{arch}%29", env!("CARGO_PKG_VERSION"));
    assert_eq!(url, format!("https://github.com/Dakes/Restgeld/issues/new?template=problem.yml&version={build}"));
}

// ------------------------------------------------------------------ setup

#[gpui::test]
fn welcome_asks_the_language_in_english(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open(cx);
    assert_eq!(gate(&view, &cx), Gate::Welcome { language: Language::De, currency: Currency::EUR });
    assert!(cx.debug_bounds("welcome-continue").is_some());
    view.update(&mut cx, |a, cx| a.choose_welcome_language(Language::En, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(gate(&view, &cx), Gate::Setup);
    assert_eq!(view.read_with(&cx, |a, _| a.language), Language::En);
    assert_eq!(Tab::Overview.label().to_string(), "Overview");
    crate::i18n::Language::De.activate();
}

#[gpui::test]
fn first_start_shows_setup_and_blocks_the_rail(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open_setup(cx);
    assert_eq!(gate(&view, &cx), Gate::Setup);
    assert!(cx.debug_bounds("data-path").is_some());
    cx.simulate_keystrokes("ctrl-4");
    click(&mut cx, "tab-accounts");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Overview);
    assert_eq!(gate(&view, &cx), Gate::Setup);
}

#[gpui::test]
fn setup_with_password_creates_encrypted_database(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open_setup(cx);
    let (pw1, pw2) = inputs(&view, &cx);
    type_into(&mut cx, &pw1, "geheim123");
    type_into(&mut cx, &pw2, "geheim123");
    click(&mut cx, "setup-encrypt");
    assert_eq!(gate(&view, &cx), Gate::Ready);
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Overview);
    assert_eq!(Store::probe(&f.data_dir).unwrap(), DbState::Encrypted);
}

#[gpui::test]
fn setup_tab_moves_to_the_second_field_and_enter_submits(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open_setup(cx);
    // The first field has focus on its own: type, Tab, type, Enter.
    cx.simulate_keystrokes("a b c d e f g h tab a b c d e f g h");
    let (pw1, pw2) = inputs(&view, &cx);
    let lens = (pw1.read_with(&cx, |p, _| p.text().len()), pw2.read_with(&cx, |p, _| p.text().len()));
    assert_eq!(lens, (8, 8), "Tab moved focus to the second field");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(gate(&view, &cx), Gate::Ready);
    assert_eq!(Store::probe(&f.data_dir).unwrap(), DbState::Encrypted);
}

#[gpui::test]
fn setup_rejects_short_or_different_passwords(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open_setup(cx);
    let (pw1, pw2) = inputs(&view, &cx);
    type_into(&mut cx, &pw1, "geheim123");
    type_into(&mut cx, &pw2, "geheim124");
    click(&mut cx, "setup-encrypt");
    assert_eq!(gate(&view, &cx), Gate::Setup);
    assert!(view.read_with(&cx, |a, _| a.form_error.clone()).unwrap().contains("nicht gleich"));
    view.update(&mut cx, |a, cx| {
        a.pw1.update(cx, TextInput::clear);
        a.pw2.update(cx, TextInput::clear);
    });
    type_into(&mut cx, &pw1, "kurz");
    type_into(&mut cx, &pw2, "kurz");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(gate(&view, &cx), Gate::Setup);
    assert!(view.read_with(&cx, |a, _| a.form_error.clone()).unwrap().contains("mindestens 8"));
    assert_eq!(Store::probe(&f.data_dir).unwrap(), DbState::NoDatabase);
}

#[gpui::test]
fn setup_without_password_creates_plain_database(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    {
        let (view, mut vcx) = f.open_setup(cx);
        click(&mut vcx, "setup-plain");
        assert_eq!(gate(&view, &vcx), Gate::Ready);
    }
    assert_eq!(Store::probe(&f.data_dir).unwrap(), DbState::Plain);
    let (view, vcx) = f.open(cx);
    assert_eq!(gate(&view, &vcx), Gate::Ready, "no setup on the next start");
}

// ------------------------------------------------------------------ unlock and reset

#[gpui::test]
fn wrong_password_keeps_the_app_locked(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_encrypted_db("richtig123");
    let (view, mut cx) = f.open(cx);
    assert!(matches!(gate(&view, &cx), Gate::Locked { .. }));
    let (pw1, _) = inputs(&view, &cx);
    type_into(&mut cx, &pw1, "falsch123");
    click(&mut cx, "unlock");
    assert_eq!(gate(&view, &cx), Gate::Locked { wrong_password: true, confirm_reset: false });
    assert_eq!(pw1.read_with(&cx, |p, _| p.text().to_owned()), "", "field cleared");
    cx.simulate_keystrokes("ctrl-4");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Overview);
}

#[gpui::test]
fn correct_password_with_enter_unlocks(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_encrypted_db("richtig123");
    let (view, mut cx) = f.open(cx);
    let (pw1, _) = inputs(&view, &cx);
    type_into(&mut cx, &pw1, "richtig123");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(gate(&view, &cx), Gate::Ready);
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Overview);
}

#[gpui::test]
fn forgotten_password_reset_deletes_everything(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_encrypted_db("vergessen1");
    SettingsFile::new(&f.settings_path).save(&settings(Language::De)).unwrap();
    let (view, mut cx) = f.open(cx);
    click(&mut cx, "unlock-forgot");
    assert_eq!(gate(&view, &cx), Gate::Locked { wrong_password: false, confirm_reset: true });
    click(&mut cx, "reset-confirm");
    assert_eq!(gate(&view, &cx), Gate::Welcome { language: Language::De, currency: Currency::EUR });
    assert_eq!(Store::probe(&f.data_dir).unwrap(), DbState::NoDatabase);
    assert!(!f.settings_path.exists());
}

#[gpui::test]
fn cancelling_the_reset_deletes_nothing(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_encrypted_db("vergessen1");
    let (view, mut cx) = f.open(cx);
    click(&mut cx, "unlock-forgot");
    click(&mut cx, "reset-cancel");
    assert_eq!(gate(&view, &cx), Gate::Locked { wrong_password: false, confirm_reset: false });
    assert_eq!(Store::probe(&f.data_dir).unwrap(), DbState::Encrypted);
}

// ------------------------------------------------------------------ security settings

#[gpui::test]
fn change_password_in_settings(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_encrypted_db("altespw12");
    {
        let (view, mut vcx) = f.open(cx);
        let (pw1, pw2) = inputs(&view, &vcx);
        type_into(&mut vcx, &pw1, "altespw12");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(gate(&view, &vcx), Gate::Ready);
        vcx.simulate_keystrokes("ctrl-6");
        view.update(&mut vcx, |a, cx| a.open_security_form(SecurityForm::ChangePassword, cx));
        vcx.run_until_parked();
        type_into(&mut vcx, &pw1, "neuespw12");
        type_into(&mut vcx, &pw2, "neuespw12");
        view.update(&mut vcx, RestgeldApp::submit_security_form);
        vcx.run_until_parked();
        assert_eq!(view.read_with(&vcx, |a, _| a.form_error.clone()), None);
        assert!(view.read_with(&vcx, |a, _| a.security_notice.is_some()));
        view.update(&mut vcx, |a, _| a.store = None); // close the database like quitting does
    }
    assert!(Store::open(&f.data_dir, Some(Passphrase::new("altespw12"))).is_err());
    assert!(Store::open(&f.data_dir, Some(Passphrase::new("neuespw12"))).is_ok());
}

#[gpui::test]
fn encrypt_later_in_settings(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    {
        let (view, mut vcx) = f.open(cx);
        vcx.simulate_keystrokes("ctrl-6");
        click(&mut vcx, "sec-encrypt");
        let (pw1, pw2) = inputs(&view, &vcx);
        type_into(&mut vcx, &pw1, "spaeter123");
        type_into(&mut vcx, &pw2, "spaeter123");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(view.read_with(&vcx, |a, _| a.store.as_ref().unwrap().is_encrypted()));
        view.update(&mut vcx, |a, _| a.store = None);
    }
    assert_eq!(Store::probe(&f.data_dir).unwrap(), DbState::Encrypted);
}

#[gpui::test]
fn a_failed_database_operation_is_shown_until_dismissed(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut vcx) = f.open(cx);
    view.update(&mut vcx, |a, cx| {
        a.report_store_error("test", &restgeld_store::StoreError::NotEncrypted);
        cx.notify();
    });
    vcx.run_until_parked();
    let shown = view.read_with(&vcx, |a, _| a.error_notice.clone());
    assert_eq!(
        shown.as_deref(),
        Some(
            "Das hat nicht geklappt: Die Datenbank ist nicht verschlüsselt. Deine letzte Änderung ist vielleicht nicht gespeichert."
        )
    );
    click(&mut vcx, "error-notice-ok");
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("error-notice-ok").is_none());
}

#[gpui::test]
fn unusable_settings_file_is_reported_until_dismissed(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut vcx) = f.open(cx);
    view.update(&mut vcx, |a, cx| {
        a.settings_set_aside = Some(f.settings_path.with_extension("toml.invalid"));
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("settings-set-aside-ok").is_some());
    click(&mut vcx, "settings-set-aside-ok");
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("settings-set-aside-ok").is_none());
}

// ------------------------------------------------------------------ import, accounts, transactions

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../restgeld-camt/tests/fixtures").join(name)
}

fn import_gls(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext) {
    cx.executor().allow_parking();
    view.update(cx, |a, cx| a.import_paths(vec![fixture("gls_like_v08.xml")], cx));
    cx.run_until_parked();
}

#[gpui::test]
fn empty_state_points_to_accounts(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    assert!(cx.debug_bounds("empty-state").is_some());
    click(&mut cx, "empty-go-accounts");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Accounts);
}

#[gpui::test]
fn import_asks_for_a_new_account_then_stores_everything(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    import_gls(&view, &mut cx);
    assert!(view.read_with(&cx, |a, _| a.import.asking.is_some()), "dialog for the unknown IBAN");
    let prefill = view.read_with(&cx, |a, cx| a.import.asking.as_ref().unwrap().name.read(cx).text().to_owned());
    assert_eq!(prefill, "Girokonto", "named after its kind, not its owner");
    click(&mut cx, "new-account-ok");
    let (accounts, txs, rows) =
        view.read_with(&cx, |a, _| (a.ledger.accounts.len(), a.ledger.transactions.len(), a.import.rows.clone()));
    assert_eq!((accounts, txs), (1, 3));
    assert_eq!((rows[0].read, rows[0].new, rows[0].duplicate, rows[0].pending_skipped), (3, 3, 0, 1));
    let balance = view.read_with(&cx, |a, _| a.ledger.balance(a.ledger.accounts[0].id).unwrap().amount);
    assert_eq!(balance, restgeld_core::Money::from_cents(425_050));
    assert!(cx.debug_bounds("result-0").is_some());

    // Same file again: known account, nothing new, no dialog.
    import_gls(&view, &mut cx);
    let row = view.read_with(&cx, |a, _| a.import.rows[0].clone());
    assert_eq!((row.new, row.duplicate), (0, 3));
    assert!(view.read_with(&cx, |a, _| a.import.asking.is_none()));
}

// app-shell: App name / Start menu, Window and texts
#[test]
fn desktop_entry_window_and_texts_say_restgeld_capitalized() {
    let _lock = crate::i18n::locale_lock();
    let entry = include_str!("../../../packaging/restgeld.desktop");
    let value = |key: &str| entry.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
    assert_eq!(crate::app::APP_NAME, "Restgeld");
    assert_eq!(value("Name"), Some(crate::app::APP_NAME));
    // Lower case, so launchers keep matching the window and existing installs keep their icon.
    assert_eq!(value("StartupWMClass"), Some(crate::app::APP_ID));
    assert_eq!((crate::app::APP_ID, value("Icon"), value("Exec")), ("restgeld", Some("restgeld"), Some("restgeld")));
    Language::De.activate();
    assert_eq!(rust_i18n::t!("welcome.title"), "Willkommen bei Restgeld");
    assert_eq!(ThemeId::RgDark.name(), "Restgeld Dunkel");
    Language::En.activate();
    assert_eq!(ThemeId::RgLight.name(), "Restgeld Light");
    Language::De.activate();
}

/// Writes a ZIP with these entries next to the fixture's data and returns its path.
fn zip_file(f: &Fixture, name: &str, entries: &[(&str, &[u8])]) -> std::path::PathBuf {
    use std::io::Write as _;
    let path = f.data_dir.parent().unwrap().join(name);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (entry, data) in entries {
        zip.start_file(*entry, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
    path
}

// statement-import: Accepted inputs / ZIP without XML; Import result / Nothing read;
// Problem report / Link after a failed file, No personal data in the report
#[gpui::test]
fn zip_without_statements_gets_a_line_and_the_report_link(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let mt940 = std::fs::read(fixture("invented.sta")).unwrap();
    let entries: Vec<(String, &[u8])> = (1..=12).map(|m| (format!("2026-{m:02}.mt940"), mt940.as_slice())).collect();
    let entries: Vec<(&str, &[u8])> = entries.iter().map(|(name, data)| (name.as_str(), *data)).collect();
    let path = zip_file(&f, "DE00123456780000000001_Erika_Mustermann.zip", &entries);
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    cx.executor().allow_parking();
    view.update(&mut cx, |a, cx| a.import_paths(vec![path], cx));
    cx.run_until_parked();

    let rows = view.read_with(&cx, |a, _| a.import.rows.clone());
    assert_eq!(rows.len(), 1, "a line although nothing was read");
    assert_eq!(rows[0].name, "DE00123456780000000001_Erika_Mustermann.zip");
    assert_eq!(
        rows[0].errors,
        [
            "Kein Kontoauszug darin, den Restgeld lesen kann. Übersprungen: 12 × .mt940.",
            "Restgeld kann MT940 nicht lesen. Wähle beim Export CAMT, bei manchen Banken heißt das nur „XML“.",
        ]
    );
    assert!(cx.debug_bounds("result-0").is_some());
    click(&mut cx, "import-report");
    let url = cx.opened_url().expect("the link opens the issue form");
    let form = "https://github.com/Dakes/Restgeld/issues/new?template=import.yml&report=";
    assert!(url.starts_with(form), "{url}");
    assert!(
        url.ends_with(
            "ZIP%20archive%3A%20no%20statement%2C%2012%20entries%20skipped%20%2812%20%C3%97%20.mt940%2C%20MT940%29"
        ),
        "{url}"
    );
    for private in ["DE00", "Erika", "Mustermann"] {
        assert!(!url.contains(private), "{private} in {url}");
    }
}

// statement-import: Supported formats / Loose MT940 file; Problem report / Successful import
#[gpui::test]
fn loose_mt940_file_is_named_and_a_good_import_offers_no_report(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    import_gls(&view, &mut cx);
    click(&mut cx, "new-account-ok");
    assert!(view.read_with(&cx, |a, _| a.import.report()).is_none());
    assert!(cx.debug_bounds("import-report").is_none(), "no link after a good import");

    cx.executor().allow_parking();
    view.update(&mut cx, |a, cx| a.import_paths(vec![fixture("invented.sta")], cx));
    cx.run_until_parked();
    let row = view.read_with(&cx, |a, _| a.import.rows[0].clone());
    assert_eq!(
        row.errors,
        [
            "invented.sta: Restgeld kann MT940 nicht lesen. Wähle beim Export CAMT, bei manchen Banken heißt das nur „XML“."
        ]
    );
    assert!(cx.debug_bounds("import-report").is_some());
}

#[gpui::test]
fn new_account_name_follows_kind_and_numbers_duplicates(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::seeded(|s| {
        s.create_account(&restgeld_store::NewAccount {
            identifier: "DE00TAKEN".into(),
            name: "Kreditkarte".into(),
            kind: restgeld_core::AccountKind::CreditCard,
            settlement_account: None,
            currency: Currency::EUR,
        })
        .unwrap();
    });
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    import_gls(&view, &mut cx);
    let name = |cx: &VisualTestContext| {
        view.read_with(cx, |a, cx| a.import.asking.as_ref().unwrap().name.read(cx).text().to_owned())
    };
    assert_eq!(name(&cx), "Girokonto");
    view.update(&mut cx, |a, cx| a.set_draft_kind(restgeld_core::AccountKind::CreditCard, cx));
    assert_eq!(name(&cx), "Kreditkarte 2", "the first card name is taken");
    // A name the user typed is kept when the kind changes.
    let input = view.read_with(&cx, |a, _| a.import.asking.as_ref().unwrap().name.clone());
    view.update(&mut cx, |_, cx| input.update(cx, TextInput::clear));
    type_into(&mut cx, &input, "Mein Konto");
    view.update(&mut cx, |a, cx| a.set_draft_kind(restgeld_core::AccountKind::Checking, cx));
    assert_eq!(name(&cx), "Mein Konto");
}

#[gpui::test]
fn accounts_can_be_renamed(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let mut f = Fixture::seeded(|s| {
        crate::demo::seed(s, today).unwrap();
    });
    f.today = Some(today);
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    let checking = view.read_with(&cx, |a, _| a.ledger.accounts[0].id);
    view.update(&mut cx, |a, cx| a.open_rename(checking, cx));
    cx.run_until_parked();
    // The field has focus: clear it and type the new name, Enter saves.
    cx.simulate_keystrokes("ctrl-backspace H a u s h a l t enter");
    cx.run_until_parked();
    let names: Vec<_> = view.read_with(&cx, |a, _| a.ledger.accounts.iter().map(|a| a.name.clone()).collect());
    assert!(names.contains(&"Haushalt".to_owned()), "{names:?}");
    assert!(view.read_with(&cx, |a, _| a.rename.is_none()));
}

/// transaction-list: 10,000 rows scroll within the frame budget. The list builds only the
/// visible rows, so each frame costs the same as with a few rows. The 16 ms budget is checked in
/// release builds (`cargo test --release`); debug builds only report the time.
#[gpui::test]
fn ten_thousand_transactions_scroll_within_a_frame(cx: &mut TestAppContext) {
    use restgeld_core::{AccountKind, Money, TransactionData};
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::seeded(|s| {
        let acc = s
            .create_account(&restgeld_store::NewAccount {
                identifier: "DE00BENCH".into(),
                name: "Girokonto".into(),
                kind: AccountKind::Checking,
                settlement_account: None,
                currency: Currency::EUR,
            })
            .unwrap()
            .id;
        let start = chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let txs: Vec<TransactionData> = (0..10_000i64)
            .map(|i| TransactionData {
                booking_date: start + chrono::Days::new(u64::try_from(i / 10).unwrap()),
                amount: Money::from_cents(-(i % 9_000) - 100),
                currency: "EUR".into(),
                counterparty_name: Some(format!("Händler {}", i % 400)),
                remittance: Some(format!("Einkauf {i}")),
                ..TransactionData::default()
            })
            .collect();
        s.import_batch(
            acc,
            &restgeld_store::ImportBatch {
                file_name: "bench.xml",
                file_sha256: "bench",
                transactions: &txs,
                ..restgeld_store::ImportBatch::default()
            },
        )
        .unwrap();
    });
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-4");
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| a.ledger.transactions.len()), 10_000);
    // A point inside the list (the window is 1920 × 1080 in tests).
    let list = gpui::point(gpui::px(700.), gpui::px(600.));
    let frames = 30u32;
    let started = std::time::Instant::now();
    for _ in 0..frames {
        cx.simulate_event(gpui::ScrollEvent {
            position: list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-400.))),
            modifiers: gpui::Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        cx.update(gpui::Window::simulate_next_frame);
        cx.run_until_parked();
    }
    let per_frame = started.elapsed() / frames;
    eprintln!("10,000 transactions: {per_frame:?} per scrolled frame");
    if !cfg!(debug_assertions) {
        assert!(per_frame < crate::motion::FRAME_BUDGET, "{per_frame:?} per frame");
    }
}

/// A read export of one account: card-like (no IBANs, only debits) or checking-like.
fn statement_input(iban: &str, card: bool) -> restgeld_camt::InputDocument {
    use restgeld_core::{Money, TransactionData};
    let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
    let transactions = (1..=6)
        .map(|d| TransactionData {
            booking_date: day(d),
            amount: Money::from_cents(if !card && d == 1 { 300_000 } else { -2_000 - i64::from(d) }),
            currency: "EUR".into(),
            counterparty_name: Some(format!("Partei {d}")),
            counterparty_iban: (!card).then(|| format!("DE0012345678900000000{d}")),
            ..TransactionData::default()
        })
        .collect();
    restgeld_camt::InputDocument {
        file_name: format!("{iban}.xml"),
        archive_name: Some("export.zip".into()),
        sha256: iban.into(),
        result: Ok(vec![restgeld_camt::Statement {
            account_identifier: iban.into(),
            currency: Some(Currency::EUR),
            owner_name: Some("Erika Mustermann".into()),
            servicer_name: None,
            balances: vec![],
            transactions,
            skipped_pending: 0,
            created: None,
        }]),
    }
}

#[gpui::test]
fn card_in_the_same_import_gets_the_new_checking_account(cx: &mut TestAppContext) {
    use restgeld_core::AccountKind;
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    // The card file comes first in the ZIP; restgeld still asks for the checking account first.
    let inputs = restgeld_camt::Inputs {
        documents: vec![statement_input("DE00CARD", true), statement_input("DE00GIRO", false)],
        failures: vec![],
    };
    view.update(&mut cx, |a, cx| a.import_inputs(inputs, cx));
    cx.run_until_parked();
    let draft = |cx: &VisualTestContext| {
        view.read_with(cx, |a, _| a.import.asking.as_ref().map(|d| (d.identifier.clone(), d.kind)))
    };
    assert_eq!(draft(&cx), Some(("DE00GIRO".into(), AccountKind::Checking)));
    click(&mut cx, "new-account-ok");
    assert_eq!(draft(&cx), Some(("DE00CARD".into(), AccountKind::CreditCard)));
    assert!(cx.debug_bounds("new-account-no-checking").is_none(), "no 'no checking account' note");
    assert!(cx.debug_bounds("new-account-settle").is_some(), "the new checking account is offered");
    click(&mut cx, "new-account-ok");
    let accounts = view.read_with(&cx, |a, _| a.ledger.accounts.clone());
    let checking = accounts.iter().find(|a| a.kind == AccountKind::Checking).unwrap();
    let card = accounts.iter().find(|a| a.kind == AccountKind::CreditCard).unwrap();
    assert_eq!((checking.name.as_str(), card.name.as_str()), ("Girokonto", "Kreditkarte"));
    assert_eq!(card.settlement_account, Some(checking.id));
}

#[gpui::test]
fn card_alone_is_linked_once_the_checking_account_arrives(cx: &mut TestAppContext) {
    use restgeld_core::AccountKind;
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    let only_card = restgeld_camt::Inputs { documents: vec![statement_input("DE00CARD", true)], failures: vec![] };
    view.update(&mut cx, |a, cx| a.import_inputs(only_card, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-account-no-checking").is_some(), "calm note: nothing else in this import");
    click(&mut cx, "new-account-ok");
    let checking_only = restgeld_camt::Inputs { documents: vec![statement_input("DE00GIRO", false)], failures: vec![] };
    view.update(&mut cx, |a, cx| a.import_inputs(checking_only, cx));
    cx.run_until_parked();
    click(&mut cx, "new-account-ok");
    let accounts = view.read_with(&cx, |a, _| a.ledger.accounts.clone());
    let checking = accounts.iter().find(|a| a.kind == AccountKind::Checking).unwrap();
    let card = accounts.iter().find(|a| a.kind == AccountKind::CreditCard).unwrap();
    assert_eq!(card.settlement_account, Some(checking.id), "the only checking account settles the card");
}

// accounts: Credit-card settlement linking (the choice stays inside the card with long names)
#[gpui::test]
fn settlement_choice_with_long_names_stays_inside_the_card(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let names = [
        "Gemeinschaftskonto Erika und Max Mustermann",
        "Haushaltskonto Musterstraße 12 in Beispielstadt",
        "Rücklagen für Steuer und Versicherungen 2027",
    ];
    let f = Fixture::seeded(|s| {
        for (i, name) in names.iter().enumerate() {
            s.create_account(&restgeld_store::NewAccount {
                identifier: format!("DE00GIRO{i}"),
                name: (*name).into(),
                kind: AccountKind::Checking,
                settlement_account: None,
                currency: Currency::EUR,
            })
            .unwrap();
        }
        s.create_account(&restgeld_store::NewAccount {
            identifier: "DE00CARD".into(),
            name: "Kreditkarte".into(),
            kind: AccountKind::CreditCard,
            settlement_account: None,
            currency: Currency::EUR,
        })
        .unwrap();
    });
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    cx.run_until_parked();
    let card =
        view.read_with(&cx, |a, _| a.ledger.accounts.iter().find(|a| a.kind == AccountKind::CreditCard).unwrap().id);
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let bounds = cx.debug_bounds(leak(format!("account-card-{}", card.0))).expect("the card");
    for selector in [format!("settle-{}", card.0), format!("settle-{}-2", card.0)] {
        let inner = cx.debug_bounds(leak(selector.clone())).unwrap_or_else(|| panic!("{selector}"));
        assert!(
            inner.right() <= bounds.right(),
            "{selector} ends at {:?}, the card at {:?}",
            inner.right(),
            bounds.right()
        );
    }
    click(&mut cx, leak(format!("settle-{}-2", card.0)));
    let settled = view.read_with(&cx, |a, _| a.ledger.account(card).unwrap().settlement_account);
    let third = view.read_with(&cx, |a, _| a.ledger.accounts.iter().find(|a| a.name == names[2]).unwrap().id);
    assert_eq!(settled, Some(third), "a wrapped segment still picks its account");

    // accounts: Accounts screen (four cards where three fit stand 2 × 2, none stretched)
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    cx.run_until_parked();
    let ids = view.read_with(&cx, |a, _| a.ledger.accounts.iter().map(|a| a.id.0).collect::<Vec<_>>());
    let cards: Vec<_> = ids
        .iter()
        .map(|id| cx.debug_bounds(leak(format!("account-card-{id}"))).expect("every card is shown"))
        .collect();
    assert_eq!(cards.len(), 4);
    assert_eq!((cards[0].top(), cards[0].left()), (cards[1].top(), cards[2].left()), "two rows of two");
    assert!(cards[2].top() > cards[0].bottom());
    assert!(cards.iter().all(|c| c.size.width == cards[0].size.width), "the last row is not stretched");
}

/// The demo household as of 10 Dec 2026 (accounts, so "Transactions" shows its search field).
fn with_demo() -> Fixture {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let mut f = Fixture::seeded(|s| {
        crate::demo::seed(s, today).unwrap();
    });
    f.today = Some(today);
    f
}

#[gpui::test]
fn balance_form_starts_on_the_apps_today_in_the_ui_language(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = with_demo();
    let (view, mut cx) = f.open(cx);
    let date_text = |view: &gpui::Entity<RestgeldApp>, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |a, cx| {
            let id = a.ledger.accounts[0].id;
            a.open_balance_form(id, cx);
            a.balance_form.as_ref().unwrap().date.read(cx).text().to_owned()
        })
    };
    assert_eq!(date_text(&view, &mut cx), "10.12.2026");
    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    assert_eq!(date_text(&view, &mut cx), "2026-12-10");
    view.update(&mut cx, |a, cx| a.set_language(Language::De, cx));
}

#[gpui::test]
fn ctrl_a_selects_everything_to_replace_or_delete(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = with_demo();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    cx.simulate_keystrokes("ctrl-4");
    let search = view.read_with(&cx, |a, _| a.tx_search.clone());
    let text = |cx: &VisualTestContext| search.read_with(cx, |i, _| i.text().to_owned());
    type_into(&mut cx, &search, "stadtwerke");

    // Typing replaces the selection.
    cx.simulate_keystrokes("ctrl-a");
    assert!(search.read_with(&cx, |i, _| i.all_selected()));
    cx.simulate_keystrokes("r e w e");
    assert_eq!(text(&cx), "rewe");

    // Backspace deletes it all; without a selection it removes one character.
    cx.simulate_keystrokes("ctrl-a backspace");
    assert_eq!(text(&cx), "");
    type_into(&mut cx, &search, "abc");
    cx.simulate_keystrokes("backspace");
    assert_eq!(text(&cx), "ab");

    // Moving the cursor ends the selection, so the next key appends again.
    cx.simulate_keystrokes("ctrl-a right x");
    assert_eq!(text(&cx), "abx");

    // Copy keeps the selection, cut empties the field and fills the clipboard.
    cx.simulate_keystrokes("ctrl-a ctrl-c");
    assert!(search.read_with(&cx, |i, _| i.all_selected()));
    cx.simulate_keystrokes("ctrl-x");
    assert_eq!(text(&cx), "");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("abx"));
}

// app-shell: Text input / Mouse selection
#[gpui::test]
fn the_mouse_places_the_cursor_and_selects(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, point, px};
    let _lock = crate::i18n::locale_lock();
    let f = with_demo();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-4");
    let search = view.read_with(&cx, |a, _| a.tx_search.clone());
    type_into(&mut cx, &search, "rewe markt 4711");
    cx.run_until_parked();
    // Window positions of the gaps before each character, and of each character's middle (where
    // a double click hits it); the text is the same whenever they are used.
    let gaps: Vec<_> = (0..=15).map(|i| search.read_with(&cx, |s, _| s.gap_position(i))).collect();
    let mids: Vec<_> = gaps.windows(2).map(|w| point((w[0].x + w[1].x) / 2., w[0].y)).collect();
    let gap = |i: usize| gaps[i];
    let on = |i: usize| mids[i];
    let state = |cx: &VisualTestContext| search.read_with(cx, |s, _| (s.cursor(), s.selection()));
    let press = |cx: &mut VisualTestContext, at, clicks: usize, shift: bool| {
        let modifiers = Modifiers { shift, ..Modifiers::none() };
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers,
            click_count: clicks,
            first_mouse: false,
        });
    };
    let release = |cx: &mut VisualTestContext, at| {
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
        });
    };

    // A click puts the cursor where it lands, not at the end.
    press(&mut cx, gap(2), 1, false);
    release(&mut cx, gap(2));
    assert_eq!(state(&cx), (2, None));
    cx.simulate_keystrokes("x");
    assert_eq!(search.read_with(&cx, |s, _| s.text().to_owned()), "rexwe markt 4711");
    cx.simulate_keystrokes("backspace");

    // Dragging selects from the press to the pointer, also backwards.
    press(&mut cx, gap(5), 1, false);
    cx.simulate_mouse_move(gap(10), MouseButton::Left, Modifiers::none());
    assert_eq!(state(&cx).1, Some((5, 10)), "markt");
    cx.simulate_mouse_move(gap(1), MouseButton::Left, Modifiers::none());
    release(&mut cx, gap(1));
    assert_eq!(state(&cx), (1, Some((1, 5))));

    // Shift+click extends the selection up to the click.
    press(&mut cx, gap(13), 1, true);
    release(&mut cx, gap(13));
    assert_eq!(state(&cx).1, Some((5, 13)));

    // A double click selects the word; dragging on extends by whole words.
    press(&mut cx, on(7), 1, false);
    release(&mut cx, on(7));
    press(&mut cx, on(7), 2, false);
    assert_eq!(state(&cx).1, Some((5, 10)), "markt");
    cx.simulate_mouse_move(on(12), MouseButton::Left, Modifiers::none());
    assert_eq!(state(&cx).1, Some((5, 15)), "markt 4711");
    cx.simulate_mouse_move(on(1), MouseButton::Left, Modifiers::none());
    release(&mut cx, on(1));
    assert_eq!(state(&cx).1, Some((0, 10)), "rewe markt");

    // A triple click selects everything.
    press(&mut cx, on(7), 3, false);
    release(&mut cx, on(7));
    assert!(search.read_with(&cx, |s, _| s.all_selected()));

    // A drag past the field's edge selects to the end; moving without the button does nothing.
    press(&mut cx, gap(0), 1, false);
    let field = cx.debug_bounds("tx-search").unwrap();
    cx.simulate_mouse_move(point(field.right() + px(200.), field.center().y), MouseButton::Left, Modifiers::none());
    release(&mut cx, point(field.right() + px(200.), field.center().y));
    assert_eq!(state(&cx).1, Some((0, 15)));
    cx.simulate_mouse_move(gap(3), None, Modifiers::none());
    assert_eq!(state(&cx).1, Some((0, 15)), "the drag ended with the release");
}

// app-shell: Text input / Long text
#[gpui::test]
fn a_long_text_scrolls_to_keep_the_cursor_in_view(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = with_demo();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-4");
    let search = view.read_with(&cx, |a, _| a.tx_search.clone());
    cx.run_until_parked();
    let field = cx.debug_bounds("tx-search").unwrap();
    type_into(&mut cx, &search, &"abcdefghij ".repeat(8));
    cx.run_until_parked();
    let caret = |cx: &VisualTestContext| search.read_with(cx, |s, _| s.gap_position(s.cursor())).x;
    assert!(caret(&cx) <= field.right() && caret(&cx) >= field.left(), "the end stays in view");
    cx.simulate_keystrokes("home");
    cx.run_until_parked();
    assert!(caret(&cx) >= field.left() && caret(&cx) <= field.left() + gpui::px(20.), "and so does the start");
}

// app-shell: Text input / Password
#[gpui::test]
fn a_double_click_in_a_password_selects_all_of_it(cx: &mut TestAppContext) {
    use gpui::AppContext as _;
    let input = cx.new(|cx| TextInput::password("", "pw", cx));
    input.update(cx, |i, cx| i.set_text("geheim und lang", cx));
    // Word boundaries would show where the password has spaces.
    assert_eq!(input.read_with(cx, |i, _| i.word_around(3)), (0, 15));
}

#[gpui::test]
fn cursor_keys_words_and_selection_work_like_everywhere(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = with_demo();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    cx.simulate_keystrokes("ctrl-4");
    let search = view.read_with(&cx, |a, _| a.tx_search.clone());
    let text = |cx: &VisualTestContext| search.read_with(cx, |i, _| i.text().to_owned());
    type_into(&mut cx, &search, "rewe markt");

    // Home, then typing inserts at the start; End goes back.
    cx.simulate_keystrokes("home x");
    assert_eq!(text(&cx), "xrewe markt");
    cx.simulate_keystrokes("end y");
    assert_eq!(text(&cx), "xrewe markty");

    // Left and Delete work inside the text.
    cx.simulate_keystrokes("left left delete");
    assert_eq!(text(&cx), "xrewe marky");
    cx.simulate_keystrokes("home delete");
    assert_eq!(text(&cx), "rewe marky");

    // Ctrl+Backspace removes the word before the cursor, Ctrl+Left jumps a word.
    cx.simulate_keystrokes("end ctrl-backspace");
    assert_eq!(text(&cx), "rewe ");
    type_into(&mut cx, &search, "markt");
    cx.simulate_keystrokes("ctrl-left ctrl-left");
    assert_eq!(search.read_with(&cx, |i, _| i.cursor()), 0);

    // Shift+End selects to the end; typing replaces just that.
    cx.simulate_keystrokes("ctrl-right shift-end");
    assert_eq!(search.read_with(&cx, |i, _| i.selection()), Some((4, 10)));
    cx.simulate_keystrokes("space n e t t o");
    assert_eq!(text(&cx), "rewe netto");
}

#[gpui::test]
fn tab_moves_through_the_fields_of_a_form(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open_setup(cx);
    let (pw1, pw2) = inputs(&view, &cx);
    let focused = |cx: &mut VisualTestContext, input: &Entity<TextInput>| {
        let handle = input.read_with(cx, |i, _| i.focus_handle_ref().clone());
        cx.update(|window, _| handle.is_focused(window))
    };
    assert!(focused(&mut cx, &pw1));
    cx.simulate_keystrokes("tab");
    assert!(focused(&mut cx, &pw2));
    cx.simulate_keystrokes("shift-tab");
    assert!(focused(&mut cx, &pw1));
    cx.simulate_keystrokes("a b c tab d");
    assert_eq!(pw2.read_with(&cx, |p, _| p.text().to_owned()), "d");
}

#[gpui::test]
fn passwords_are_never_copied(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open_setup(cx);
    let (pw1, _) = inputs(&view, &cx);
    type_into(&mut cx, &pw1, "geheim123");
    cx.simulate_keystrokes("ctrl-a ctrl-x");
    assert_eq!(pw1.read_with(&cx, |p, _| p.text().len()), 9, "cut does nothing in a password field");
    assert!(cx.read_from_clipboard().is_none());
    cx.simulate_keystrokes("ctrl-a n e u");
    assert_eq!(pw1.read_with(&cx, |p, _| p.text().to_owned()), "neu");
}

#[test]
fn transaction_columns_fit_the_window() {
    use crate::screens::transactions::Columns;
    let fixed = |c: Columns| {
        let shown = [c.account, c.tag].iter().filter(|w| **w > 0.).count();
        #[allow(clippy::cast_precision_loss)]
        let gaps = (shown + 2) as f32 * 16.;
        c.date + c.account + c.tag + c.amount + gaps
    };
    // Window minus rail and padding, minus fixed columns and gaps, leaves room for the name.
    for width in [640., 800., 960., 1280., 1920.] {
        let c = Columns::for_width(width);
        let content = width - 114. - 72. - 40.;
        assert!(content - fixed(c) >= 180., "{width}: name column too narrow ({c:?})");
    }
    assert!(Columns::for_width(1920.).account > 0.);
    assert_eq!(Columns::for_width(800.).tag, 0.);
}

#[test]
fn card_exports_are_recognised_and_asked_after_checking() {
    use restgeld_core::{AccountKind, Money, TransactionData};
    let debit = |iban: Option<&str>| TransactionData {
        amount: Money::from_cents(-500),
        counterparty_iban: iban.map(Into::into),
        ..TransactionData::default()
    };
    let card = [debit(None), debit(None), debit(None), debit(None)];
    let checking = [debit(Some("DE1")), debit(None), debit(None)];
    assert_eq!(crate::import::guess_kind(&card), AccountKind::CreditCard);
    assert_eq!(crate::import::guess_kind(&checking), AccountKind::Checking);
}

#[gpui::test]
fn cancelling_the_new_account_skips_the_file(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    import_gls(&view, &mut cx);
    click(&mut cx, "new-account-cancel");
    let (accounts, row) = view.read_with(&cx, |a, _| (a.ledger.accounts.len(), a.import.rows[0].clone()));
    assert_eq!(accounts, 0);
    assert_eq!((row.new, row.skipped), (0, 1));
}

#[gpui::test]
fn transactions_screen_filters_and_searches(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    import_gls(&view, &mut cx);
    click(&mut cx, "new-account-ok");
    cx.simulate_keystrokes("ctrl-4");
    cx.run_until_parked();
    let all = view.read_with(&cx, |a, _| crate::screens::transactions::filtered(&a.ledger, None, "").len());
    assert_eq!(all, 3);
    let search = view.read_with(&cx, |a, _| a.tx_search.clone());
    type_into(&mut cx, &search, "stadtwerke");
    let hits = view.read_with(&cx, |a, cx| {
        crate::screens::transactions::filtered(&a.ledger, a.tx_filter, a.tx_search.read(cx).text()).len()
    });
    assert_eq!(hits, 1);
    // Newest first.
    let dates =
        view.read_with(&cx, |a, _| a.ledger.transactions.iter().map(|t| t.data.booking_date).collect::<Vec<_>>());
    assert!(dates.windows(2).all(|w| w[0] >= w[1]));
}

#[gpui::test]
fn delete_account_after_confirmation(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");
    import_gls(&view, &mut cx);
    click(&mut cx, "new-account-ok");
    let id = view.read_with(&cx, |a, _| a.ledger.accounts[0].id.0);
    click(&mut cx, Box::leak(format!("delete-{id}").into_boxed_str()));
    click(&mut cx, Box::leak(format!("delete-confirm-{id}").into_boxed_str()));
    assert_eq!(view.read_with(&cx, |a, _| (a.ledger.accounts.len(), a.ledger.transactions.len())), (0, 0));
}

#[gpui::test]
fn a_booking_made_recurring_counts_and_can_be_deleted(cx: &mut TestAppContext) {
    use restgeld_core::detect::{Cadence, UserDecision};
    let _lock = crate::i18n::locale_lock();
    let f = with_demo();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-4");
    // Clicking a booking opens the dialog; Escape closes it.
    let first = view.read_with(&cx, |a, _| {
        let shown = crate::screens::transactions::visible_indices(a, "");
        shown.iter().position(|&i| !a.ledger.transactions[i].is_transfer).unwrap()
    });
    click(&mut cx, Box::leak(format!("tx-row-{first}").into_boxed_str()));
    assert!(view.read_with(&cx, |a, _| a.tx_recurring.is_some()));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(&cx, |a, _| a.tx_recurring.is_none()));

    // A booking in no series becomes a yearly series of its own that counts.
    let id = view.read_with(&cx, |a, _| {
        a.ledger
            .transactions
            .iter()
            .find(|t| !t.is_transfer && t.data.amount.is_negative() && a.analysis.series_of(t.id).is_none())
            .unwrap()
            .id
    });
    view.update(&mut cx, |a, cx| a.open_recurring(id, cx));
    click(&mut cx, "recurring-cadence-5");
    click(&mut cx, "recurring-create");
    let s = view.read_with(&cx, |a, _| a.analysis.series_of(id).cloned()).expect("in its own series");
    assert!(s.manual && s.counts, "{s:?}");
    assert_eq!((s.detected.cadence, s.decision.decision), (Cadence::Yearly, UserDecision::Confirmed));
    assert!(view.read_with(&cx, |a, _| a.tx_recurring.is_none()));

    // Opened again, the dialog offers to delete it.
    view.update(&mut cx, |a, cx| a.open_recurring(id, cx));
    click(&mut cx, "recurring-delete");
    assert!(view.read_with(&cx, |a, _| a.analysis.series_of(id).is_none()));

    // "Edit" in "Detected" offers deleting instead of rejecting an own series.
    view.update(&mut cx, |a, cx| a.open_recurring(id, cx));
    click(&mut cx, "recurring-create");
    cx.simulate_keystrokes("ctrl-2");
    let key = view.read_with(&cx, |a, _| a.analysis.series_of(id).unwrap().key().clone());
    cx.update(|window, app| view.update(app, |a, cx| a.open_series_edit(&key, window, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("edit-reject").is_none());
    click(&mut cx, "edit-delete-own");
    assert!(view.read_with(&cx, |a, _| a.analysis.series_of(id).is_none() && a.review.edit.is_none()));
}

/// A phone bill that differs every month (amounts made up), a remainder after a bonus, a one-off
/// fee on the same contract, and a pharmacy purchase.
fn with_phone_bills() -> Fixture {
    use restgeld_core::{AccountKind, Money, TransactionData};
    let mut f = Fixture::seeded(|s| {
        let acc = s
            .create_account(&restgeld_store::NewAccount {
                identifier: "DE02120300000000202051".into(),
                name: "Girokonto".into(),
                kind: AccountKind::Checking,
                settlement_account: None,
                currency: Currency::EUR,
            })
            .unwrap()
            .id;
        let tx = |(m, day, cents, text): (u32, u32, i64, &str)| {
            let phone = !text.is_empty();
            TransactionData {
                booking_date: chrono::NaiveDate::from_ymd_opt(2026, m, day).unwrap(),
                amount: Money::from_cents(cents),
                currency: "EUR".into(),
                counterparty_name: Some(if phone { "Telefon AG" } else { "Apotheke am Markt" }.into()),
                remittance: Some(if phone { format!("Festnetz Vertragskonto 4711 {text}") } else { "Einkauf".into() }),
                creditor_id: phone.then(|| "DE11ZZZ00000012345".into()),
                mandate_ref: phone.then(|| "TEL-4711".into()),
                ..TransactionData::default()
            }
        };
        let txs: Vec<TransactionData> = [
            (7, 6, -402, "Restbetrag"),
            (8, 6, -4_410, "Rechnung 08.2026"),
            (8, 20, -4_995, "Bereitstellung"),
            (9, 7, -5_290, "Rechnung 09.2026"),
            (10, 6, -4_960, "Rechnung 10.2026"),
            (10, 15, -1_200, ""),
            (11, 7, -5_600, "Rechnung 11.2026"),
        ]
        .into_iter()
        .map(tx)
        .collect();
        let batch = restgeld_store::ImportBatch {
            file_name: "phone.xml",
            file_sha256: "phone",
            transactions: &txs,
            ..restgeld_store::ImportBatch::default()
        };
        s.import_batch(acc, &batch).unwrap();
    });
    f.today = chrono::NaiveDate::from_ymd_opt(2026, 12, 10);
    f
}

#[gpui::test]
fn several_bookings_become_one_series_with_their_mean(cx: &mut TestAppContext) {
    use restgeld_core::detect::{Cadence, RuleAmount};
    let _lock = crate::i18n::locale_lock();
    let (view, mut cx) = with_phone_bills().open(cx);
    cx.simulate_keystrokes("ctrl-4");
    let search = view.read_with(&cx, |a, _| a.tx_search.clone());
    type_into(&mut cx, &search, "telefon");
    cx.run_until_parked();
    let shown = |cx: &VisualTestContext| {
        view.read_with(cx, |a, cx| {
            let search = a.tx_search.read(cx).text().to_owned();
            crate::screens::transactions::visible_indices(a, &search)
                .into_iter()
                .map(|i| a.ledger.transactions[i].clone())
                .collect::<Vec<_>>()
        })
    };
    let rows = shown(&cx);
    assert_eq!(rows.len(), 6, "the phone bookings, newest first");
    // The header box selects what the search shows; the remainder and the fee are unticked.
    click(&mut cx, "tx-select-all");
    assert_eq!(view.read_with(&cx, |a, _| a.tx_selected.len()), 6);
    click(&mut cx, "tx-check-3");
    click(&mut cx, "tx-check-5");
    let chosen: Vec<_> = [0, 1, 2, 4].iter().map(|&i| rows[i].id).collect();
    assert_eq!(view.read_with(&cx, |a, _| a.tx_selected.iter().copied().collect::<Vec<_>>()), {
        let mut c = chosen.clone();
        c.sort();
        c
    });

    click(&mut cx, "tx-selection-recurring");
    let plan = |cx: &VisualTestContext| {
        view.read_with(cx, |a, cx| a.tx_recurring.as_ref().and_then(|f| a.recurring_plan(f, cx)))
    };
    let p = plan(&cx).expect("one counterparty");
    // Auto finds the monthly rhythm; the fee lies in the amount range but was left out.
    view.read_with(&cx, |a, _| {
        let f = a.tx_recurring.as_ref().unwrap();
        assert_eq!((f.cadence, f.amount, f.take_others), (None, RuleAmount::Mean, false));
        assert_eq!(f.target.as_ref().unwrap().rhythm, Some(Cadence::Monthly));
    });
    assert_eq!(p.others, [rows[3].id]);
    assert_eq!((p.rule.min_cents, p.rule.max_cents), (3_969, 6_160));

    // The purpose field starts with the latest text, whose date the others lack: no series yet.
    click(&mut cx, "recurring-purpose-on");
    assert_eq!(plan(&cx).unwrap().missed, 3);
    click(&mut cx, "recurring-create");
    assert!(view.read_with(&cx, |a, _| a.tx_recurring.is_some()), "refused while the text misses bookings");
    let purpose = view.read_with(&cx, |a, _| a.tx_recurring.as_ref().unwrap().purpose.clone());
    cx.simulate_keystrokes("ctrl-a");
    type_into(&mut cx, &purpose, "Festnetz Vertragskonto 4711");
    assert_eq!(plan(&cx).unwrap().missed, 0);
    click(&mut cx, "recurring-create");

    let s = view.read_with(&cx, |a, _| a.analysis.series_of(rows[0].id).cloned()).expect("in the new series");
    assert!(s.manual && s.counts, "{s:?}");
    assert_eq!(s.detected.cadence, Cadence::Monthly);
    assert_eq!(s.amount, restgeld_core::Money::from_cents(-5_065), "mean of the four bills");
    let mut members = s.detected.members.clone();
    members.sort();
    let mut expected = chosen.clone();
    expected.sort();
    assert_eq!(members, expected);
    view.read_with(&cx, |a, _| {
        assert!(a.analysis.series_of(rows[3].id).is_none() && a.analysis.series_of(rows[5].id).is_none());
        assert!(a.tx_recurring.is_none() && a.tx_selected.is_empty());
    });
}

#[gpui::test]
fn bookings_of_different_counterparties_make_no_series(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (view, mut cx) = with_phone_bills().open(cx);
    cx.simulate_keystrokes("ctrl-4");
    click(&mut cx, "tx-select-all");
    click(&mut cx, "tx-selection-recurring");
    view.read_with(&cx, |a, cx| {
        let f = a.tx_recurring.as_ref().unwrap();
        assert_eq!(f.target.as_ref().err(), Some(&crate::screens::transactions::Problem::Several));
        assert!(a.recurring_plan(f, cx).is_none());
    });
    assert!(cx.debug_bounds("recurring-create").is_none());
    // A second click on the header box clears what it selected.
    click(&mut cx, "recurring-cancel");
    click(&mut cx, "tx-select-all");
    assert!(view.read_with(&cx, |a, _| a.tx_selected.is_empty()));
}
