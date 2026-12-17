<p align="center">
  <img src="packaging/restgeld.svg" width="80" alt="">
</p>

<h1 align="center">restgeld</h1>

<p align="center">
  <b>How much money can I spend or invest right now without it getting tight later?</b><br>
  A fast, private desktop app that forecasts your bank balance a year ahead.
</p>

<p align="center">English | <a href="README.de.md">Deutsch</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/overview-dark.png">
    <img width="50%" alt="The overview: €5 090 free to spend, the balance chart with the actual past and the forecast band, the next 30 days" src="docs/screenshots/en/overview-light.png">
  </picture>
</p>

restgeld reads the statement exports of your bank account, finds what recurs (salary, rent,
subscriptions, the weekly shop), adds what you know is coming, and forecasts your balance for the
next 12 months. The big number answers one question: how much is free to spend while you stay
above your own safety buffer, even in the cautious case.

- **Fast.** Native Rust, drawn on the GPU. Every click answers at once, and the whole analysis of
  10,000 bookings reruns in about 25 ms.
- **Private.** Everything stays on your computer, optionally encrypted with a password. No
  server, no account, no telemetry.
- **Honest about uncertainty.** You see the expected balance and a band from cautious to good.
  "Free to spend" always uses the cautious line.
- **Yours to correct.** Detection makes suggestions; you confirm, reject, edit or merge them, and
  restgeld remembers your decisions.

