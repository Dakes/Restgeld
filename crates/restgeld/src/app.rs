//! The root view: gate (setup / unlock), rail, screens and title bar.

use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

use chrono::NaiveDate;
use gpui::{
    Context, Decorations, Div, Entity, FocusHandle, FontWeight, KeyDownEvent, SharedString, Subscription, Window,
    WindowDecorations, div, prelude::*, px,
};
use restgeld_core::{AccountId, Currency, TransactionId, detect::SeriesKey};
use restgeld_store::{DbState, Passphrase, SeriesDecision, Store, StoreError};
use rust_i18n::t;

use crate::{
    analysis::{Analysis, AnalysisInput, ForecastPrefs},
    assets::FONT_FAMILY,
    banking::{BankService, BankUi, Fints},
    i18n::Language,
    import::{ImportSession, Ledger},
    screens,
    scrollbar::{self, ScrollArea},
    settings::{DecorationsMode, Settings, SettingsFile},
    text_input::{TextInput, TextInputEvent},
    theme::{Theme, ThemeId},
    ui,
};

/// The app's name wherever a user sees it (app-shell: App name).
pub const APP_NAME: &str = "Restgeld";

/// The window's app ID, which launchers match with the desktop entry's `StartupWMClass`. It
/// stays lower case like the binary, the icon and the data folders.
pub const APP_ID: &str = "restgeld";

/// Content stops growing at this width so lines stay readable on very large screens.
pub const MAX_CONTENT_WIDTH: f32 = 1680.;

/// Width of the navigation rail.
pub const RAIL_WIDTH: f32 = 114.;

/// Space left and right of the screen content.
pub const MAIN_PAD_X: f32 = 36.;

/// The width a screen's content gets in a window `viewport_width` px wide.
pub fn content_width(viewport_width: f32) -> f32 {
    (viewport_width - RAIL_WIDTH - 2. * MAIN_PAD_X).clamp(0., MAX_CONTENT_WIDTH)
}

/// Minimum password length (app-shell: First-run storage choice).
pub const MIN_PASSWORD_LEN: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Detected,
    Planned,
    Transactions,
    Accounts,
    Settings,
}

impl Tab {
    /// Rail order (app-shell: Navigation rail). Ctrl+1..6 follow it.
    pub const ALL: [Tab; 6] =
        [Tab::Overview, Tab::Detected, Tab::Planned, Tab::Transactions, Tab::Accounts, Tab::Settings];

    pub fn icon(self) -> &'static str {
        match self {
            Tab::Overview => "overview",
            Tab::Detected => "detected",
            Tab::Planned => "planned",
            Tab::Transactions => "transactions",
            Tab::Accounts => "accounts",
            Tab::Settings => "settings",
        }
    }

    pub fn label(self) -> SharedString {
        let key = format!("nav.{}", self.icon());
        t!(&key).into_owned().into()
    }
}

/// What stands between the user and the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// First start: pick the language and the currency (in English, one "Continue").
    Welcome {
        language: Language,
        currency: Currency,
    },
    /// No database yet: choose encryption (app-shell: First-run storage choice).
    Setup,
    /// Encrypted database: enter the password (app-shell: Unlock).
    Locked {
        wrong_password: bool,
        confirm_reset: bool,
    },
    /// A password check or database creation is running.
    Busy,
    Ready,
}

/// Inline forms of the "Security" settings section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityForm {
    None,
    ChangePassword,
    Encrypt,
    ConfirmDecrypt,
}

/// What the app needs from the outside world; tests build it with temporary paths.
#[derive(Debug)]
pub struct AppEnv {
    pub data_dir: PathBuf,
    /// An already opened (plain) database, if `Store::probe` found one.
    pub store: Option<Store>,
    pub db_state: DbState,
    pub settings_file: SettingsFile,
    pub settings: Settings,
    /// Fixed "today" for tests and the demo; `None` follows the wall clock.
    pub today: Option<NaiveDate>,
    /// Where an unusable settings file was moved at startup (see `SettingsFile::load_checked`).
    pub settings_set_aside: Option<PathBuf>,
    /// The banks: `FinTS`, or a scripted bank in the tests and the demo.
    pub banking: Arc<dyn BankService>,
}

impl AppEnv {
    /// Probes the data directory and opens a plain database right away.
    pub fn load(data_dir: PathBuf, settings_file: SettingsFile, settings: Settings) -> Result<Self, StoreError> {
        let db_state = Store::probe(&data_dir)?;
        let store = if db_state == DbState::Plain { Some(Store::open(&data_dir, None)?) } else { None };
        Ok(Self {
            data_dir,
            store,
            db_state,
            settings_file,
            settings,
            today: None,
            settings_set_aside: None,
            banking: Arc::new(Fints),
        })
    }
}

