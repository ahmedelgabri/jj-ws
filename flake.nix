{
  description = "jj-ws: manage Jujutsu workspaces from a single project root";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs =
    {
      self,
      nixpkgs,
    }:
    let
      eachSystem = nixpkgs.lib.genAttrs [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      forSystems = f: eachSystem (system: f nixpkgs.legacyPackages.${system});
      e2eTools =
        pkgs: with pkgs; [
          jujutsu
          git
          bash
          zsh
          fish
          bats
          jq
          (python3.withPackages (ps: [ ps.pexpect ]))
        ];
    in
    {
      packages = forSystems (
        pkgs:
        let
          inherit (pkgs) lib;
          llvm = pkgs.rustc.llvmPackages.llvm;
          # Upstream #562 fixes the issue520 test when Nix sets CARGO_BUILD_TARGET.
          cargo-llvm-cov = pkgs.cargo-llvm-cov.overrideAttrs (old: {
            patches = (old.patches or [ ]) ++ [
              (pkgs.fetchurl {
                url = "https://github.com/taiki-e/cargo-llvm-cov/commit/fc8635be950835776a49b29b30e8827f90ef1b00.patch";
                hash = "sha256-PLUQlR726CA1Trb+dNt6qk/ZaSE27okhZY95ysmNW1Q=";
              })
            ];
          });
          cargo-crap = pkgs.rustPlatform.buildRustPackage rec {
            pname = "cargo-crap";
            version = "0.13.0";
            src = pkgs.fetchFromGitHub {
              owner = "minikin";
              repo = pname;
              tag = "v${version}";
              hash = "sha256-KnkbbIPGyBwbn+qerELaCSRJoqyI+T7/FAwgdIIptlw=";
            };
            cargoHash = "sha256-2Wp5IXvA1yfvlwujSgy02zXEp8YxCI3N6NIryUF3oYQ=";
            cargoBuildFlags = [
              "-p"
              pname
            ];
            cargoTestFlags = cargoBuildFlags ++ [ "--lib" ];
          };
          runtime = [
            pkgs.jujutsu
            pkgs.git
            pkgs.coreutils
          ];
          manifest = builtins.fromTOML (builtins.readFile ./Cargo.toml);
          jj-ws = pkgs.rustPlatform.buildRustPackage {
            pname = manifest.package.name;
            inherit (manifest.package) version;
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./src
                ./skills
                (lib.fileset.fileFilter (file: file.hasExt "rs") ./tests)
              ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [
              pkgs.makeWrapper
              pkgs.installShellFiles
            ];
            nativeCheckInputs = runtime ++ [
              pkgs.bash
              pkgs.zsh
              pkgs.fish
            ];
            # Rust embeds dependency source paths in panic messages.
            preBuild = ''
              export RUSTFLAGS="--remap-path-prefix=$NIX_BUILD_TOP=/build ''${RUSTFLAGS:-}"
            '';
            postInstall = ''
              "$out/bin/jw" man "$TMPDIR/manual"
              installManPage "$TMPDIR/manual"/*.1
              for shell in bash zsh fish; do
                "$out/bin/jw" completion "$shell" > "jw.$shell"
              done
              installShellCompletion --bash jw.bash --zsh --name _jw jw.zsh
              installShellCompletion --fish jw.fish
              install -Dm644 skills/jj-ws/SKILL.md "$out/share/jj-ws/SKILL.md"
              wrapProgram "$out/bin/jw" --prefix PATH : ${lib.makeBinPath runtime}
            '';
            meta.mainProgram = "jw";
          };
        in
        {
          inherit jj-ws;
          default = jj-ws;
          crap = pkgs.writeShellApplication {
            name = "crap";
            runtimeInputs = [
              cargo-crap
              pkgs.cargo
              cargo-llvm-cov
              pkgs.coreutils
              pkgs.rustc
              pkgs.stdenv.cc
            ]
            ++ e2eTools pkgs;
            text = ''
              export LLVM_COV=${llvm}/bin/llvm-cov
              export LLVM_PROFDATA=${llvm}/bin/llvm-profdata
              export CARGO_TARGET_DIR="$PWD/target/crap"
              env_sh=$(cargo llvm-cov show-env --sh)
              eval "$env_sh"
              cargo llvm-cov clean --workspace
              cargo test --locked >&2

              # Bats needs the installed assets next to the instrumented binary.
              export JW="$CARGO_TARGET_DIR/bin/jw"
              install -Dm755 "$CARGO_TARGET_DIR/debug/jw" "$JW"
              ln -sfn ${jj-ws}/share "$CARGO_TARGET_DIR/share"
              bats --tap tests/e2e >&2

              lcov="$CARGO_TARGET_DIR/lcov.info"
              cargo llvm-cov report --lcov --output-path "$lcov"
              cargo crap --path src --lcov "$lcov" "$@"
            '';
          };
        }
      );

      checks = eachSystem (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          inherit (self.packages.${system}) jj-ws;
        in
        {
          inherit jj-ws;
          e2e =
            pkgs.runCommand "jj-ws-e2e"
              {
                nativeBuildInputs = e2eTools pkgs;
                JW = "${jj-ws}/bin/jw";
              }
              ''
                bats --tap ${./tests/e2e}
                touch "$out"
              '';
        }
      );

      devShells = forSystems (pkgs: {
        default = pkgs.mkShell {
          packages =
            (with pkgs; [
              cargo
              rustc
              rustfmt
              rust-analyzer
              clippy
              actionlint
              zizmor
            ])
            ++ e2eTools pkgs;

          # rust-analyzer prefers rustup proxies in $CARGO_HOME/bin over PATH.
          shellHook = ''
            export CARGO_HOME="''${XDG_CACHE_HOME:-$HOME/.cache}/cargo-nix"
          '';
        };
      });

      formatter = forSystems (pkgs: pkgs.alejandra);
    };
}
