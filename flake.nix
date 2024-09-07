{
  description = "Follow video creators";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.flake-utils.url = "github:numtide/flake-utils";

  outputs = { self, nixpkgs, flake-utils, ... }@inputs:
    (flake-utils.lib.eachDefaultSystem
      (system:
        let
          pkgs = import nixpkgs {
            inherit system;

            overlays = [ (final: prev: {
              # Not yet released patches required, otherwise it would panic for certain usage regarding breakpoints.
              blueprint-compiler = prev.blueprint-compiler.overrideAttrs (old: {
                src = prev.fetchFromGitLab {
                  domain = "gitlab.gnome.org";
                  owner = "jwestman";
                  repo = "blueprint-compiler";
                  rev = "v0.14.0";
                  hash = "sha256-pkbTxCN7LagIbOtpiUCkh40aHw6uRtalQVFa47waXjU=";
                };
              });

              gtuber = prev.stdenv.mkDerivation {
                name = "gtuber";
                version = "0.4.0";

                src = prev.fetchFromGitHub {
                  owner = "Rafostar";
                  repo = "gtuber";
                  rev = "f5a64d442c18ae2fa732a851ccb4859c8a45d944";
                  hash = "sha256-Ua7wUttF7iBsP00iAV5VQiUP/svoybLOIH2vOi33cAs=";
                };

                nativeBuildInputs = [
                  prev.meson
                  prev.ninja
                  prev.cmake
                  prev.pkg-config
                  prev.glib
                  prev.libsoup_3
                  prev.gobject-introspection
                  prev.vala
                  prev.json-glib
                  prev.libxml2
                  prev.gst_all_1.gstreamer prev.gst_all_1.gst-plugins-base prev.gst_all_1.gst-plugins-good prev.gst_all_1.gst-plugins-bad
                ];
                buildInputs = [
                  prev.glib-networking
                ];
              };
            })];
          };
          name = "pipeline";
          legacyname = "tubefeeder";
          appid = "de.schmidhuberj.tubefeeder";
        in
        rec { 
          packages.default = 
            with pkgs;
            stdenv.mkDerivation rec {
              cargoDeps = rustPlatform.importCargoLock {
                lockFile = ./Cargo.lock;

                outputHashes = {
                  "clapper-0.1.0" = "sha256-IFFqfSq2OpzfopQXSYfnJ68HGLY+rvcLqk7NTdDd+28=";
                  "pipeline-api-0.1.0" = "sha256-xMcYShrapusoICvZDiUuPLlu7HqYT2+P97oyWHSrLco=";
                  "pipeline-core-0.1.0" = "sha256-xMcYShrapusoICvZDiUuPLlu7HqYT2+P97oyWHSrLco=";
                  "pipeline-provider-piped-0.1.0" = "sha256-xMcYShrapusoICvZDiUuPLlu7HqYT2+P97oyWHSrLco=";
                  "pipeline-provider-peertube-0.1.0" = "sha256-xMcYShrapusoICvZDiUuPLlu7HqYT2+P97oyWHSrLco=";
                  "piped-openapi-sdk-1.0.0" = "sha256-UFzMYYqCzO6KyJvjvK/hBJtz3FOuSC2gWjKp72WFEGk=";
                };
              };
              src = let fs = lib.fileset; in fs.toSource {
                root = ./.;
                fileset =
                  fs.difference
                    ./.
                    (fs.unions [
                      (fs.maybeMissing ./result)
                      (fs.maybeMissing ./build)
                      ./flake.nix
                      ./flake.lock
                    ]);
              };

              buildInputs = with pkgs; [ pkgs.libadwaita clapper gst_all_1.gstreamer gst_all_1.gst-plugins-base gst_all_1.gst-plugins-good gst_all_1.gst-plugins-bad gtuber glib-networking sqlite ];
              nativeBuildInputs = with pkgs; [ wrapGAppsHook4 rustPlatform.cargoSetupHook meson gettext glib pkg-config desktop-file-utils appstream ninja rustc cargo openssl blueprint-compiler glib-networking ];

              inherit name;
            };
          devShells.default =
            let 
              run = pkgs.writeShellScriptBin "run" ''
                meson compile -C build && ./build/target/debug/${legacyname}
              '';
              debug = pkgs.writeShellScriptBin "debug" ''
                meson compile -C build && gdb ./build/target/debug/${legacyname}
              '';
              check = pkgs.writeShellScriptBin "check" ''
                cargo clippy
              '';
              format = pkgs.writeShellScriptBin "format" ''
                cargo fmt
                python3 -m json.tool build-aux/${appid}.json build-aux/${appid}.json
                xmllint --format --recover data/resources/resources.gresource.xml -o data/resources/resources.gresource.xml
                xmllint --format --recover data/${appid}.gschema.xml -o data/${appid}.gschema.xml
                xmllint --format --recover data/${appid}.metainfo.xml -o data/${appid}.metainfo.xml
              '';
              prof = pkgs.writeShellScriptBin "prof" ''
                meson compile -C build
                sysprof-cli --force --no-battery --use-trace-fd --speedtrack --gtk $@ tubefeeder.syscap -- ./build/target/debug/${legacyname}
              '';
            in
            with pkgs;
            pkgs.mkShell {
              src = ./.;
              buildInputs = self.packages.${system}.default.buildInputs ++ [ glib-networking ];
              nativeBuildInputs = self.packages.${system}.default.nativeBuildInputs ++ [ rustfmt python3 libxml2 gdb cargo-deny clippy glib-networking sysprof ] ++ [ run check format debug prof ];
              shellHook = ''
                # export LD_LIBRARY_PATH=$LD_LIBRARY_PATH:${pkgs.glib-networking}/lib/gio/modules
                meson setup -Dprofile=development build
              '';
              GSETTINGS_SCHEMA_DIR = "${pkgs.gtk4}/share/gsettings-schemas/${pkgs.gtk4.name}/glib-2.0/schemas/:${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}/glib-2.0/schemas/:./build/data/";
              GIO_MODULE_DIR="${glib-networking}/lib/gio/modules/";

              GDK_PIXBUF_MODULE_FILE="${pkgs.gnome._gdkPixbufCacheBuilder_DO_NOT_USE { 
                                extraLoaders = [ 
                                  pkgs.libjxl 
                                  pkgs.librsvg 
                                  pkgs.webp-pixbuf-loader 
                                  pkgs.libheif.out 
                                ]; 
                              }}";

              RUSTFLAGS="-C force-frame-pointers=yes";
            };
          apps.default = {
            type = "app";
            inherit name;
            program = "${self.packages.${system}.default}/bin/${name}";
          };
        })
    );
}
