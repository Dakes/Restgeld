{
  description = "restgeld: how much money is free to spend, from your bank account history";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (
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

      # The official release (build-and-release: Nix package): only its build carries the FinTS
      # registration, so the package is that binary. The release workflow rewrites the file.
      release = builtins.fromJSON (builtins.readFile ./packaging/nix/release.json);

      restgeld =
        let
          pkgs = nixpkgs.legacyPackages.x86_64-linux;
          appimage = pkgs.appimageTools.extract {
            pname = "restgeld";
            inherit (release) version;
            src = pkgs.fetchurl { inherit (release) url hash; };
          };
        in
        pkgs.stdenv.mkDerivation {
          pname = "restgeld";
          inherit (release) version;
          dontUnpack = true;
          nativeBuildInputs = with pkgs; [
            autoPatchelfHook
            makeWrapper
          ];
          # What the binary links directly; autoPatchelfHook points it at these.
          buildInputs = with pkgs; [
            libxcb
            libxkbcommon
            stdenv.cc.cc.lib
          ];
          installPhase = ''
            runHook preInstall
            install -Dm755 ${appimage}/usr/bin/restgeld $out/bin/restgeld
            wrapProgram $out/bin/restgeld \
              --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibs pkgs)}
            install -Dm644 -t $out/share/applications ${appimage}/usr/share/applications/restgeld.desktop
            install -Dm644 -t $out/share/icons/hicolor/scalable/apps ${appimage}/usr/share/icons/hicolor/scalable/apps/restgeld.svg
            install -Dm644 -t $out/share/doc/restgeld ${appimage}/usr/share/doc/restgeld/*
            runHook postInstall
          '';
          meta = {
            description = "How much money is free to spend, from your bank account history";
            homepage = "https://github.com/Dakes/Restgeld";
            license = pkgs.lib.licenses.gpl3Plus;
            sourceProvenance = [ pkgs.lib.sourceTypes.binaryNativeCode ];
            mainProgram = "restgeld";
            platforms = [ "x86_64-linux" ];
          };
        };
    in
    {
      packages.x86_64-linux.default = restgeld;

      apps.x86_64-linux.default = {
        type = "app";
        program = "${restgeld}/bin/restgeld";
        meta.description = "Start restgeld";
      };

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
            buildInputs =
              (runtimeLibs pkgs)
              ++ (with pkgs; [
                openssl
                zstd
                alsa-lib
              ]);
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          };
        }
      );

      formatter = forAllSystems (pkgs: pkgs.nixfmt);
    };
}
