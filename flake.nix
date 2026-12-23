{
  description = "Zena - A statically typed language targeting WASM-GC";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };

        nodejs = pkgs.nodejs_latest;

        # Real-world WIT the parser is checked against (see
        # packages/wit-parser/dev/wit-corpus.json, which is the single source of
        # truth for the URLs — dev/fetch-wit-corpus.js reads the same file for
        # checkouts that are not using Nix).
        #
        # Third-party WIT with its own license, so it is fetched rather than
        # vendored. fetchzip hashes the unpacked tree, which is what we want:
        # GitHub regenerates archives and the gzip framing changes even when no
        # file does.
        witCorpusPin = builtins.fromJSON
          (builtins.readFile ./packages/wit-parser/dev/wit-corpus.json);

        # One root holding every pinned source as <root>/<name>, matching the
        # layout dev/fetch-wit-corpus.js produces, so the checks address a
        # source the same way however it arrived.
        #
        # Copied rather than symlinked: the check that reads this tree is a
        # Zena program under WASI, and cap-std refuses to follow a symlink to
        # an absolute path, so a linkFarm root reads as empty to it.
        witCorpus = pkgs.runCommand "zena-wit-corpus" { } ''
          mkdir -p $out
          ${pkgs.lib.concatStringsSep "\n" (pkgs.lib.mapAttrsToList
            (name: src: ''
              cp -R --no-preserve=mode,ownership ${pkgs.fetchzip {
                url = src.url;
                hash = src.nixHash;
              }} $out/${name}
            '')
            witCorpusPin.sources)}
        '';

        # The `wasmtime` command, which packages/compiler's component tests
        # run what `--target component` emits on. Its version is the one
        # Cargo.lock pins for the crates, so the tests and the `zena` host
        # are on the same Wasmtime. After updating the crates, update the
        # three hashes below: until then this derivation fails to build. It is
        # not `pkgs.wasmtime` because nixpkgs is often a release behind.
        wasmtimeVersion = (pkgs.lib.findSingle (p: p.name == "wasmtime")
          (throw "Cargo.lock has no wasmtime")
          (throw "Cargo.lock has more than one wasmtime")
          (pkgs.lib.importTOML ./Cargo.lock).package).version;

        wasmtime =
          let
            suffix = {
              "x86_64-linux" = "x86_64-linux";
              "aarch64-linux" = "aarch64-linux";
              "aarch64-darwin" = "aarch64-macos";
            }.${system} or (throw "Unsupported system: ${system}");

            hash = {
              "x86_64-linux" = "sha256-2boopExe7wfGypKQJkQzCHiVpgGu9Iun6jfZKSL9yps=";
              "aarch64-linux" = "sha256-WBSa55Mz6FmQgATf7qw0ZIv0e2moLiVaeXFpM2X4Kco=";
              "aarch64-darwin" = "sha256-O025die29Yc3+f2plKhhpJo4BEOC6vNXYlIzNh+lfvM=";
            }.${system};
          in
          pkgs.stdenv.mkDerivation rec {
            pname = "wasmtime";
            version = wasmtimeVersion;

            src = pkgs.fetchurl {
              url = "https://github.com/bytecodealliance/wasmtime/releases/download/v${version}/wasmtime-v${version}-${suffix}.tar.xz";
              inherit hash;
            };

            dontBuild = true;
            dontConfigure = true;

            nativeBuildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.autoPatchelfHook ];
            # The release binary links against libgcc_s.so.1; give autoPatchelf
            # the gcc runtime libs to resolve it against.
            buildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.stdenv.cc.cc.lib ];

            installPhase = ''
              mkdir -p $out/bin
              find . -type f -name "wasmtime" -exec cp {} $out/bin/ \;
              chmod +x $out/bin/wasmtime
            '';
          };

        zena = pkgs.buildNpmPackage {
          pname = "zena";
          version = "0.0.1";

          src = ./.;

          inherit nodejs;

          # Read the per-package URLs and integrity hashes from
          # package-lock.json rather than maintaining a separate fixed-output
          # npmDepsHash, which went stale even when a commit only added a
          # workspace under packages/.
          npmDeps = pkgs.importNpmLock {
            npmRoot = ./.;
          };
          npmConfigHook = pkgs.importNpmLock.npmConfigHook;

          # Don't run dependency install scripts. buildNpmPackage runs `npm
          # rebuild` after the install, which executes any it finds: esbuild's
          # install.js and @vscode/vsce-sign's postinstall.js each reach for a
          # platform binary, and ignore-sync runs husky. The hermetic sandbox
          # has no network, and nothing the compiler or its test suite imports
          # uses any of the three. Without this the build only ever succeeded
          # by substituting a cached output.
          npmRebuildFlags = [ "--ignore-scripts" ];

          # `zena build` compiles the Rust crates (packages/cli,
          # packages/zena-run, packages/zenafx, and the packages/runtime-wasmtime
          # library they share, `cargo build --release`). Vendor their crates
          # from Cargo.lock so cargo runs offline in the sandbox;
          # cargoSetupHook wires up CARGO_HOME + the vendored registry.
          cargoDeps = pkgs.rustPlatform.importCargoLock {
            lockFile = ./Cargo.lock;
          };

          nativeBuildInputs = [
            pkgs.cargo
            pkgs.rustc
            pkgs.rustPlatform.cargoSetupHook
            # zenafx's text stack (parley -> fontique) links the system
            # fontconfig on Linux, found through pkg-config at build time.
            pkgs.pkg-config
            # The linker rustc's wasm32-unknown-unknown target invokes when
            # building packages/zenafx-web's rendering engine.
            pkgs.lld
          ];
          # cargoSetupHook has zstd-sys link the system zstd rather than build
          # the copy in the crate.
          buildInputs = [ pkgs.zstd ]
            ++ pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.fontconfig ];

          buildPhase = ''
            runHook preBuild
            cargo build --release -p zena
            ./target/release/zena build
            runHook postBuild
          '';

          installPhase = ''
            runHook preInstall

            mkdir -p $out/lib/zena
            cp -r packages $out/lib/zena/
            cp package.json $out/lib/zena/
            cp target/release/zena $out/lib/zena/zena

            # Standalone runtime binaries that run compiled modules:
            mkdir -p $out/bin
            cp target/release/zena-run $out/bin/zena-run
            cp target/release/zfx $out/bin/zfx

            # The zena command is zena (Rust/wasmtime host) running the
            # CLI module the build produced
            # (packages/cli/out/zena.wasm), which has the compiler in
            # it. ZENA_STDLIB_DIR and ZENA_CLI_MODULE locate the stdlib and
            # the module in the installed tree, unless set to a checkout's;
            # the workspace is found from where the command runs.
            cat > $out/bin/zena << EOF
            #!${pkgs.bash}/bin/bash
            export ZENA_STDLIB_DIR="\''${ZENA_STDLIB_DIR:-$out/lib/zena/packages/stdlib/zena}"
            export ZENA_CLI_MODULE="\''${ZENA_CLI_MODULE:-$out/lib/zena/packages/cli/out/zena.wasm}"
            exec $out/lib/zena/zena "\$@"
            EOF
            chmod +x $out/bin/zena

            runHook postInstall
          '';

          meta = with pkgs.lib; {
            description = "Zena programming language compiler";
            homepage = "https://github.com/nicolo-ribaudo/zena-lang";
            license = licenses.mit;
            mainProgram = "zena";
          };
        };

        # Hermetic test suite: reuse the compiler's vendored npm deps and build,
        # then run the full `zena test` (all package suites via zebra) with
        # wasmtime + wasm-tools on PATH so the WASI/self-hosted suites actually
        # execute rather than being skipped (run-wasmtime.js only *warns* when
        # `which wasmtime` fails). `nix flake check` builds this, so CI gets a
        # real test signal, not just "the compiler compiles".
        zena-tests = zena.overrideAttrs (old: {
          pname = "zena-tests";

          nativeBuildInputs = old.nativeBuildInputs ++ [
            wasmtime
            pkgs.wasm-tools
          ];

          # The sandbox has no network, so the wit-parser's real-WIT check
          # cannot fetch its corpus — hand it the same fetchzip'd tree the dev
          # shell uses. Without this the check fails closed, by design.
          ZENA_WASI_WIT = "${witCorpus}";

          # Run the suite after the existing build phase. zebra builds into a
          # fresh .zebra cache inside the sandbox, so this is self-contained.
          postBuild = ''
            ./target/release/zena test
          '';

          # The install phase is inherited rather than stubbed out, so this
          # one derivation covers packaging too and `checks` needs only this
          # one. See the comment on `checks`.
        });
        # On Darwin, `stage:docker` cross-compiles `zena-run` to
        # `x86_64-unknown-linux-gnu` via `cargo zigbuild`. Nixpkgs' default
        # `pkgs.rustc` only carries the native Darwin sysroot, so we pair the
        # prebuilt official rustc with the official `x86_64-unknown-linux-gnu`
        # `rust-std` tarball and `zig 0.14` (zig 0.16 has an ELF section-symbol
        # regression on zstd-sys).
        darwinLinuxStd = pkgs.fetchzip {
          url = "https://static.rust-lang.org/dist/rust-std-${pkgs.rustc.version}-x86_64-unknown-linux-gnu.tar.xz";
          hash = "sha256-PUX2Y+R9wXrWxoT73cu7xNiWrhI0n0ffbN53D7Z3wls=";
        };

        darwinPrebuiltRustc = pkgs.rust.packages.prebuilt.rustc-unwrapped;

        darwinCrossSysroot = pkgs.runCommand "rustc-sysroot-${pkgs.rustc.version}" { } ''
          mkdir -p $out/lib/rustlib
          ln -s ${darwinPrebuiltRustc}/bin $out/bin
          for item in ${darwinPrebuiltRustc}/lib/*; do
            if [ "$(basename "$item")" != "rustlib" ]; then
              ln -s "$item" $out/lib/
            fi
          done
          for item in ${darwinPrebuiltRustc}/lib/rustlib/*; do
            if [ "$(basename "$item")" != "x86_64-unknown-linux-gnu" ]; then
              ln -s "$item" $out/lib/rustlib/
            fi
          done
          ln -s ${darwinLinuxStd}/rust-std-x86_64-unknown-linux-gnu/lib/rustlib/x86_64-unknown-linux-gnu \
            $out/lib/rustlib/x86_64-unknown-linux-gnu
        '';

        darwinCrossRustc = pkgs.writeShellScriptBin "rustc" ''
          has_sysroot=0
          is_linux_target=0
          prev_target=0
          for arg in "$@"; do
            if [ "$prev_target" = 1 ]; then
              case "$arg" in
                *linux*) is_linux_target=1 ;;
              esac
              prev_target=0
            fi
            case "$arg" in
              --sysroot|--sysroot=*) has_sysroot=1 ;;
              --target) prev_target=1 ;;
              --target=*linux*) is_linux_target=1 ;;
              --) break ;;
            esac
          done
          extra=()
          if [ "$has_sysroot" = 0 ]; then
            extra+=(--sysroot "${darwinCrossSysroot}")
          fi
          if [ "$is_linux_target" = 0 ]; then
            extra+=(-L "${pkgs.libiconv}/lib")
          fi
          exec "${darwinPrebuiltRustc}/bin/rustc" "''${extra[@]}" "$@"
        '';

        darwinCargoZigbuild = pkgs.writeShellScriptBin "cargo-zigbuild" ''
          export PATH="${pkgs.zig_0_14}/bin:$PATH"
          export RUSTC="${darwinCrossRustc}/bin/rustc"
          unset RUSTFLAGS
          unset RUSTC_WRAPPER
          exec "${pkgs.cargo-zigbuild}/bin/.cargo-zigbuild-wrapped" "$@"
        '';
      in
      {
        packages = {
          default = zena;
          zena = zena;
        };

        # Only the test derivation. `zena-tests` is `zena` with the suite
        # appended, so listing both made `nix flake check` run the entire
        # toolchain build twice, concurrently, for one build's worth of
        # signal. On the deprioritised homelab CI guest that doubled peak
        # memory and was enough to get the job killed mid-build.
        checks = {
          test = zena-tests;
        };

        apps = {
          default = flake-utils.lib.mkApp {
            drv = zena;
            name = "zena";
          };
          zena = flake-utils.lib.mkApp {
            drv = zena;
            name = "zena";
          };
          zfx = flake-utils.lib.mkApp {
            drv = zena;
            name = "zfx";
          };
        };

        devShells.default = pkgs.mkShell {
          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = [
            nodejs
            wasmtime
            pkgs.wasm-tools
            pkgs.cloc
            pkgs.hyperfine
            pkgs.cargo
            pkgs.rustc
            pkgs.rustfmt
            pkgs.rust-analyzer
            pkgs.sccache
            # Keeps packages/workspace-hack in step with Cargo.lock, so
            # every binary resolves the same features for the crates they
            # share (`cargo hakari generate`, see DEVELOPMENT.md).
            pkgs.cargo-hakari
            # The linker rustc's wasm32-unknown-unknown target invokes, for
            # packages/wasm-web-ui's Rust example module.
            pkgs.lld
          ] ++ pkgs.lib.optionals pkgs.stdenv.isDarwin [
            pkgs.libiconv
            pkgs.zig_0_14
            darwinCargoZigbuild
          ]
            # zenafx's text stack links the system fontconfig on Linux.
            ++ pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.fontconfig ];

          # Every Rust binary on darwin links -liconv, but cargo invokes the
          # system `cc` as the linker, which reads neither NIX_LDFLAGS nor
          # finds libiconv in the nix apple-sdk SDKROOT. Point rustc at the
          # nix libiconv explicitly.
          env = {
            # Where packages/wit-parser's real-WIT check finds its corpus, so a
            # Nix shell never needs the network or a fetch step.
            ZENA_WASI_WIT = "${witCorpus}";
          } // pkgs.lib.optionalAttrs pkgs.stdenv.isDarwin {
            RUSTFLAGS = "-L${pkgs.libiconv}/lib";
          };

          shellHook = ''
            unset DEVELOPER_DIR
            echo "Zena development environment"
            echo "Node.js version: $(node --version)"
            echo "npm version: $(npm --version)"
            echo "wasmtime version: $(wasmtime --version)"
            echo "wasm-tools version: $(wasm-tools --version)"
            echo "rustc version: $(rustc --version)"
            echo ""
            echo "Run 'npm ci' to install JS dependencies"
            echo "Run 'cargo build --release -p zena' to bootstrap the zena CLI"
            echo "Run './target/release/zena build' to build the workspace"
            echo "Run './target/release/zena test' to run tests"
            echo "WASI WIT corpus: $ZENA_WASI_WIT"
          '';
        };

        # Node and nothing else, for work that needs neither Rust nor
        # wasmtime. `npm run format:check` runs prettier out of node_modules,
        # and the default shell's closure is 3.02 GB across 159 paths because
        # it carries rustc, LLVM and gcc, so CI's format job was downloading a
        # Rust toolchain to run a formatter. mkShellNoCC rather than mkShell,
        # which would put a C compiler and binutils back in.
        devShells.format = pkgs.mkShellNoCC {
          buildInputs = [ nodejs ];
        };

        # The Firebase emulators, for `./target/release/zena run emulators:start` (a zebra
        # service that enters this shell itself) and the suites that depend
        # on it. firebase-tools' closure is 1.4 GiB and the JDK's 618 MiB,
        # so they stay out of the default shell, which CI downloads.
        devShells.emulators = pkgs.mkShellNoCC {
          buildInputs = [ pkgs.firebase-tools pkgs.jdk21_headless ];
        };
      }
    );
}
