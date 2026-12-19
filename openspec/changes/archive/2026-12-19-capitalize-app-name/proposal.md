# Proposal

## Why

The maintainer wants the app's name written "Restgeld" wherever a user sees it: in the start
menu search, the window title and every text of the GUI. It was "restgeld" everywhere.

## What Changes

- The window title, the title bar restgeld draws itself, the desktop entry's `Name` (start menu,
  launcher search, AppImage and the Nix package, which installs the AppImage's entry) and every
  UI text in both languages say "Restgeld", the two own themes included ("Restgeld Light",
  "Restgeld Dark", German "Restgeld Hell", "Restgeld Dunkel").
- Unchanged, so nothing breaks for existing installs: the binary and package name `restgeld`,
  the Wayland app ID and `StartupWMClass` (the launcher matches the window by them), the icon
  name, the data and settings folders, crate names, the user agent and the product name sent to
  banks. The docs keep the lower-case name for now.
- Windows: `restgeld.exe` carries no version resource, so its file name is what Windows shows;
  renaming the file would change the release zip, and is left out.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `app-shell`: "Themes" and "Default theme" name the themes "Restgeld …"; new requirement "App
  name" for the window title, desktop entry and texts.

## Impact

- `crates/restgeld/locales/{de,en,planned.de,planned.en}.yml`, `src/main.rs`, `src/app.rs`,
  tests that quote these texts, `packaging/restgeld.desktop`.
- The README screenshots show the old spelling in the title of the own themes and in a few texts
  until they are retaken.
