# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