#[allow(missing_debug_implementations)] // holds GPUI handles; nothing useful to print
pub struct RestgeldApp {
    pub(crate) focus: FocusHandle,
    pub(crate) tab: Tab,
    pub(crate) settings: Settings,
    settings_file: SettingsFile,
    pub(crate) store: Option<Store>,
    pub(crate) gate: Gate,
    pub(crate) theme: Theme,
    pub(crate) language: Language,
    data_dir: PathBuf,
    fixed_today: Option<NaiveDate>,
    pub(crate) analysis: Analysis,
    pub(crate) pw1: Entity<TextInput>,
    pub(crate) pw2: Entity<TextInput>,
    pub(crate) form_error: Option<SharedString>,
    pub(crate) security_form: SecurityForm,
    pub(crate) security_notice: Option<SharedString>,
    /// Shown above every screen until dismissed (see `AppEnv::settings_set_aside`).
    pub(crate) settings_set_aside: Option<PathBuf>,
    /// The last failed database operation, shown above every screen until dismissed.
    pub(crate) error_notice: Option<SharedString>,
    /// Applied on the next render, where a `Window` is at hand.
    pub(crate) focus_request: Option<FocusTarget>,
    pub(crate) ledger: Ledger,
    pub(crate) import: ImportSession,
    /// Focus the new-account name field on the next render.
    pub(crate) focus_new_account: bool,
    pub(crate) confirm_delete: Option<AccountId>,
    pub(crate) rename: Option<crate::import::RenameForm>,
    /// Focus the rename field on the next render.
    pub(crate) focus_rename: bool,
    pub(crate) balance_form: Option<BalanceForm>,
    pub(crate) tx_filter: Option<AccountId>,
    /// "Transactions" limited to one series (detection-review: Show transactions).
    pub(crate) tx_series: Option<SeriesKey>,
    pub(crate) tx_search: Entity<TextInput>,
    /// Scroll position of the transaction list.
    pub(crate) tx_scroll: ScrollArea,
    /// Scroll position of the screen area right of the rail.
    pub(crate) main_scroll: ScrollArea,
    /// "Make recurring" open on one or more bookings.
    pub(crate) tx_recurring: Option<screens::transactions::RecurringForm>,
    /// Bookings ticked in "Transactions" (detection-review: Select bookings).
    pub(crate) tx_selected: BTreeSet<TransactionId>,
    /// Search field of the currency list (welcome screen and settings).
    pub(crate) currency_search: Entity<TextInput>,
    /// The currency list is open under "Currency" in the settings.
    pub(crate) currency_picker_open: bool,
    /// Scroll position of the currency list; back to the top for each search and opening.
    pub(crate) currency_scroll: ScrollArea,
    pub(crate) overview: screens::overview::OverviewState,
    pub(crate) review: screens::review::ReviewState,
    pub(crate) planned: screens::planned::PlannedState,
    pub(crate) banking: Arc<dyn BankService>,
    pub(crate) banks: BankUi,
    _subscriptions: Vec<Subscription>,
}

