# app-shell Specification

## Purpose

The application frame every screen lives in: navigation, appearance, language, window handling,
where data is kept and how the user is told about it.

## Requirements

### Requirement: Navigation rail
The window SHALL show a left rail with large icon tabs, each with an icon and a text label, in this order: Overview, Detected, Planned, Transactions, Accounts, and Settings pinned to the bottom. Exactly one tab SHALL be marked active. Ctrl+1 to Ctrl+6 SHALL select the tabs in rail order.

#### Scenario: Rail content at start
- **WHEN** the app starts
- **THEN** the rail shows the six tabs in the stated order and "Overview" is active

#### Scenario: Keyboard switching
- **WHEN** the user presses Ctrl+4
- **THEN** the "Transactions" screen is shown and its tab is marked active

### Requirement: Instant screen switching
Selecting a tab SHALL show its screen within the next frame. The active-tab highlight SHALL move without a sliding animation. The incoming screen MAY fade in, and that fade MUST NOT exceed 150 ms.

#### Scenario: Switching tabs
- **WHEN** the user clicks "Accounts" while "Overview" is active
- **THEN** the highlight appears on "Accounts" immediately and the accounts screen is fully visible within 150 ms

### Requirement: Review badge
The "Detected" tab SHALL show a badge with the number of detections waiting for review and SHALL hide the badge when that number is zero.

#### Scenario: Pending detections
- **WHEN** three detections are waiting for review
- **THEN** the "Detected" tab shows a badge reading 3

#### Scenario: Nothing to review
- **WHEN** no detection is waiting for review
- **THEN** the "Detected" tab shows no badge

### Requirement: Themes
The app SHALL offer six themes: Restgeld Light, Restgeld Dark, Catppuccin Latte, Catppuccin Frappé, Catppuccin Macchiato and Catppuccin Mocha. The two Restgeld themes SHALL be named in the UI language (German: Restgeld Hell, Restgeld Dunkel). The settings screen SHALL show each as a swatch. Choosing a theme SHALL restyle the whole window at once and SHALL persist across restarts.

#### Scenario: Change theme
- **WHEN** the user picks "Catppuccin Mocha" in the settings
- **THEN** every screen uses the Mocha palette without a restart

#### Scenario: Theme survives restart
- **WHEN** the user picked "Restgeld Dark" and restarts the app
- **THEN** the app opens in "Restgeld Dark"

### Requirement: Default theme
On first start the app SHALL choose Restgeld Dark when the desktop reports a dark preference and Restgeld Light otherwise.

#### Scenario: Dark desktop
- **WHEN** the app starts for the first time on a desktop that reports a dark appearance
- **THEN** the theme is Restgeld Dark

### Requirement: Interface language
Every user-visible text, error messages included, SHALL come from a translation catalogue with German and English entries. On first start the language SHALL be German when the system locale starts with "de" and English otherwise. The user SHALL be able to switch language in the settings; the switch SHALL apply without restart and SHALL persist.

#### Scenario: English system
- **WHEN** the app starts for the first time with locale en_GB.UTF-8
- **THEN** the rail labels read Overview, Detected, Planned, Transactions, Accounts, Settings

#### Scenario: Switch at runtime
- **WHEN** the user switches from German to English in the settings
- **THEN** all visible texts change to English immediately and numbers and dates use English formatting

#### Scenario: Error in the UI language
- **WHEN** the language is English and an imported file is a pain.001 document
- **THEN** its import result reads "Not a supported statement format (…)" in English, not in German

### Requirement: Locale-aware formatting
Amounts SHALL be shown in the app's currency (currency: Amounts in the currency) with the active language's decimal mark, thousands grouped by a no-break space, a typographic minus sign for negative values and tabular figures. Dates SHALL use the active language's format.

#### Scenario: German amount
- **WHEN** the language is German and an amount of -1234.50 EUR is shown
- **THEN** it reads "−1 234,50 €"

#### Scenario: English amount
- **WHEN** the language is English and the same amount is shown
- **THEN** it reads "−€1 234.50"

### Requirement: Window decorations
The setting "Title bar" SHALL offer Automatic, Show and Hide, default Automatic. In Automatic the app SHALL request server-side decorations and SHALL draw its own title bar with minimize, maximize and close only when the desktop declines. Show SHALL always draw it; Hide SHALL never draw it.

