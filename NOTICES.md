# Third-party notices

restgeld is licensed under the GNU General Public License v3.0 or later (see `LICENSE`).
It bundles or derives from the following third-party material.

## Catppuccin colour palettes

The themes "Catppuccin Latte", "Catppuccin Frappé", "Catppuccin Macchiato" and
"Catppuccin Mocha" use colour values from <https://github.com/catppuccin/palette>.

```
MIT License

Copyright (c) 2021 Catppuccin

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Instrument Sans font

The UI font Instrument Sans (static weights generated from the variable font in
<https://github.com/google/fonts/tree/main/ofl/instrumentsans>) is licensed under the
SIL Open Font License 1.1. The full license text is in
`crates/restgeld/assets/fonts/OFL.txt` and ships next to this file in packages.

## GPUI

restgeld uses GPUI (<https://github.com/zed-industries/gpui>), Apache License 2.0.

## FinTS and HTTPS

Bank sync uses these libraries:

- fints-client (<https://github.com/cgrossde/fints-client>), MIT License. Copyright (c) 2025
  Florian Minnecker and contributors (fints-rs), Copyright (c) 2026 Christoph Gross.
- ureq (<https://github.com/algesten/ureq>), MIT License or Apache License 2.0.
- rustls (<https://github.com/rustls/rustls>), Apache License 2.0, ISC License or MIT License.
- ring (<https://github.com/briansmith/ring>), Apache License 2.0 and ISC License.

## Bank directory

The addresses of the banks' FinTS servers come from the bank directory inside fints-client
(`data/fints_institutes.csv`), a copy of the FinTS-Bankenliste of Deutsche Kreditwirtschaft
(SIZ GmbH).

## Root certificates

Bank sync trusts the root certificates of Mozilla's CA list, compiled in through webpki-roots
(<https://github.com/rustls/webpki-roots>), Community Data License Agreement Permissive 2.0.

## Flicker code test examples

The tests of the chipTAN flicker code (`crates/restgeld-fints/src/flicker.rs`) use the examples of
hbci4java's `FlickerTest` (<https://github.com/hbci4j/hbci4java>), GNU Lesser General Public
License 2.1; one of them is the example of the HHD 1.4 specification. They are test data and not
part of the program.