/// Inline "Enter balance" form on an account card.
#[derive(Debug)]
pub struct BalanceForm {
    pub account: AccountId,
    pub amount: Entity<TextInput>,
    pub date: Entity<TextInput>,
    pub error: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusTarget {
    Root,
    FirstPassword,
    CurrencySearch,
    ConnectSearch,
    ConnectLogin,
    ConnectPin,
    PinPrompt,
    /// The TAN field of the approval shown.
    Tan,
}

impl RestgeldApp {
    /// `settings.language` and `settings.theme` must already be resolved (see `main`).
    pub fn new(env: AppEnv, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = env.settings.language.unwrap_or_default();
        language.activate();
        let theme = env.settings.theme.unwrap_or(ThemeId::RgLight).theme();
        cx.set_global(theme);
        let gate = match env.db_state {
            DbState::NoDatabase => Gate::Welcome { language, currency: env.settings.currency },
            DbState::Encrypted => Gate::Locked { wrong_password: false, confirm_reset: false },
            DbState::Plain => Gate::Ready,
        };
        let pw1 = cx.new(|cx| TextInput::password(t!("gate.password").to_string(), "pw1", cx));
        let pw2 = cx.new(|cx| TextInput::password(t!("gate.password_repeat").to_string(), "pw2", cx));
        let tx_search = cx.new(|cx| TextInput::plain(t!("tx.search").to_string(), "tx-search", cx));
        // The welcome screen is in English whatever the system language is.
        let search_placeholder = if matches!(gate, Gate::Welcome { .. }) {
            t!("currency.search", locale = "en")
        } else {
            t!("currency.search")
        };
        let currency_search = cx.new(|cx| TextInput::plain(search_placeholder.to_string(), "currency-search", cx));
        let subscriptions = vec![
            cx.subscribe_in(&pw1, window, |this, _, ev, window, cx| this.on_password_event(1, ev, window, cx)),
            cx.subscribe_in(&pw2, window, |this, _, ev, window, cx| this.on_password_event(2, ev, window, cx)),
            cx.subscribe(&tx_search, |_, _, _: &TextInputEvent, cx| cx.notify()),
            cx.subscribe(&currency_search, |this, _, _: &TextInputEvent, cx| {
                this.currency_scroll.to_top();
                cx.notify();
            }),
        ];
        let currency = env.settings.currency;
        let (ledger, error_notice) = match env.store.as_ref().map(|s| Ledger::load(s, currency)) {
            Some(Ok(ledger)) => (ledger, None),
            Some(Err(e)) => {
                log::error!("cannot load data: {e}");
                (Ledger::default(), Some(t!("error.notice", detail = crate::errors::store_error(&e)).into()))
            }
            None => (Ledger::default(), None),
        };
        let mut app = Self {
            focus: cx.focus_handle(),
            tab: Tab::Overview,
            settings: env.settings,
            settings_file: env.settings_file,
            data_dir: env.data_dir,
            store: env.store,
            gate,
            theme,
            language,
            fixed_today: env.today,
            analysis: Analysis::default(),
            pw1,
            pw2,
            form_error: None,
            security_form: SecurityForm::None,
            security_notice: None,
            settings_set_aside: env.settings_set_aside,
            error_notice,
            focus_request: Some(if env.db_state == DbState::Encrypted {
                FocusTarget::FirstPassword
            } else {
                FocusTarget::Root
            }),
            ledger,
            import: ImportSession::default(),
            focus_new_account: false,
            confirm_delete: None,
            rename: None,
            focus_rename: false,
            balance_form: None,
            tx_filter: None,
            tx_series: None,
            tx_recurring: None,
            tx_selected: BTreeSet::new(),
            tx_search,
            tx_scroll: ScrollArea::uniform_list(),
            main_scroll: ScrollArea::default(),
            currency_search,
            currency_picker_open: false,
            currency_scroll: ScrollArea::default(),
            overview: screens::overview::OverviewState::default(),
            review: screens::review::ReviewState::default(),
            planned: screens::planned::PlannedState::default(),
            banking: env.banking,
            banks: BankUi::default(),
            _subscriptions: subscriptions,
        };
        app.after_data_change();
        app.reload_banks();
        if app.gate == Gate::Ready {
            app.fetch_at_start(cx);
        }
        app
    }

    /// Recomputes everything derived from the stored data (detection, forecast). Called after
    /// every import and every decision that changes the data.
    pub fn after_data_change(&mut self) {
        let Some(store) = &self.store else {
            self.analysis = Analysis::default();
            return;
        };
        let started = std::time::Instant::now();
        let input = AnalysisInput::load(
            store,
            &self.ledger.accounts,
            &self.ledger.balances,
            &self.ledger.transactions,
            self.settings.forecast,
            self.currency(),
            self.today(),
        );
        // On a load error the screens keep the last analysis, with a notice.
        let input = match input {
            Ok(input) => input,
            Err(e) => return self.report_store_error("cannot load data for the forecast", &e),
        };
        self.analysis = Analysis::compute(&input);
        // A restored series that received a new booking follows the normal ended rule again.
        let mut failed = None;
        for key in std::mem::take(&mut self.analysis.restore_done) {
            let cleared = store.series_decision(&key).and_then(|mut d| {
                d.restored_at = None;
                store.set_series_decision(&key, &d)
            });
            failed = cleared.err().or(failed);
        }
        if let Some(e) = failed {
            self.report_store_error("cannot clear restore date", &e);
        }
        log::debug!("analysis took {:?}", started.elapsed());
    }

    /// The day the forecast treats as today.
    pub fn today(&self) -> NaiveDate {
        self.fixed_today.unwrap_or_else(|| chrono::Local::now().date_naive())
    }

    /// The local time on [`Self::today`] (`YYYY-MM-DDTHH:MM:SS`), for what a fetch notes: the
    /// next fetch period counts from its date, as the current one does from today.
    pub fn now(&self) -> String {
        let now = chrono::Local::now();
        let day = self.fixed_today.unwrap_or_else(|| now.date_naive());
        format!("{day}T{}", now.format("%H:%M:%S"))
    }

    /// The app's currency (currency: Currency setting).
    pub fn currency(&self) -> Currency {
        self.settings.currency
    }

    /// Switches the currency: the buffer keeps its number, accounts in another currency stop
    /// counting (currency: Accounts in another currency).
    pub fn set_currency(&mut self, currency: Currency, cx: &mut Context<Self>) {
        if self.currency_picker_open {
            self.currency_picker_open = false;
            self.focus_request = Some(FocusTarget::Root);
        }
        self.currency_search.update(cx, TextInput::clear);
        let old = self.settings.currency;
        if currency != old {
            self.settings.forecast.rescale_buffer(old, currency);
            self.settings.currency = currency;
            self.save_settings();
            // The buffer field shows the stored number; give it the new currency's writing.
            if let Some(field) = self.planned.buffer.get() {
                let text = screens::planned::widgets::amount_input_text(
                    restgeld_core::Money::from_cents(self.settings.forecast.buffer_cents),
                    currency,
                    self.language,
                );
                field.input.update(cx, |i, cx| i.set_text(text, cx));
            }
            // Filters, selections and open forms name accounts, bookings and series of the old
            // currency, and forms read amounts with its decimals.
            self.tx_filter = None;
            self.tx_series = None;
            self.tx_selected.clear();
            self.tx_recurring = None;
            self.balance_form = None;
            self.planned.panel = None;
            self.review.edit = None;
            self.review.merge = None;
            // A closed form may have held the focus; keys must still reach the app.
            self.focus_request = Some(FocusTarget::Root);
            self.reload_ledger();
        }
        cx.notify();
    }