#### Scenario: Compositor draws decorations
- **WHEN** the setting is Automatic and the compositor accepts server-side decorations (e.g. niri with prefer-no-csd, KDE)
- **THEN** restgeld draws no title bar of its own

#### Scenario: Compositor declines
- **WHEN** the setting is Automatic and the compositor requires client-side decorations (e.g. GNOME)
- **THEN** restgeld draws a title bar with minimize, maximize and close buttons that work

#### Scenario: Forced off
- **WHEN** the setting is Hide
- **THEN** no title bar is drawn whatever the compositor reports

### Requirement: Data location
The app SHALL keep its database in the platform data directory (on Linux `$XDG_DATA_HOME/restgeld`, default `~/.local/share/restgeld`; on Windows `%APPDATA%\restgeld\data`) and its settings in the platform config directory. The command-line option `--data-dir <path>` and the variable `RESTGELD_DATA_DIR` SHALL override the data directory, the option taking precedence.

#### Scenario: Default location on Linux
- **WHEN** the app starts without override and XDG_DATA_HOME is unset
- **THEN** the database is created under ~/.local/share/restgeld

#### Scenario: Override
- **WHEN** the app starts with --data-dir /tmp/rg-test
- **THEN** the database is created under /tmp/rg-test and ~/.local/share/restgeld is not touched

### Requirement: First-run storage choice
When the data directory holds no database, the app SHALL show a setup screen naming the full data path and offering "Encrypt with a password" (recommended) or "Continue without password". It SHALL state that a forgotten password cannot be recovered and that without a password the data is stored unencrypted. Nothing else SHALL be usable until a choice is made.

#### Scenario: First start
- **WHEN** the app starts with an empty data directory
- **THEN** the setup screen shows the path and both options, and the rail cannot be used

#### Scenario: Choose a password
- **WHEN** the user enters the same password of at least 8 characters twice and chooses encryption
- **THEN** the database is created encrypted and the app opens on "Overview"

#### Scenario: Passwords differ
- **WHEN** the two password fields differ or the password is shorter than 8 characters
- **THEN** no database is created and the field explains the problem

#### Scenario: Without password
- **WHEN** the user chooses "Continue without password"
- **THEN** the database is created unencrypted and the setup screen does not appear on the next start

### Requirement: Database encryption
An encrypted database SHALL be encrypted as a whole file with a key derived from the password, so that no bank data, setting or file name inside it is readable without the password.

#### Scenario: File at rest
- **WHEN** an encrypted database is opened with a generic SQLite tool without the password
- **THEN** the tool reports that the file is not a database

### Requirement: Unlock
When the database is encrypted, the app SHALL start on an unlock screen with a password field and "Unlock". A wrong password SHALL show "Wrong password" and keep the screen; the correct one SHALL open the app. Nothing else SHALL be usable while locked.

#### Scenario: Wrong password
- **WHEN** the user enters a wrong password
- **THEN** "Wrong password" is shown, the field is cleared and the app stays locked

#### Scenario: Correct password
- **WHEN** the user enters the right password and presses Enter
- **THEN** the app opens on "Overview"

### Requirement: Forgotten password reset
The unlock screen SHALL offer "Forgot your password?". It SHALL explain that the password cannot be recovered and that resetting deletes all data and settings, and SHALL require confirming with a button labelled "Delete everything and start over". Confirming SHALL delete the database and settings and return to the setup screen.

#### Scenario: Reset
- **WHEN** the user confirms the reset on the unlock screen
- **THEN** the database file and the settings file are deleted and the setup screen appears

#### Scenario: Cancel
- **WHEN** the user opens the reset explanation and cancels
- **THEN** nothing is deleted and the unlock screen is shown again

### Requirement: Security settings
The settings screen SHALL have a section "Security" showing whether the database is encrypted. An encrypted database SHALL offer "Change password" and "Turn encryption off"; an unencrypted one "Encrypt with a password". Each change SHALL keep all data and SHALL take effect at the next start's unlock. If replacing the database file fails, the previous database SHALL stay open and usable.

