{
  description = "jj-ws: manage Jujutsu workspaces from a single project root";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs = {
    self,
    nixpkgs,
  }: let
    eachSystem = nixpkgs.lib.genAttrs ["aarch64-darwin" "aarch64-linux" "x86_64-linux"];
    forSystems = f: eachSystem (system: f nixpkgs.legacyPackages.${system});
    e2eTools = pkgs: with pkgs; [jujutsu git bash zsh fish bats jq (python3.withPackages (ps: [ps.pexpect]))];
  in {
    packages = forSystems (pkgs: let
      inherit (pkgs) lib;
      runtime = [pkgs.jujutsu pkgs.git pkgs.coreutils];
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
        nativeBuildInputs = [pkgs.makeWrapper pkgs.installShellFiles];
        nativeCheckInputs = runtime ++ [pkgs.bash pkgs.zsh pkgs.fish];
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
    in {
      inherit jj-ws;
      default = jj-ws;
    });

    checks = eachSystem (system: let
      pkgs = nixpkgs.legacyPackages.${system};
      inherit (self.packages.${system}) jj-ws;
    in {
      inherit jj-ws;
      e2e =
        pkgs.runCommand "jj-ws-e2e" {
          nativeBuildInputs = e2eTools pkgs;
          JW = "${jj-ws}/bin/jw";
        } ''
          bats --tap ${./tests/e2e}
          touch "$out"
        '';
    });

    devShells = forSystems (pkgs: {
      default = pkgs.mkShell {
        packages = (with pkgs; [cargo rustc rustfmt clippy actionlint zizmor]) ++ e2eTools pkgs;
      };
    });

    formatter = forSystems (pkgs: pkgs.alejandra);
  };
}
