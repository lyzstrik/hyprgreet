{
  description = "Unified minimal GTK4 Wayland greeter (greetd) and lockscreen (ext-session-lock-v1) with fingerprint-first UX";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      mkHyprgreet =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "hyprgreet";
          version = (pkgs.lib.importTOML ./Cargo.toml).package.version;

          src = pkgs.lib.cleanSource ./.;

          cargoLock = {
            lockFile = ./Cargo.lock;
          };

          nativeBuildInputs = with pkgs; [
            pkg-config
            wrapGAppsHook4
          ];

          buildInputs = with pkgs; [
            gtk4
            gtk4-layer-shell
            linux-pam
            librsvg
          ];

          postInstall = ''
            # User sync helper
            install -Dm755 scripts/hyprgreet-sync "$out/bin/hyprgreet-sync"

            # Helper scripts and dedicated Hyprland greeter config
            install -Dm755 scripts/hyprgreet-launcher "$out/lib/hyprgreet/hyprgreet-launcher"
            install -Dm755 scripts/session-wrapper "$out/lib/hyprgreet/session-wrapper"
            install -Dm755 scripts/boot-lock "$out/lib/hyprgreet/boot-lock"
            install -Dm755 scripts/initial-hyprland "$out/lib/hyprgreet/initial-hyprland"
            install -Dm755 scripts/check-password-only "$out/lib/hyprgreet/check-password-only"
            install -Dm644 system/greetd-hyprland.lua "$out/lib/hyprgreet/greetd-hyprland.lua"

            substituteInPlace \
              "$out/lib/hyprgreet/boot-lock" \
              "$out/lib/hyprgreet/greetd-hyprland.lua" \
              --replace-quiet "/usr/local/bin/hyprgreet" "$out/bin/hyprgreet"

            substituteInPlace "$out/lib/hyprgreet/hyprgreet-launcher" \
              --replace-quiet "/usr/lib/hyprgreet/greetd-hyprland.lua" "$out/lib/hyprgreet/greetd-hyprland.lua"

            # Built-in themes
            mkdir -p "$out/share/hyprgreet"
            cp -r themes "$out/share/hyprgreet/themes"

            # Plymouth theme assets
            find plymouth/hyprgreet -maxdepth 1 -type f -exec \
              install -Dm644 -t "$out/share/plymouth/themes/hyprgreet" {} +

            # Example system configs, PAM snippets, and documentation
            install -Dm644 pam/hyprgreet-lock "$out/share/doc/hyprgreet/pam-hyprgreet-lock"
            install -Dm644 pam/greetd "$out/share/doc/hyprgreet/pam-greetd"
            install -Dm644 system/tmpfiles-hyprgreet.conf "$out/share/doc/hyprgreet/tmpfiles-hyprgreet.conf"
            install -Dm644 system/hypridle.conf "$out/share/doc/hyprgreet/hypridle.conf"
            install -Dm644 system/greetd-config.toml "$out/share/doc/hyprgreet/greetd-config.toml"
            install -Dm644 README.md "$out/share/doc/hyprgreet/README.md"
            install -Dm644 LICENSE "$out/share/licenses/hyprgreet/LICENSE"
          '';

          meta = with pkgs.lib; {
            description = "Unified minimal GTK4 Wayland greeter (greetd) and lockscreen (ext-session-lock-v1) with fingerprint-first UX";
            homepage = "https://github.com/lyzstrik/hyprgreet";
            license = licenses.mit;
            platforms = platforms.linux;
            mainProgram = "hyprgreet";
          };
        };
    in
    {
      packages = forAllSystems (pkgs: rec {
        hyprgreet = mkHyprgreet pkgs;
        default = hyprgreet;
      });

      overlays.default = final: prev: {
        hyprgreet = self.packages.${prev.stdenv.hostPlatform.system}.hyprgreet;
      };

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            rustc
            cargo
            clippy
            rustfmt
            pkg-config
          ];

          buildInputs = with pkgs; [
            gtk4
            gtk4-layer-shell
            linux-pam
          ];

          RUST_SRC_PATH = "${pkgs.rust.packages.stable.rustPlatform.rustLibSrc}";
        };
      });

      homeManagerModules = rec {
        default = hyprgreet;
        hyprgreet =
          {
            config,
            lib,
            pkgs,
            ...
          }:
          let
            cfg = config.programs.hyprgreet;
            tomlFormat = pkgs.formats.toml { };
          in
          {
            options.programs.hyprgreet = {
              enable = lib.mkEnableOption "hyprgreet GTK4 Wayland greeter and lockscreen";

              package = lib.mkOption {
                type = lib.types.package;
                default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
                defaultText = lib.literalExpression "inputs.hyprgreet.packages.\${pkgs.stdenv.hostPlatform.system}.default";
                description = "The hyprgreet package to install.";
              };

              installBundledThemes = lib.mkOption {
                type = lib.types.bool;
                default = true;
                description = "Link bundled hyprgreet themes into ~/.config/hyprgreet/themes so they are discoverable on NixOS.";
              };

              settings = lib.mkOption {
                type = tomlFormat.type;
                default = { };
                example = lib.literalExpression ''
                  {
                    theme = "tokyo-night";
                    clock = {
                      enabled = true;
                      format = "%H:%M";
                      date_format = "%A, %d %B";
                    };
                    layout = {
                      position = "center";
                      avatar_size = 112;
                      show_avatar = true;
                      show_power = true;
                      show_keyboard = true;
                      show_session = true;
                    };
                    background = {
                      blur_sigma = 7;
                      dim_opacity = 0.72;
                    };
                    auth = {
                      fingerprint_first = true;
                      max_fp_tries = 3;
                    };
                  }
                '';
                description = "Declarative configuration written to ~/.config/hyprgreet/config.toml.";
              };
            };

            config = lib.mkIf cfg.enable {
              home.packages = [ cfg.package ];

              xdg.configFile."hyprgreet/config.toml" = lib.mkIf (cfg.settings != { }) {
                source = tomlFormat.generate "hyprgreet-config.toml" cfg.settings;
              };

              xdg.configFile."hyprgreet/themes" = lib.mkIf cfg.installBundledThemes {
                source = "${cfg.package}/share/hyprgreet/themes";
                recursive = true;
              };
            };
          };
      };
    };
}