    /// Opens or closes the currency list under "Currency" in the settings.
    pub fn toggle_currency_picker(&mut self, cx: &mut Context<Self>) {
        self.currency_picker_open = !self.currency_picker_open;
        self.currency_search.update(cx, TextInput::clear);
        self.currency_scroll.to_top();
        self.focus_request =
            Some(if self.currency_picker_open { FocusTarget::CurrencySearch } else { FocusTarget::Root });
        cx.notify();
    }

    /// Name of the series a transaction belongs to (transaction-list: Series tags).
    pub fn series_name_for(&self, tx: restgeld_core::TransactionId) -> Option<String> {
        self.analysis.series_of(tx).map(|s| s.name.clone())
    }

    /// Stores a series decision and recomputes everything.
    pub fn update_series_decision(
        &mut self,
        key: &SeriesKey,
        change: impl FnOnce(&mut SeriesDecision),
        cx: &mut Context<Self>,
    ) {
        let Some(store) = &self.store else { return };
        let saved = store.series_decision(key).and_then(|mut d| {
            change(&mut d);
            store.set_series_decision(key, &d)
        });
        if let Err(e) = saved {
            self.report_store_error("cannot save series decision", &e);
        }
        self.after_data_change();
        cx.notify();
    }

    /// Changes the forecast or detection settings, saves them and recomputes.
    pub fn update_forecast_prefs(&mut self, change: impl FnOnce(&mut ForecastPrefs), cx: &mut Context<Self>) {
        change(&mut self.settings.forecast);
        self.save_settings();
        self.after_data_change();
        cx.notify();
    }

    /// Opens "Transactions" filtered to one series' transactions.
    pub fn show_series_transactions(&mut self, key: SeriesKey, cx: &mut Context<Self>) {
        self.tx_series = Some(key);
        self.tx_filter = None;
        self.select(Tab::Transactions, cx);
    }

    pub fn set_tx_filter(&mut self, account: Option<AccountId>, cx: &mut Context<Self>) {
        self.tx_series = None;
        self.tx_filter = account;
        cx.notify();
    }

    pub fn open_balance_form(&mut self, account: AccountId, cx: &mut Context<Self>) {
        // Prefilled like the field's hint asks for it in each language.
        let format = if self.language == Language::De { "%d.%m.%Y" } else { "%Y-%m-%d" };
        let today = self.today().format(format).to_string();
        let amount = cx.new(|cx| TextInput::plain(t!("accounts.balance.amount").to_string(), "balance-amount", cx));
        let date = cx.new(|cx| {
            let mut i = TextInput::plain(t!("accounts.balance.date").to_string(), "balance-date", cx);
            i.set_text(today, cx);
            i
        });
        self.balance_form = Some(BalanceForm { account, amount, date, error: None });
        cx.notify();
    }

