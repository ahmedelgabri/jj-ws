{
  description = "jj-ws: manage Jujutsu workspaces from a single project root";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs = {
    self,
    nixpkgs,
  }: let
    eachSystem = nixpkgs.lib.genAttrs ["aarch64-darwin" "aarch64-linux" "x86_64-linux"];
    forSystems = f: eachSystem (system: f nixpkgs.legacyPackages.${system});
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
          fileset = lib.fileset.unions [./Cargo.toml ./Cargo.lock ./src ./skills ./tests];
        };
        cargoLock.lockFile = ./Cargo.lock;
        nativeBuildInputs = [pkgs.makeWrapper];
        nativeCheckInputs = runtime;
        # Rust embeds dependency source paths in panic messages.
        preBuild = ''
          export RUSTFLAGS="--remap-path-prefix=$NIX_BUILD_TOP=/build ''${RUSTFLAGS:-}"
        '';
        postInstall = ''
          wrapProgram "$out/bin/jw" --prefix PATH : ${lib.makeBinPath runtime}
        '';
        meta.mainProgram = "jw";
      };
    in {
      inherit jj-ws;
      default = jj-ws;
    });

    checks = eachSystem (system: {inherit (self.packages.${system}) jj-ws;});

    devShells = forSystems (pkgs: {
      default = pkgs.mkShell {
        packages = with pkgs; [cargo rustc rustfmt clippy jujutsu git];
      };
    });

    formatter = forSystems (pkgs: pkgs.alejandra);
  };
}
