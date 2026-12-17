{
  description = "JDownloader Rust migration toolchain";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/2786a2a72088ecf32aea5b3ec52099e6a7cff78f";
    rust-anything = {
      url = "github:erkamyaman/rust-anything/489969b887e6b9d2fa78944a19869a4f7675db2a";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };
  outputs = { self, nixpkgs, rust-anything, ... }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      packagesFor = pkgs:
        let
          inherit (pkgs) lib;
          fs = lib.fileset;
          meta = {
            license = lib.licenses.gpl3Plus;
            platforms = systems;
          };
          jd-cli = pkgs.rustPlatform.buildRustPackage {
            pname = "jd-cli";
            version = "0.1.0";
            src = fs.toSource {
              root = ./rust;
              fileset = fs.unions [ ./rust/Cargo.toml ./rust/Cargo.lock ./rust/clippy.toml ./rust/crates ];
            };
            cargoLock.lockFile = ./rust/Cargo.lock;
            cargoBuildFlags = [ "--bin" "jd-cli" ];
            nativeBuildInputs = [ pkgs.rustPlatform.bindgenHook ];
            doCheck = false;
            meta = meta // { mainProgram = "jd-cli"; description = "Unofficial native JDownloader migration command line"; };
          };
          runtimeLibs = lib.optionals pkgs.stdenv.hostPlatform.isLinux (with pkgs; [
            libxkbcommon wayland libGL vulkan-loader fontconfig freetype
            libx11 libxcursor libxi libxrandr libxcb
          ]);
          jd-desktop = pkgs.rustPlatform.buildRustPackage {
            pname = "jd-desktop";
            version = "0.1.0";
            src = fs.toSource {
              root = ./rust;
              fileset = fs.unions [ ./rust/desktop/Cargo.toml ./rust/desktop/Cargo.lock ./rust/desktop/src ./rust/packaging/jd-desktop.desktop ./rust/packaging/jd-desktop.svg ];
            };
            sourceRoot = "source/desktop";
            cargoLock.lockFile = ./rust/desktop/Cargo.lock;
            nativeBuildInputs = [ pkgs.makeWrapper pkgs.pkg-config ];
            buildInputs = runtimeLibs;
            doCheck = false;
            postInstall = ''
              ln -s ${jd-cli}/bin/jd-cli $out/bin/jd-cli
              install -Dm644 ../packaging/jd-desktop.desktop $out/share/applications/jd-desktop.desktop
              install -Dm644 ../packaging/jd-desktop.svg $out/share/icons/hicolor/scalable/apps/jd-desktop.svg
            '';
            postFixup = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
              wrapProgram $out/bin/jd-desktop --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs}
            '';
            meta = meta // { mainProgram = "jd-desktop"; description = "Unofficial native JDownloader migration desktop"; };
          };
          mediaBinPath = lib.makeBinPath [ pkgs.yt-dlp pkgs.ffmpeg ];
          jd-cli-media = pkgs.symlinkJoin {
            name = "jd-cli-media";
            paths = [ jd-cli ];
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postBuild = ''
              wrapProgram $out/bin/jd-cli --prefix PATH : ${mediaBinPath}
            '';
            meta = meta // { mainProgram = "jd-cli"; description = "Unofficial native JDownloader migration command line with yt-dlp and FFmpeg runtime tools"; };
          };
          jd-desktop-media = pkgs.symlinkJoin {
            name = "jd-desktop-media";
            paths = [ jd-desktop ];
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postBuild = ''
              wrapProgram $out/bin/jd-desktop --prefix PATH : ${mediaBinPath}
              wrapProgram $out/bin/jd-cli --prefix PATH : ${mediaBinPath}
            '';
            meta = meta // { mainProgram = "jd-desktop"; description = "Unofficial native JDownloader migration desktop with yt-dlp and FFmpeg runtime tools"; };
          };
        in { inherit jd-cli jd-desktop jd-cli-media jd-desktop-media; default = jd-desktop; };
    in {
      packages = forAll packagesFor;
      apps = forAll (pkgs:
        let p = self.packages.${pkgs.stdenv.hostPlatform.system}; in {
          jd-cli = { type = "app"; program = "${p.jd-cli}/bin/jd-cli"; meta.description = p.jd-cli.meta.description; };
          jd-desktop = { type = "app"; program = "${p.jd-desktop}/bin/jd-desktop"; meta.description = p.jd-desktop.meta.description; };
          jd-cli-media = { type = "app"; program = "${p.jd-cli-media}/bin/jd-cli"; meta.description = p.jd-cli-media.meta.description; };
          jd-desktop-media = { type = "app"; program = "${p.jd-desktop-media}/bin/jd-desktop"; meta.description = p.jd-desktop-media.meta.description; };
          default = self.apps.${pkgs.stdenv.hostPlatform.system}.jd-desktop;
        });
      checks = forAll (pkgs:
        let p = self.packages.${pkgs.stdenv.hostPlatform.system}; in {
          package = pkgs.runCommand "jd-package-check" { nativeBuildInputs = [ pkgs.python3 pkgs.desktop-file-utils ]; } ''
            python3 -B ${./rust/packaging/test_nix.py} ${p.jd-desktop} ${p.jd-cli} ${p.jd-desktop-media} ${p.jd-cli-media}
            touch $out
          '';
        });
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [ cargo rustc clippy rustfmt jdk21_headless python3 rust-anything.packages.${pkgs.stdenv.hostPlatform.system}.default ];
          JAVA_HOME = "${pkgs.jdk21_headless}";
        };
        media = pkgs.mkShell {
          packages = with pkgs; [ cargo rustc clippy rustfmt yt-dlp ffmpeg python3 ];
        };
      });
    };
}
