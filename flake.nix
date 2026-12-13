{
  description = "restgeld: how much money is free to spend, from your bank account history";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      crane,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );

      # Libraries GPUI loads at run time (some via dlopen), so they must be on LD_LIBRARY_PATH.
      runtimeLibs =
        pkgs: with pkgs; [
          wayland
          libxkbcommon
          vulkan-loader
          libx11
          libxcb
          libxcursor
          libxi
          libxrandr
          fontconfig
          freetype
        ];

      # Libraries needed to compile GPUI and its dependencies.
      buildLibs =
        pkgs:
        (runtimeLibs pkgs)
        ++ (with pkgs; [
          openssl
          zstd
          alsa-lib
        ]);
      restgeldFor =
        pkgs:
        let
          craneLib = (crane.mkLib pkgs).overrideToolchain (
            p: p.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml
          );
          # Cargo sources plus every file the crates embed at compile time (`include_str!`,
          # `include_bytes!`, `rust_i18n::i18n!`); a missing one only shows in `nix build`.
          src = pkgs.lib.cleanSourceWith {
            src = ./.;
            filter =
              path: type:
              (craneLib.filterCargoSources path type)
              || builtins.match ".*/locales/.*\\.yml$" path != null
              || builtins.match ".*/assets/fonts/.*" path != null
              || builtins.match ".*/src/migrations/.*\\.sql$" path != null;
          };
          commonArgs = {
            inherit src;
            strictDeps = true;
            nativeBuildInputs = with pkgs; [
              pkg-config
              clang
              cmake
              perl # builds the vendored OpenSSL of SQLCipher
              makeWrapper
            ];
            buildInputs = buildLibs pkgs;
          };
          cargoArtifacts = craneLib.buildDepsOnly commonArgs;
        in
        craneLib.buildPackage (
          commonArgs
          // {
            inherit cargoArtifacts;
            pname = "restgeld";
            cargoExtraArgs = "-p restgeld";
            # GPUI tests need a display; CI runs them. Keep `nix build` hermetic and fast.
            doCheck = false;
            postInstall = ''
              wrapProgram $out/bin/restgeld \
                --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibs pkgs)}
              install -Dm644 ${./packaging/restgeld.desktop} $out/share/applications/restgeld.desktop
              install -Dm644 ${./packaging/restgeld.svg} $out/share/icons/hicolor/scalable/apps/restgeld.svg
              install -Dm644 ${./NOTICES.md} $out/share/doc/restgeld/NOTICES.md
              install -Dm644 ${./LICENSE} $out/share/doc/restgeld/LICENSE
              install -Dm644 ${./crates/restgeld/assets/fonts/OFL.txt} $out/share/doc/restgeld/OFL-InstrumentSans.txt
            '';
            meta = {
              description = "How much money is free to spend, from your bank account history";
              homepage = "https://github.com/Dakes/Restgeld";
              license = pkgs.lib.licenses.gpl3Plus;
              mainProgram = "restgeld";
              platforms = pkgs.lib.platforms.linux;
            };
          }
        );
    in
    {
      packages = forAllSystems (pkgs: rec {
        restgeld = restgeldFor pkgs;
        default = restgeld;
      });

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${restgeldFor pkgs}/bin/restgeld";
          meta.description = "Start restgeld";
        };
      });

      devShells = forAllSystems (
        pkgs:
        let
          toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = with pkgs; [
              toolchain
              pkg-config
              clang
              mold
              cmake
              perl
            ];
            buildInputs = buildLibs pkgs;
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          };
        }
      );

      formatter = forAllSystems (pkgs: pkgs.nixfmt);
    };
}
