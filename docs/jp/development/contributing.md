# ソースビルドと開発フロー

[目次](../index.md)

開発の起点、push 先、プルリクエストの宛先は `dev` です。作業ブランチも `dev` から分けます。パッケージとしてインストールする場合は[導入手順](../getting-started/install.md)を参照してください。

## Linux でビルドする

Arch Linux / CachyOS では [PKGBUILD](../../../packaging/aur/axial-git/PKGBUILD) の `depends`・`makedepends` と `base-devel` を用意します。一般ユーザーで実行してください。

```sh
git clone --branch dev https://github.com/371tti/axial.git
cd axial
python3 packaging/cargo.py build --locked
target/debug/axial --check-config --config config.yaml
```

[ビルドスクリプト](../../../packaging/cargo.py)は固定した Smithay のコピーにプロジェクトの修正を適用します。既定では `axial` と `axial-ui` が同じ場所に生成されます。WMC、設定、情報画面には両方が必要です。UI だけの変更なら `cargo build --locked -p axial-ui`、共通の設定型やコマンドの変更なら両方を更新します。

標準ビルドは Git の短縮コミット ID を埋め込みます。追跡ファイルに未コミットの変更がある場合は `-dirty` が付きます。CI などで指定するには `AXIAL_BUILD_ID=0123deadbeef python3 packaging/cargo.py build --locked` を使います。ID が渡されなかったビルドでは、利用できれば ELF の Build ID を表示します。`axial --version` と[診断ログ](../troubleshooting/report.md)で確認できます。

全バイナリは `python3 packaging/cargo.py build --locked --workspace --bins` で作れます。`CARGO_TARGET_DIR` を指定した場合は以降の `target` を読み替えます。インストールせずに起動する前に [GPU と出力の確認](testing.md)を行います。

## RD クライアント単体

Windows は Rust の MSVC ツールチェーン、Visual Studio の C++ ビルドツール、Windows SDK を用意し、`cargo build --locked --release -p axial-rd-client` を実行します。Slang は不要です。

Android は Linux x86_64 で Rust stable、JDK 17 または 21、CMake、Android SDK（Platform 35、Build Tools 35.0.0、NDK 27.3.13750724）を用意します。`ANDROID_HOME` を SDK の場所に設定してリポジトリのルートから実行します。

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cd android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

## 変更を提出する

1. [設計](architecture.md)と対象の入出力を確認し、既存の検証が見逃す不具合を特定してから[テスト](testing.md)を選びます。[性能測定](performance.md)は実装とテストの完了後、対象を固定して行います。
2. [文書の更新手順](../../README.md)に従い、日本語の変更を同じパスの英語版にも反映します。同じ目的の実装・テスト・文書は原則 1 コミットにまとめます。実機で未確認の項目は明記します。
3. [CI](../../../.github/workflows/dev.yml) は Arch Linux のビルド・テストと Windows RD クライアントのビルドを行います。プルリクエストは検証までです。`dev` への push が両方を通過し、検証したコミットがまだ先頭なら、CI が `axial-git` の配布元 `master` を早送りします。分岐していたら `master` の変更を `dev` に統合して再検証します。

## リリース

新しいバイナリを配布する場合は `dev` で [Cargo.toml](../../../Cargo.toml) の `[workspace.package]` の `version` と `Cargo.lock` を更新します。[リリース処理](../../../.github/workflows/release.yml)は `master` でバージョンを確認し、同じ版の GitHub Release があれば既存の配布物を維持します。Linux・Windows の配布バイナリは x86-64-v3 対応 CPU が必要です。