    pub fn save_manual_balance(&mut self, cx: &mut Context<Self>) {
        let currency = self.currency();
        let Some(form) = self.balance_form.as_mut() else { return };
        let amount = screens::accounts::parse_amount(form.amount.read(cx).text(), currency);
        let date = screens::accounts::parse_date(form.date.read(cx).text());
        let (Some(amount), Some(date)) = (amount, date) else {
            form.error = Some(t!("accounts.balance.invalid").to_string().into());
            cx.notify();
            return;
        };
        if let Some(Err(e)) = self.store.as_ref().map(|s| s.set_manual_balance(form.account, date, amount)) {
            // The form stays open with the reason, so nothing typed is lost.
            form.error = Some(crate::errors::store_error(&e).into());
            log::error!("cannot save balance: {e}");
            cx.notify();
            return;
        }
        self.balance_form = None;
        self.reload_ledger();
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn gate(&self) -> &Gate {
        &self.gate
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    pub fn select(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.gate != Gate::Ready {
            return;
        }
        self.tab = tab;
        self.tx_recurring = None;
        // The currency list belongs to the settings; left open it would catch the next Escape.
        self.currency_picker_open = false;
        cx.notify();
    }

    /// Cards under "To review" (rail badge).
    pub fn review_count(&self) -> usize {
        self.analysis.review_count()
    }

    pub(crate) fn save_settings(&mut self) {
        if let Err(e) = self.settings_file.save(&self.settings) {
            log::error!("cannot save settings to {}: {e}", self.settings_file.path().display());
            self.error_notice =
                Some(t!("error.notice", detail = crate::errors::store_error(&StoreError::Io(e))).into());
        }
    }

    /// A database operation failed: logged, and shown until dismissed, so the user does not take
    /// an unsaved change for a saved one.
    pub(crate) fn report_store_error(&mut self, what: &str, e: &StoreError) {
        log::error!("{what}: {e}");
        self.error_notice = Some(t!("error.notice", detail = crate::errors::store_error(e)).into());
    }

    pub fn set_theme(&mut self, id: ThemeId, cx: &mut Context<Self>) {
        self.settings.theme = Some(id);
        self.theme = id.theme();
        cx.set_global(self.theme);
        self.save_settings();
        cx.notify();
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.settings.language = Some(lang);
        self.language = lang;
        lang.activate();
        // Placeholders were set at creation; give them the new language too.
        self.pw1.update(cx, |i, _| i.set_placeholder(t!("gate.password").to_string()));
        self.pw2.update(cx, |i, _| i.set_placeholder(t!("gate.password_repeat").to_string()));
        self.tx_search.update(cx, |i, _| i.set_placeholder(t!("tx.search").to_string()));
        self.currency_search.update(cx, |i, _| i.set_placeholder(t!("currency.search").to_string()));
        self.save_settings();
        cx.notify();
    }

    pub fn set_decorations(&mut self, mode: DecorationsMode, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.decorations = mode;
        window.request_decorations(requested_decorations(mode));
        self.save_settings();
        cx.notify();
    }

    // ---------------------------------------------------------------- passwords

    fn clear_passwords(&mut self, cx: &mut Context<Self>) {
        self.pw1.update(cx, TextInput::clear);
        self.pw2.update(cx, TextInput::clear);
    }

    fn on_password_event(&mut self, field: u8, ev: &TextInputEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Changed => {
                if self.form_error.is_some() || matches!(self.gate, Gate::Locked { wrong_password: true, .. }) {
                    self.form_error = None;
                    if let Gate::Locked { wrong_password, .. } = &mut self.gate {
                        *wrong_password = false;
                    }
                    cx.notify();
                }
            }
            TextInputEvent::Submit => match (&self.gate, field) {
                (Gate::Locked { .. }, _) => self.unlock(cx),
                (Gate::Setup, 2) => self.setup_encrypted(cx),
                (Gate::Ready, 2) => self.submit_security_form(cx),
                _ => {}
            },
        }
    }

    /// Both fields equal and long enough, or the error text.
    fn new_password(&self, cx: &Context<Self>) -> Result<Passphrase, SharedString> {
        let a = self.pw1.read(cx).text();
        let b = self.pw2.read(cx).text();
        if a.chars().count() < MIN_PASSWORD_LEN {
            return Err(t!("gate.error.short", n = MIN_PASSWORD_LEN).to_string().into());
        }
        if a != b {
            return Err(t!("gate.error.mismatch").to_string().into());
        }
        Ok(Passphrase::new(a))
    }

    /// Opens or creates the database on the background executor, then enters the app.
    fn finish_with(
        &mut self,
        job: impl FnOnce() -> Result<Store, StoreError> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let previous = self.gate.clone();
        self.gate = Gate::Busy;
        cx.notify();
        let task = cx.background_spawn(async move { job() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(store) => {
                        this.store = Some(store);
                        this.reload_ledger();
                        this.gate = Gate::Ready;
                        this.tab = Tab::Overview;
                        this.focus_request = Some(FocusTarget::Root);
                        // After unlocking, never before (bank-sync: Fetch at start).
                        this.fetch_at_start(cx);
                    }
                    Err(StoreError::WrongPassphrase) => {
                        this.gate = Gate::Locked { wrong_password: true, confirm_reset: false };
                        this.focus_request = Some(FocusTarget::FirstPassword);
                    }
                    Err(e) => {
                        log::error!("database: {e}");
                        this.form_error = Some(crate::errors::store_error(&e).into());
                        this.gate = previous;
                        this.focus_request = Some(FocusTarget::FirstPassword);
                    }
                }
                this.clear_passwords(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn setup_encrypted(&mut self, cx: &mut Context<Self>) {
        match self.new_password(cx) {
            Ok(pw) => {
                let dir = self.data_dir.clone();
                self.form_error = None;
                self.finish_with(move || Store::create(&dir, Some(pw)), cx);
            }
            Err(e) => {
                self.form_error = Some(e);
                cx.notify();
            }
        }
    }

    pub fn setup_plain(&mut self, cx: &mut Context<Self>) {
        let dir = self.data_dir.clone();
        self.form_error = None;
        self.finish_with(move || Store::create(&dir, None), cx);
    }

    pub fn unlock(&mut self, cx: &mut Context<Self>) {
        let pw = Passphrase::new(self.pw1.read(cx).text());
        let dir = self.data_dir.clone();
        self.finish_with(move || Store::open(&dir, Some(pw)), cx);
    }

    pub fn ask_reset(&mut self, confirm: bool, cx: &mut Context<Self>) {
        if let Gate::Locked { confirm_reset, .. } = &mut self.gate {
            *confirm_reset = confirm;
            self.focus_request = Some(if confirm { FocusTarget::Root } else { FocusTarget::FirstPassword });
            cx.notify();
        }
    }

    /// Forgotten password: delete database and settings, start over (app-shell: reset).
    pub fn reset_everything(&mut self, cx: &mut Context<Self>) {
        self.store = None;
        self.banks = BankUi::default();
        if let Err(e) = Store::reset(&self.data_dir, self.settings_file.path()) {
            log::error!("reset failed: {e}");
            self.form_error = Some(crate::errors::store_error(&StoreError::Io(e)).into());
        }
        // Keep language, currency and theme for this session; they are re-saved after setup.
        self.settings.decorations = DecorationsMode::default();
        self.gate = Gate::Welcome { language: self.language, currency: self.currency() };
        self.currency_search.update(cx, |i, cx| {
            i.set_placeholder(t!("currency.search", locale = "en").to_string());
            i.clear(cx);
        });
        self.focus_request = Some(FocusTarget::Root);
        self.clear_passwords(cx);
        cx.notify();
    }

    /// Picks the language on the welcome screen (shown in English whatever is picked).
    pub fn choose_welcome_language(&mut self, language: Language, cx: &mut Context<Self>) {
        if let Gate::Welcome { language: l, .. } = &mut self.gate {
            *l = language;
            cx.notify();
        }
    }

    /// Picks the currency on the welcome screen (currency: Currency on the welcome screen).
    pub fn choose_welcome_currency(&mut self, currency: Currency, cx: &mut Context<Self>) {
        if let Gate::Welcome { currency: c, .. } = &mut self.gate {
            *c = currency;
            cx.notify();
        }
    }

    /// "Continue" on the welcome screen: apply language and currency, then the storage choice.
    pub fn finish_welcome(&mut self, cx: &mut Context<Self>) {
        let Gate::Welcome { language, currency } = self.gate else { return };
        self.set_language(language, cx);
        self.set_currency(currency, cx);
        self.gate = Gate::Setup;
        self.focus_request = Some(FocusTarget::FirstPassword);
        cx.notify();
    }

    // ---------------------------------------------------------------- security settings

    pub fn open_security_form(&mut self, form: SecurityForm, cx: &mut Context<Self>) {
        self.security_form = form;
        self.form_error = None;
        self.security_notice = None;
        self.focus_request = Some(match form {
            SecurityForm::ChangePassword | SecurityForm::Encrypt => FocusTarget::FirstPassword,
            SecurityForm::None | SecurityForm::ConfirmDecrypt => FocusTarget::Root,
        });
        self.clear_passwords(cx);
        cx.notify();
    }

    /// A fetch runs or waits, an import runs, or a bank dialog is open: each goes on with the open
    /// database, which a change of the encryption takes away for a while.
    pub fn database_in_use(&self) -> bool {
        self.banks.run.is_some()
            || !self.banks.queue.is_empty()
            || self.banks.pin_prompt.is_some()
            || self.banks.connect.is_some()
            || self.import.running
    }

    /// Changes the password or turns encryption on or off on the background executor: key
    /// derivation and the copy of the whole database would freeze the window. Refused while the
    /// database is in use; the form says why.
    pub fn submit_security_form(&mut self, cx: &mut Context<Self>) {
        if self.database_in_use() {
            cx.notify();
            return;
        }
        let form = self.security_form;
        let pw = match form {
            SecurityForm::None => return,
            SecurityForm::ChangePassword | SecurityForm::Encrypt => match self.new_password(cx) {
                Ok(pw) => Some(pw),
                Err(e) => {
                    self.form_error = Some(e);
                    cx.notify();
                    return;
                }
            },
            SecurityForm::ConfirmDecrypt => None,
        };
        let Some(mut store) = self.store.take() else {
            log::error!("security form submitted without an open database");
            return;
        };
        self.gate = Gate::Busy;
        cx.notify();
        let task = cx.background_spawn(async move {
            let result = match pw {
                Some(pw) if form == SecurityForm::ChangePassword => store.change_passphrase(pw),
                Some(pw) => store.encrypt(pw),
                None => store.decrypt(),
            };
            (store, result)
        });
        cx.spawn(async move |this, cx| {
            let (store, result) = task.await;
            let _ = this.update(cx, |this, cx| {
                this.store = Some(store);
                this.gate = Gate::Ready;
                // Turning encryption off took the remembered PINs with it.
                this.reload_banks();
                match result {
                    Ok(()) => {
                        let notice = match form {
                            SecurityForm::ChangePassword => t!("security.done.changed"),
                            SecurityForm::Encrypt => t!("security.done.encrypted"),
                            SecurityForm::ConfirmDecrypt | SecurityForm::None => t!("security.done.decrypted"),
                        };
                        this.security_form = SecurityForm::None;
                        this.security_notice = Some(notice.to_string().into());
                        this.form_error = None;
                        this.focus_request = Some(FocusTarget::Root);
                        this.clear_passwords(cx);
                    }
                    Err(e) => {
                        log::error!("security change failed: {e}");
                        this.form_error = Some(crate::errors::store_error(&e).into());
                        let with_password = matches!(form, SecurityForm::ChangePassword | SecurityForm::Encrypt);
                        this.focus_request =
                            Some(if with_password { FocusTarget::FirstPassword } else { FocusTarget::Root });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---------------------------------------------------------------- rendering

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        // The bank dialogs, topmost first; a text field without selection lets Escape through.
        if k.key == "escape" && self.close_bank_dialog(cx) {
            cx.stop_propagation();
            return;
        }
        // "Make recurring" has no text field to hold the focus, so Escape arrives here.
        if self.tx_recurring.is_some() && k.key == "escape" {
            self.close_recurring(cx);
            cx.stop_propagation();
            return;
        }
        if self.currency_picker_open && k.key == "escape" {
            self.toggle_currency_picker(cx);
            cx.stop_propagation();
            return;
        }
        if matches!(self.gate, Gate::Welcome { .. }) && k.key == "enter" {
            self.finish_welcome(cx);
            cx.stop_propagation();
            return;
        }
        if k.modifiers.control
            && !k.modifiers.alt
            && !k.modifiers.shift
            && let Some(n) = k.key.parse::<usize>().ok().filter(|n| (1..=Tab::ALL.len()).contains(n))
        {
            self.select(Tab::ALL[n - 1], cx);
            cx.stop_propagation();
        }
    }

    fn draws_title_bar(&self, window: &Window) -> bool {
        match self.settings.decorations {
            DecorationsMode::Hide => false,
            DecorationsMode::Show => true,
            DecorationsMode::Auto => matches!(window.window_decorations(), Decorations::Client { .. }),
        }
    }

    fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let locked = self.gate != Gate::Ready;
        let review_count = self.review_count();
        let tab_button = |tab: Tab, cx: &mut Context<Self>| {
            let active = self.tab == tab && !locked;
            let color = if active { t.rail_active } else { t.rail_ink };
            div()
                .id(SharedString::from(format!("tab-{}", tab.icon())))
                .debug_selector(move || format!("tab-{}", tab.icon()))
                .relative()
                // Wide enough that the longest label, German "Einstellungen", keeps a margin.
                .w(px(98.))
                .h(px(76.))
                .px(px(6.))
                .rounded(px(18.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .when(locked, |d| d.opacity(0.35))
                .when(!locked, gpui::Styled::cursor_pointer)
                .when(active, |d| d.bg(t.rail_pill))
                .when(!active && !locked, |d| d.hover(|s| s.text_color(t.rail_active).bg(t.rail_pill.opacity(0.5))))
                .on_click(cx.listener(move |this, _, _, cx| this.select(tab, cx)))
                .child(ui::icon_el(tab.icon(), 28., color))
                .child(tab.label())
                .when(tab == Tab::Detected && review_count > 0 && !locked, |d| {
                    d.child(
                        div()
                            .id("review-badge")
                            .debug_selector(|| "review-badge".into())
                            .absolute()
                            .top(px(7.))
                            .right(px(20.))
                            .min_w(px(20.))
                            .h(px(20.))
                            .px(px(6.))
                            .rounded(px(10.))
                            .bg(t.warn)
                            .text_color(gpui::rgb(0x1B2232))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(review_count.to_string()),
                    )
                })
        };
        let mut rail = div()
            .w(px(RAIL_WIDTH))
            .flex_none()
            .h_full()
            .bg(t.rail)
            .flex()
            .flex_col()
            .items_center()
            .pt(px(14.))
            .pb(px(16.))
            .gap(px(6.));
        for tab in &Tab::ALL[..5] {
            rail = rail.child(tab_button(*tab, cx));
        }
        rail.child(div().flex_1()).child(tab_button(Tab::Settings, cx))
    }

    /// The settings file was unusable and moved aside: say so until dismissed.
    fn settings_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let path = self.settings_set_aside.as_ref()?;
        let dismiss = cx.listener(|this, _, _, cx| {
            this.settings_set_aside = None;
            cx.notify();
        });
        let text = t!("settings.set_aside", path = path.display()).to_string();
        Some(self.notice_card(text, "settings-set-aside-ok", Box::new(dismiss)))
    }

    /// The last failed database operation (see [`Self::report_store_error`]).
    fn error_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let text = self.error_notice.clone()?;
        let dismiss = cx.listener(|this, _, _, cx| {
            this.error_notice = None;
            cx.notify();
        });
        Some(self.notice_card(text.to_string(), "error-notice-ok", Box::new(dismiss)))
    }

    /// Escape on a bank dialog: the PIN question, the approval of a fetch, the connect dialog.
    fn close_bank_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        if self.banks.pin_prompt.is_some() {
            self.cancel_pin(cx);
            return true;
        }
        if let Some(run) = &self.banks.run
            && run.show_dialog
        {
            let id = run.connection;
            self.cancel_fetch(id, cx);
            return true;
        }
        if self.banks.connect.is_some() {
            self.close_connect(cx);
            return true;
        }
        false
    }

    fn notice_card(&self, text: String, ok: &'static str, dismiss: ui::ClickHandler) -> Div {
        let t = self.theme;
        ui::card(&t)
            .mb(px(20.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(div().flex_1().min_w_0().text_size(px(14.)).child(text))
            .child(ui::button(&t, ok, t!("settings.set_aside.ok").to_string(), dismiss))
    }
}

/// What to ask the compositor for, per setting (design D7).
pub fn requested_decorations(mode: DecorationsMode) -> WindowDecorations {
    match mode {
        DecorationsMode::Show => WindowDecorations::Client,
        DecorationsMode::Auto | DecorationsMode::Hide => WindowDecorations::Server,
    }
}

impl Render for RestgeldApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        if std::mem::take(&mut self.focus_new_account)
            && let Some(d) = &self.import.asking
        {
            let f = d.name.read(cx).focus_handle_ref().clone();
            window.focus(&f, cx);
        }
        if std::mem::take(&mut self.focus_rename)
            && let Some(r) = &self.rename
        {
            let f = r.input.read(cx).focus_handle_ref().clone();
            window.focus(&f, cx);
        }
        match self.focus_request.take() {
            Some(FocusTarget::Root) => window.focus(&self.focus, cx),
            Some(FocusTarget::FirstPassword) => {
                let f = self.pw1.read(cx).focus_handle_ref().clone();
                window.focus(&f, cx);
            }
            Some(FocusTarget::CurrencySearch) => {
                let f = self.currency_search.read(cx).focus_handle_ref().clone();
                window.focus(&f, cx);
            }
            Some(target) => {
                if let Some(input) = screens::banks::focus_input(self, target) {
                    let f = input.read(cx).focus_handle_ref().clone();
                    window.focus(&f, cx);
                }
            }
            None => {}
        }
        // "Transactions" fills the window height with its own scrolling list; other screens scroll.
        let fills_height =
            self.gate == Gate::Ready && self.tab == Tab::Transactions && !self.ledger.accounts.is_empty();
        let notice: Vec<Div> = if self.gate == Gate::Ready {
            self.settings_notice(cx)
                .into_iter()
                .chain(self.error_notice(cx))
                .chain(screens::banks::approval_notice(self, cx))
                .chain(screens::banks::new_accounts_notices(self, cx))
                .collect()
        } else {
            vec![]
        };
        let content = match (&self.gate, self.tab) {
            (Gate::Ready, Tab::Settings) => screens::settings::render(self, window, cx).into_any_element(),
            (Gate::Ready, Tab::Accounts) => screens::accounts::render(self, window, cx).into_any_element(),
            (Gate::Ready, Tab::Transactions) if !self.ledger.accounts.is_empty() => {
                screens::transactions::render(self, window, cx).into_any_element()
            }
            (Gate::Ready, tab) if self.ledger.accounts.is_empty() => screens::empty(self, tab, cx).into_any_element(),
            (Gate::Ready, Tab::Overview) => screens::overview::render(self, window, cx).into_any_element(),
            (Gate::Ready, Tab::Detected) => screens::review::render(self, window, cx).into_any_element(),
            (Gate::Ready, Tab::Planned) => screens::planned::render(self, window, cx).into_any_element(),
            (Gate::Ready, tab) => screens::placeholder(&t, tab).into_any_element(),
            _ => screens::gate::render(self, window, cx).into_any_element(),
        };
        div()
            .id("restgeld")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.paper)
            .font_family(FONT_FAMILY)
            .text_size(px(15.))
            .text_color(t.ink)
            .when(self.draws_title_bar(window), |d| d.child(ui::title_bar(&t, APP_NAME, window)))
            .child(
                div().flex().flex_1().min_h_0().child(self.rail(cx)).child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(
                            div()
                                .id("main")
                                .size_full()
                                .when(!fills_height, |d| self.main_scroll.track(d))
                                .px(px(MAIN_PAD_X))
                                .py(px(30.))
                                .child(
                                    div()
                                        .w_full()
                                        .max_w(px(MAX_CONTENT_WIDTH))
                                        .when(fills_height, |d| d.h_full().flex().flex_col())
                                        .children(notice)
                                        .child(content),
                                ),
                        )
                        .when(!fills_height, |d| d.child(scrollbar::scrollbar(&t, &self.main_scroll, "main", 0.))),
                ),
            )
            .children(screens::accounts::new_account_dialog(self, cx))
            .children(screens::banks::dialogs(self, window, cx))
    }
}
