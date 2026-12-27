# SPDX-License-Identifier: GPL-3.0-or-later

# ma-veille for NixOS, and for Nix on any Linux: the programs of the releases expect
# libraries at places NixOS does not have, so this builds them from the sources.
# How to use it: docs/installation.md.
{
  description = "Terminal dashboard for RSS/Atom feeds";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      package =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "ma-veille";
          version = (lib.importTOML ./Cargo.toml).workspace.package.version;
          src = self;
          cargoLock.lockFile = ./Cargo.lock;

          # The rest of the workspace only maintains the repository.
          cargoBuildFlags = [
            "--package=ma-veille-tui"
            "--package=ma-veille-daemon"
          ];
          # The CI runs the tests; some read the git repository, which is not here.
          doCheck = false;

          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.makeWrapper
          ];
          # nixpkgs makes the build use the system's SQLite rather than the bundled one.
          buildInputs = [
            pkgs.openssl
            pkgs.sqlite
          ];

          # What opens an item in the browser, for a system that does not have it.
          postInstall = ''
            wrapProgram $out/bin/ma-veille --suffix PATH : ${lib.makeBinPath [ pkgs.xdg-utils ]}
          '';

          meta = {
            description = "Terminal dashboard for RSS/Atom feeds";
            homepage = "https://github.com/AntoineJT/ma-veille";
            license = lib.licenses.gpl3Plus;
            mainProgram = "ma-veille";
            platforms = lib.platforms.linux;
          };
        };
      forEachSystem =
        output:
        lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system: output nixpkgs.legacyPackages.${system});
    in
    {
      packages = forEachSystem (pkgs: {
        default = package pkgs;
      });

      # services.ma-veille.enable installs both programs and runs the daemon.
      nixosModules.default =
        { config, pkgs, ... }:
        let
          # As the CI tested it, not with the system's own nixpkgs: its Rust may be too old.
          ma-veille = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        in
        {
          options.services.ma-veille.enable = lib.mkEnableOption "ma-veille, and its daemon from the time a user logs in";

          config = lib.mkIf config.services.ma-veille.enable {
            environment.systemPackages = [ ma-veille ];
            systemd.user.services.ma-veille-daemon = {
              description = "ma-veille's daemon, which collects the news";
              wantedBy = [ "default.target" ];
              # Not for the accounts of the system, such as the login screen's.
              unitConfig.ConditionUser = "!@system";
              serviceConfig = {
                ExecStart = lib.getExe' ma-veille "ma-veille-daemon";
                Restart = "on-failure";
                # By default systemd tries five times within a second, then gives up.
                RestartSec = 10;
              };
            };
          };
        };

      # A NixOS machine with the module, where a user logs in.
      checks = forEachSystem (pkgs: {
        module = pkgs.testers.runNixOSTest {
          name = "ma-veille-module";
          nodes.machine = {
            imports = [ self.nixosModules.default ];
            services.ma-veille.enable = true;
            services.getty.autologinUser = "alice";
            users.users.alice.isNormalUser = true;
          };
          testScript = ''
            # The daemon creates it once alice is logged in; asking for the unit before fails.
            machine.wait_for_file("/home/alice/.local/share/ma-veille/ma-veille.db")
            machine.wait_for_unit("ma-veille-daemon.service", "alice")
            machine.succeed("su - alice -c 'ma-veille --version'")

            machine.succeed("pkill -KILL -f ma-veille-daemon")
            machine.wait_until_succeeds("pgrep -u alice -f ma-veille-daemon")
          '';
        };
      });
    };
}