> [!NOTE]
> So far restgeld has only been tested with exports from GLS Bank. It reads the standard CAMT.052
> and CAMT.053 formats, so exports from other banks should work too; see [Banks](#banks).

## A quick tour

### Overview

"Free to spend" with the sentence behind it, today's balance, the lowest point ahead and where you
will be in 12 months. The chart shows the actual past next to the forecast and your buffer. Below
it: what is due in the next 30 days.

### Detected: recurring payments, found for you

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/detected-dark.png">
    <img width="50%" alt="Detected transactions: cards with rhythm, amount history, confidence and confirm or reject buttons" src="docs/screenshots/en/detected-light.png">
  </picture>
</p>

restgeld finds fixed series (rent, salary, insurance, subscriptions) and spending habits
(supermarket, fuel) in your history, each with its rhythm, a confidence score and the bookings it
is based on. For habits you choose whether the forecast uses the average or a cautious estimate.

- Confirm with ✓, reject with ✗; for five seconds you can undo.
- Edit name, rhythm, day or amount; merge two spending groups into one.
- It notices price changes, subscriptions that ended, and keeps several subscriptions apart
  that you pay through one service such as PayPal.
- In "Automatic" mode detections count right away; in "Only after confirmation" mode only what
  you confirmed (and what is certain) counts.

### Planned: what your bank cannot know yet

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/planned-dark.png">
    <img width="50%" alt="Planned entries: a yearly car insurance, a utilities back payment as a range, a holiday" src="docs/screenshots/en/planned-light.png">
  </picture>
</p>

One-off, recurring, or a **range** when you only know roughly: "between €200 and €600, sometime
from March to May". Until the real booking arrives, "Free to spend" assumes the worst case. When
it arrives, restgeld suggests it as the match, and one click marks the entry as done.

### Transactions: every booking, searchable

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/transactions-dark.png">
    <img width="50%" alt="The transaction list with search, account filter, checkboxes and the series each booking belongs to" src="docs/screenshots/en/transactions-light.png">
  </picture>
</p>

Search and filter all bookings; each row shows the series or transfer it belongs to. Something
recurring that restgeld missed, such as a phone bill that is different every month? Tick its
bookings and choose **Make recurring**: restgeld detects the rhythm, lets you pick the average,
latest or highest amount, and takes future bookings of that payee into the series as they arrive.

### Accounts: import in seconds

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/accounts-dark.png">
    <img width="50%" alt="Accounts: a checking account and a credit card settled from it, and the drop zone for bank exports" src="docs/screenshots/en/accounts-light.png">
  </picture>
</p>

Drop the CAMT.052 or CAMT.053 export from your online banking (a ZIP or several XML files) onto
the window. Overlapping exports are deduplicated. Transfers between your own accounts and the
monthly credit card settlement are recognised, so nothing counts twice.

**Coming soon:** automatic sync with your bank via FinTS, so new bookings arrive without exporting
files.

### Six themes, German and English

<p align="center">
  <img width="50%" alt="The overview in all six themes" src="docs/screenshots/en/themes.png">
</p>

restgeld Light and Dark plus the four Catppuccin flavours (Latte, Frappé, Macchiato, Mocha).
On first start restgeld follows your desktop's light or dark preference and your system language.

## Fast, and it feels that way

restgeld is a native app written in Rust with [GPUI](https://www.gpui.rs), the GPU-accelerated UI
framework behind the Zed editor. No browser engine, no web view.

- Detection and forecast rerun after every decision. In the test suite, 10,000 bookings with a
  24-month horizon take about 25 ms; a few years of a real account take a few milliseconds.
- The transaction list builds only the rows you see: scrolling through 10,000 bookings costs less
  than 1 ms per frame.
- Animations that answer a click last 80 to 200 ms, so they never make you wait; only the chart
  takes 450 ms to draw in. If GNOME's animation switch is off, restgeld turns them off too.
- <kbd>Ctrl</kbd>+<kbd>1</kbd> to <kbd>Ctrl</kbd>+<kbd>6</kbd> switch between the screens.

## Your data stays on your computer

restgeld has no server and no account. Your bank data lives in a single SQLite file
(`~/.local/share/restgeld/` on Linux, `%APPDATA%\restgeld\` on Windows). On first start you
choose: **encrypt it with a password** (recommended; SQLCipher, AES-256) or keep it unencrypted.
You can change this later under Settings → Security.

A forgotten password cannot be recovered. The unlock screen then offers to delete everything and
start over; you import your bank exports again.

Use `--data-dir <path>` or `RESTGELD_DATA_DIR` to keep data elsewhere. Settings then live in the
same folder, so a test folder never touches your real setup.

## Install

### AppImage (any current Linux)

Download `restgeld-<version>-x86_64.AppImage` from the [latest release](../../releases/latest),
make it executable and run it. It needs a Vulkan driver, which every mainstream distribution
ships with Mesa. On a system without FUSE (some containers), start it with
`--appimage-extract-and-run`.

### Windows 10 and 11

Download `restgeld-<version>-x86_64-windows.zip` from the [latest release](../../releases/latest),
unpack it and start `restgeld.exe`; nothing needs installing. The file is not signed, so on first
start Windows says "Windows protected your PC": click "More info", then "Run anyway". The Windows
version is new and less tested than the one for Linux.

### Nix / NixOS

The repository is a Nix flake. Its package is the official release for x86_64 Linux, the same
binary as the AppImage, made to run on NixOS; nothing is compiled. Try restgeld without
installing it:

```sh
nix run github:Dakes/Restgeld
```

To install it on NixOS, add the flake to the inputs of your system flake and the package to your
packages (`inputs` passed to your configuration via `specialArgs`):

```nix
# flake.nix
inputs.restgeld.url = "github:Dakes/Restgeld";

# configuration.nix
environment.systemPackages = [ inputs.restgeld.packages.${pkgs.stdenv.hostPlatform.system}.default ];
```

With Home Manager the same package goes into `home.packages`; without a system flake,
`nix profile install github:Dakes/Restgeld` installs it for your user. A new release arrives with
`nix flake update` in your system flake, or with `nix profile upgrade --all`.

### Try it with made-up data

```sh
restgeld --demo
```

starts with an invented household (14 months of bookings on two accounts, three planned entries)
in a temporary folder. Your own data stays untouched. All screenshots above show this demo.

## Banks

restgeld reads the ISO 20022 statement formats CAMT.052 and CAMT.053 that German online banking
offers as an export. So far it has only been tested with exports from GLS Bank. CAMT is a
standard, so exports from other banks should work as well; if yours does not, please open an
issue (describe the problem, never attach a real statement).

restgeld works in any currency: you pick yours on first start and can change it in the settings.
Amounts are shown with its symbol and decimals and never converted; a file in another currency is
not imported. Thousands are grouped by a space (`€1 234.50`), so when you type an amount, "." and
"," both mark the decimals in either language: `1234,50` and `1234.50` are the same.

Automatic sync via FinTS (the German online banking protocol) is planned and coming soon: restgeld
will then fetch new bookings from your bank by itself, and exporting files becomes optional.

## Build from source

With Nix and flakes:

```sh
nix develop -c cargo run --release -p restgeld
nix develop -c cargo test --workspace
```

Without Nix you need [rustup](https://rustup.rs) (it installs the Rust version from
`rust-toolchain.toml`), a C toolchain and the GPUI build dependencies; on Debian or Ubuntu:

```sh
sudo apt-get install build-essential pkg-config cmake clang \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev \
  libfontconfig-dev libfreetype-dev libx11-dev libx11-xcb-dev libxcb1-dev libxcursor-dev \
  libxi-dev libxrandr-dev libssl-dev libzstd-dev libasound2-dev perl
cargo run --release -p restgeld
```

On Windows you need rustup, the Visual Studio Build Tools ("Desktop development with C++") and
[Strawberry Perl](https://strawberryperl.com) for the bundled OpenSSL (the Perl that comes with
Git does not work); then `cargo run --release -p restgeld` in PowerShell.

The workspace: `crates/restgeld-core` (domain logic, no IO), `crates/restgeld-camt` (statement
files), `crates/restgeld-store` (SQLite), `crates/restgeld` (the app). Planning happens with
[OpenSpec](https://github.com/Fission-AI/OpenSpec) in `openspec/`. Changes are listed in
[CHANGELOG.md](CHANGELOG.md).

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). Third-party material (Catppuccin palettes, the
Instrument Sans font, GPUI) is listed in [NOTICES.md](NOTICES.md).
