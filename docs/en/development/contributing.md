# Build from source and contribute

[Contents](../index.md)

Base working branches on `dev`. Target `dev` for pushes and pull requests. For a package installation see [getting started](../getting-started/install.md).

## Build on Linux

On Arch Linux / CachyOS install `base-devel` and the `depends` and `makedepends` from the [PKGBUILD](../../../packaging/aur/axial-git/PKGBUILD). Run as a regular user.

```sh
git clone --branch dev https://github.com/371tti/axial.git
cd axial
python3 packaging/cargo.py build --locked
target/debug/axial --check-config --config config.yaml
```

The [build script](../../../packaging/cargo.py) applies project patches to a copy of the pinned Smithay revision. The default build puts `axial` and `axial-ui` together. WMC, settings and the information panel need both. Use `cargo build --locked -p axial-ui` for UI-only changes. Rebuild both after changing shared configuration types or commands.

The standard build embeds the short Git commit ID, with `-dirty` for uncommitted changes to tracked files. To set an ID in CI, run `AXIAL_BUILD_ID=0123deadbeef python3 packaging/cargo.py build --locked`. Builds without a supplied ID use the ELF build ID when available. Check `axial --version` or the [diagnostic log](../troubleshooting/report.md).

Build all binaries with `python3 packaging/cargo.py build --locked --workspace --bins`. Replace `target` in examples if you set `CARGO_TARGET_DIR`. Before running without installation, [check the GPU and outputs](testing.md).

## Standalone RD clients

On Windows install the Rust MSVC toolchain, Visual Studio C++ build tools and Windows SDK, then run `cargo build --locked --release -p axial-rd-client`. Slang is unnecessary.

For Android use Linux x86_64 with stable Rust, JDK 17 or 21, CMake and the Android SDK (Platform 35, Build Tools 35.0.0, NDK 27.3.13750724). Set `ANDROID_HOME` to the SDK location and run from the repository root.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cd android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

## Submit a change

1. Review the [architecture](architecture.md) and relevant inputs and outputs. Identify a defect the existing checks would miss before choosing [tests](testing.md). Keep the revision fixed for [performance measurements](performance.md) after implementation and testing.
2. Follow the [documentation workflow](../../README.md) to mirror Japanese changes at the same English path. Normally group related code, tests and documentation in one commit. Identify outstanding hardware checks.
3. [CI](../../../.github/workflows/dev.yml) builds and tests on Arch Linux and builds the Windows RD client. Pull requests stop at verification. After both jobs pass on a push to `dev`, CI fast-forwards `master`, the source of `axial-git`, if the verified commit is still the tip. If branches diverge, integrate changes from `master` into `dev` and verify again.

## Release

To distribute new binaries, update `version` under `[workspace.package]` in [Cargo.toml](../../../Cargo.toml) and refresh `Cargo.lock` on `dev`. The [release workflow](../../../.github/workflows/release.yml) checks the version on `master` and preserves artifacts if a GitHub Release already exists for that version. Distributed Linux and Windows binaries require an x86-64-v3 CPU.
