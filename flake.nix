{
  description = "Rustify — independent native Spotify client";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      pkgsFor = system: nixpkgs.legacyPackages.${system};
      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

      rustifyFor = system:
        let
          pkgs = pkgsFor system;
          inherit (pkgs) lib;
          runtimeLibs = with pkgs; [
            alsa-lib
            fontconfig
            freetype
            libGL
            libX11
            libXcursor
            libXi
            libXinerama
            libXrandr
            libxkbcommon
            openssl
            vulkan-loader
            wayland
            zlib
            zstd
          ];
        in
        pkgs.rustPlatform.buildRustPackage {
          pname = "rustify";
          inherit version;
          src = self;

          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "--workspace" ];
          doCheck = false;
          # The build has no repository to ask.
          env.RUSTIFY_COMMIT = self.shortRev or self.dirtyShortRev or "";

          nativeBuildInputs = with pkgs; [
            pkg-config
            makeWrapper
          ];
          buildInputs = with pkgs; [
            alsa-lib
            fontconfig
            freetype
            libGL
            libX11
            libxkbcommon
            openssl
            vulkan-loader
            wayland
            zlib
            zstd
          ];

          postInstall = ''
            install -Dm644 assets/rustify_logo.png \
              $out/share/icons/hicolor/512x512/apps/io.github.davidonchik.Rustify.png
            install -Dm644 packaging/linux/io.github.davidonchik.Rustify.desktop \
              $out/share/applications/io.github.davidonchik.Rustify.desktop
            install -Dm644 packaging/linux/io.github.davidonchik.Rustify.metainfo.xml \
              $out/share/metainfo/io.github.davidonchik.Rustify.metainfo.xml

            wrapProgram $out/bin/Rustify \
              --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs}
          '';

          meta = with lib; {
            description = "Independent native Spotify client with a Liquid Glass UI";
            homepage = "https://github.com/Davidonchik/rustify";
            license = licenses.mit;
            platforms = platforms.linux;
            mainProgram = "Rustify";
          };
        };
    in
    {
      packages = forAllSystems (system:
        let rustify = rustifyFor system;
        in {
          default = rustify;
          inherit rustify;
        });

      apps = forAllSystems (system:
        let rustify = rustifyFor system;
        in {
          default = {
            type = "app";
            program = "${rustify}/bin/Rustify";
          };
        });

      devShells = forAllSystems (system:
        let
          pkgs = pkgsFor system;
          rustify = rustifyFor system;
        in {
          default = pkgs.mkShell {
            inputsFrom = [ rustify ];
          };
        });

      overlays.default = final: prev: {
        rustify = rustifyFor final.stdenv.hostPlatform.system;
      };
    };
}
