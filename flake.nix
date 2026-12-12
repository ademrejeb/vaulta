{
  description = "Vaulta — personal command knowledge base";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in {
      packages = forAll (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "vaulta";
          version = "0.1.0";
          src = nixpkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "-p" "vaulta-cli" ];
          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = with pkgs; [
            xorg.libX11
            xorg.libxcb
            libxkbcommon
            wayland
          ];
          doCheck = false;
          installPhase = ''
            runHook preInstall
            install -Dm755 target/release/vaulta $out/bin/vaulta
            runHook postInstall
          '';
          meta = with pkgs.lib; {
            description = "Your personal command knowledge base";
            homepage = "https://github.com/ademrejeb/vaulta";
            license = licenses.mit;
            mainProgram = "vaulta";
            platforms = platforms.unix;
          };
        };
      });
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            rustc cargo rustfmt clippy pkg-config
            xorg.libX11 xorg.libxcb libxkbcommon wayland
          ];
        };
      });
      formatter = forAll (pkgs: pkgs.nixpkgs-fmt);
    };
}