#### Scenario: Change password
- **WHEN** the user sets a new password in the settings and restarts
- **THEN** only the new password unlocks the database and all data is still there

#### Scenario: Encrypt later
- **WHEN** a user who chose "Continue without password" turns on encryption with a password
- **THEN** the database file is replaced by an encrypted copy with the same data

#### Scenario: File swap fails
- **WHEN** the user turns on encryption and replacing the database file with the encrypted copy fails
- **THEN** the form shows the error, the database stays unencrypted, and all data can still be read and changed without a restart

### Requirement: Background work
Changing the password and turning encryption on or off SHALL run in the background while the window shows the busy screen ("One moment …"). Imports SHALL store statements, link transfers and reload the data on a background thread with a second database connection, so the window keeps responding.

#### Scenario: Encrypting a large database
- **WHEN** the user turns on encryption
- **THEN** the window shows "One moment …" until the encrypted copy is in place, and then the settings screen with "Database encrypted. From the next start restgeld asks for the password."

#### Scenario: Large import
- **WHEN** the user imports a large export of a known account
- **THEN** the window keeps drawing and responding while the statements are stored, and every screen shows the new data when it is done

### Requirement: Settings persistence
Settings changed in the app SHALL be saved immediately and SHALL survive restarts. A missing settings file SHALL give defaults. An invalid value SHALL take its default while the other values are kept. When any value was invalid, or the file is unreadable or no TOML, the app SHALL first rename the file to settings.toml.invalid and show a notice above every screen until dismissed ("Got it"). The app SHALL start whatever the file holds.

#### Scenario: Corrupt settings file
- **WHEN** the settings file contains content that is no TOML
- **THEN** the app starts with default settings, logs a warning, renames the file to settings.toml.invalid and shows a notice above every screen until the user clicks "Got it"

#### Scenario: One invalid value
- **WHEN** the settings file sets the language to English, the buffer to 2,500 EUR and the theme to "neon"
- **THEN** the app starts in English with a buffer of 2,500 EUR and the default theme, and the notice says that restgeld uses the defaults for the invalid values and kept the old file as settings.toml.invalid

### Requirement: Error notice
When a database operation fails, a notice above every screen SHALL say "That did not work: <reason> Your last change may not be saved." until dismissed ("Got it"). The planned entry panel, the manual balance form and the "Make recurring" dialog SHALL stay open with what was typed or selected when saving them fails; the balance form SHALL show the reason in itself.

#### Scenario: Saving a planned entry fails
- **WHEN** the database cannot be written while the user saves a new planned entry
- **THEN** the panel stays open with the typed values, and a notice above the screen starts with "That did not work:" until the user clicks "Got it"

### Requirement: Window cannot open
When the window cannot be opened at start, for example because no usable graphics driver is found, the app SHALL print the reason and exit with an error code instead of running on without a window.

#### Scenario: No graphics driver
- **WHEN** restgeld starts on a system whose Vulkan driver cannot be loaded
- **THEN** it prints "cannot open the window" with the reason and exits with a non-zero code

### Requirement: Text input
Text fields SHALL behave as usual. A click SHALL put the cursor where it lands; dragging SHALL select, also past the field's edge; a double click SHALL select a word and dragging on SHALL extend by words; a triple click or Ctrl+A SHALL select everything; Shift with a click or a cursor key SHALL extend the selection; Ctrl with Left, Right or Backspace SHALL act on words. A long text SHALL scroll sideways to keep the cursor in view.

#### Scenario: Mouse selection
- **WHEN** the search field holds "rewe markt 4711" and the user double-clicks "markt" and drags to "4711"
- **THEN** "markt 4711" is selected

#### Scenario: Long text
- **WHEN** the user types a text longer than the field and presses Home
- **THEN** the cursor stays in view at the end and then at the start

#### Scenario: Password
- **WHEN** the user double-clicks into a password field
- **THEN** the whole password is selected, so no word boundary shows where it has spaces

### Requirement: Nested scrolling
A scrolling list inside a scrolling screen or dialog SHALL take the mouse wheel while the pointer is over it and the list can scroll: only the list SHALL move, never the screen or dialog around it. A list whose rows all fit SHALL leave the wheel to the screen.

#### Scenario: Merge list in a low window
- **WHEN** the window is so low that the merge dialog scrolls, and the user turns the mouse wheel over its list of series
- **THEN** the list scrolls and the dialog stays where it is

### Requirement: Scrollbars
Every area that can scroll (the screen area, lists, dialogs, the planned-entry panel) SHALL show a thin scrollbar at its right edge while it can scroll, whose length and position show the visible part. Under the pointer it SHALL get slightly wider and darker, and while pressed a step lighter again. Dragging it SHALL scroll the area, and a click on its track SHALL move it there. Presses on it SHALL not reach what lies below; the wheel SHALL.

#### Scenario: Scroll indicator
- **WHEN** an area shows a quarter of its content and the user scrolls halfway down
- **THEN** the scrollbar is a quarter of the area's height and sits halfway down its edge; when everything fits it is gone

#### Scenario: Drag the thumb
- **WHEN** the currency list is open in the settings and the user drags its scrollbar from the top to the middle
- **THEN** the list scrolls halfway, the settings stay in place and no currency is picked

#### Scenario: Click on the track
- **WHEN** the user clicks the bottom of the currency list's scrollbar track
- **THEN** the list jumps to its end

#### Scenario: Press feedback
- **WHEN** the user holds the mouse button down on a scrollbar, in a light or a dark theme
- **THEN** the scrollbar looks lighter than under the pointer alone until the button is released

### Requirement: Snappy motion
Animations that answer a user action SHALL complete within 250 ms. Data displays (chart drawing, numbers counting to a new value) SHALL complete within 500 ms. Progress indicators SHALL reflect real progress only. When the desktop requests reduced motion the app SHALL skip non-essential animations.

#### Scenario: Reduced motion
- **WHEN** the desktop reports a reduced-motion preference
- **THEN** screens, cards and charts appear in their final state without animation

### Requirement: Security changes wait for bank work
While a bank fetch runs or waits, an import runs, or a bank dialog (connecting, the PIN question) is open, the changes of the "Security" section SHALL be unavailable, and the section SHALL say that encryption cannot be changed while a fetch or import is running. They work again as soon as that has ended. Changing the database file under a running fetch would leave the fetch stuck.

#### Scenario: Fetch running
- **WHEN** a fetch waits for the approval in the banking app and the user opens Settings, Security
- **THEN** "Change password", "Turn encryption off" and "Encrypt with a password" cannot be used, and the note "Encryption can't be changed while a fetch or import is running." is shown

#### Scenario: Fetch done
- **WHEN** that fetch has ended
- **THEN** the note is gone and the changes work as before

### Requirement: App name
Wherever a user sees the app's name, it SHALL be written "Restgeld": the window title, the title bar the app draws itself, the desktop entry that launchers and start menus search, and every text of the GUI in both languages. The binary, the app ID the launcher matches the window by, the icon name and the data folders SHALL keep the name `restgeld`, so existing installs keep their data and launcher entry.

#### Scenario: Start menu
- **WHEN** a Linux user types "rest" into the launcher after installing the AppImage
- **THEN** the entry is listed as "Restgeld"

#### Scenario: Window and texts
- **WHEN** the app opens for the first time in German
- **THEN** the window title is "Restgeld" and the welcome screen reads "Willkommen bei Restgeld"

#### Scenario: Existing install
- **WHEN** a user of an earlier version starts this one
- **THEN** it opens the same database and settings as before

### Requirement: App version
The settings screen SHALL end with the app's name and the version of the running build, in both languages, so a user can tell which version runs without a terminal.

#### Scenario: Version in the settings
- **WHEN** the user of version 0.2.0 opens the settings and scrolls to the end
- **THEN** the last line starts with "Restgeld 0.2.0"

### Requirement: Problem report from the settings
Next to the version, the settings SHALL offer a link that opens the project's general issue form on GitHub in the browser, with only the app's name, version, operating system and architecture filled in. Nothing SHALL leave the computer before the user clicks it.

#### Scenario: Report link
- **WHEN** the user of version 0.2.0 on Linux clicks "Report a problem on GitHub" in the settings
- **THEN** the browser opens the new issue form with "Restgeld 0.2.0 (linux x86_64)" in its version field
