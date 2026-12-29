# 描画と入力の動作確認

[English](../../en/guide/testing.md) · [利用ガイド](../guide.md) · [設計仕様](../architecture.md)

[自動検証](#自動検証) · [テスト API](#ケースを追加する) · [性能比較](#性能を比較する) · [画面を切り替えない検証](#画面を切り替えない検証) · [TTY での確認](#tty-での表示確認)

変更した箇所に合わせて検証を選びます。Headless で合成結果を比較できても、物理画面の表示や VT 復帰には[実機確認](../../../todo.md#実機確認待ち)が必要です。

## 開発ブランチとリリース

開発ブランチと push 先は `dev` です。作業ブランチは `dev` から切り、プルリクエストも `dev` に向けます。`axial-git` の配布元 `master` は CI のみが更新します。

1. [ビルド検証](../../../.github/workflows/dev.yml)は Arch Linux のビルド・テストと Windows 版 RD クライアントのビルドを行います。プルリクエストでは検証までです。
2. `dev` への push で両方が通り、検証したコミットがまだ `dev` の先頭なら、CI が `master` を同じコミットまで早送りします。分岐していたら更新を止めます。`master` の変更を `dev` に統合して再検証してください。
3. [リリース](../../../.github/workflows/release.yml)は `master` 上のルート `Cargo.toml` の `[workspace.package]` にある `version` を確認します。同じバージョンの GitHub Release があれば既存の配布物を維持します。新しいバイナリを配布するときは `dev` でこの値と `Cargo.lock` を更新します。全クレートがこのバージョンを継承します。

GitHub Release の Linux・Windows バイナリには **x86-64-v3** 対応 CPU が必要です。配布版と同じ最適化で測るには、ビルドや `./test.sh bench` の前に次を設定します。

```sh
export CARGO_ENCODED_RUSTFLAGS=-Ctarget-cpu=x86-64-v3
export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
```

## 本体と UI のビルド

リポジトリのルートで次を実行すると、`axial` と `axial-ui` が同じディレクトリに生成されます。WMC、設定画面、情報画面を使うには両方が必要です。

```bash
python3 packaging/cargo.py build --locked
```

UI だけを変更した場合は `cargo build --locked -p axial-ui` で更新できます。設定型やコマンド解析を変更した場合は両方をビルドしてください。

## 自動検証

リポジトリのルートで実行します。通常のビルド環境と Python 3 が必要です。ケースと性能計測には PyYAML（Arch Linux では `python-yaml`）と Vulkan GPU を使います。Zenity がない環境ではウィンドウのリサイズ例とズーム計測をスキップします。

```bash
./test.sh basic                  # Benchmark aggregation, fmt, Clippy, cargo test
./test.sh basic --gpu            # + offscreen, runtime, control
./test.sh case --list
./test.sh case                   # All cases
./test.sh case live-config seat-isolation owned-layer
./test.sh case --failed
./test.sh bench                  # Release build
./test.sh bench --save target/before
./test.sh bench --compare target/before
./test.sh all                    # basic --gpu, case, bench
```

`all` も画面を切り替えません。物理出力と AV1 ハードウェア固有の試験は別に行います。
結果は `target/verification/<basic|case|bench>/report.json`、個別ログは同じ階層の `<名前>/run.log` に保存します。`CARGO_TARGET_DIR` を指定すると保存先も変わります。各分類のレポートは実行ごとに置き換わり、`--failed` は直前の失敗分を再実行します。`FAIL`・`ERROR`・`TIMEOUT` があれば終了コードは非ゼロです。`SKIP` は未検証です。

### 回帰テストを選ぶ

`./test.sh case explicit-sync shm-damage` のように、調べたいケース名を並べます。各ケースは一時ディレクトリ内の独立した Headless セッションで動きます。MCP は同じビルドの `axial-mcp` に標準入出力で接続します。

| ケース | 確認する内容 |
| --- | --- |
| `cursor-session` | 専用 Seat のカーソル取得。入場時の位置とホットスポット、透明背景の ARGB8888 画像、移動時は位置だけの更新、Seat を切り離したときの退場と保留中の取得の破棄 |
| `explicit-sync` | Acquire の遅延、2 画面からの取得、同じ DMA-BUF の再 Attach、Surface 破棄・切断時の各 Release 点 |
| `shm-damage` | Viewport ごとの枠色、角丸とカスタム枠の再読み込み、Frame Callback の進行、負座標での 1 px 更新、同一 Commit で両座標系から対角を更新、余白付き SHM 2 枚の交互利用と Release |
| `mcp-session` | 作業終了・無操作時の解放、同じプロセスでの Seat 再利用、古い観察 ID の拒否 |
| `mcp-size` | 4K 横・縦と奇数寸法での PNG サイズ、四隅の座標、上限超過の拒否 |
| `mcp-share` | 予備 Seat なしの閲覧専用共有、静止とパン・ズーム後の更新 |
| `mcp-text` | `text-input-v3` を有効にした Seat への Unicode と改行の配送 |
| `mcp-gtk` | GTK 4 での縮小時の初回クリックとドラッグ、等倍での連続移動、解放後のカメラ移動 |
| `live-config` | Mod 押下中の反映保留、再起動が必要な項目の区別、シェーダーのコンパイル失敗後の表示維持 |
| `global-shortcuts` | 専用 D-Bus と実ポータルで、登録元の確認、複数 Seat の同時押下、予備枠の再利用、許可の取り消しとダイアログの中断を検証。D-Bus、PyGObject、ホスト登録対応の `xdg-desktop-portal` が必要 |
| `seat-isolation` | 共有画面での独立したポインターとフォーカスの復帰、物理 Seat の追加・削除、予備枠が使用中のときの接続維持 |
| `xwayland` | 2 Seat のクリックとキー、サイズ制約、全画面、最小化と再表示、サブメニュー、大きな PNG の転送と別 Seat からの読み取り拒否、日本語・PRIMARY の転送、Xwayland 終了後の Wayland 入力。Xwayland、GTK 3、PyGObject が必要 |
| `owned-layer` | 同じ Viewport の別 Seat が WMC を閉じられず、起動元からは入力・終了できること |
| `wmc` | 独立した Seat で文字入力・コマンド名と PID の補完・プレビュー・確定・履歴の再編集ができること |

`explicit-sync` は選択した GPU で `linux-drm-syncobj-v1` が公開されない場合、`mcp-gtk` は GTK 4 または PyGObject がない場合にスキップします。物理出力での表示や VT 復帰、アプリごとの IME 対応は別途確認します。

### ケースを追加する

`tests/cases/<名前>/` に以下の2ファイルを置きます。実際の Axial 設定を指定する場合は同じ場所に `config.yaml` も置きます。省略時は `ime: inherit` を使います。

`session.yaml` には環境だけを記述します。`headless` は必須です。ほかに `hz`、`gpu`、`seats`、`timeout`（秒、既定30）、`env`（文字列の組）を指定できます。

```yaml
headless: 1280x720
seats: [alice]
timeout: 15
env:
  GDK_BACKEND: wayland
```

`test.py` には操作と判定を書きます。

```python
def test(axial):
    alice = axial.seat("alice")
    alice.command("move 120 100")
    assert alice.info().pointer == (120, 100)
```

[テスト API](../../../tools/headless.py) は [Seat の制御ソケット](../api/control.md)に接続します。各テストは一時 HOME と専用の Wayland ソケットを使い、実行ユーザーの権限で動きます。信頼できるスクリプトだけを実行してください。

| 操作 | 戻り値・用途 |
|---|---|
| `axial.launch(...)` / `axial.wait_until(lambda: ...)` | アプリを起動し、Window の出現などを条件で待つ。`axial.config` は実行用コピーのパス |
| `axial.seat("alice")` | `session.yaml` に指定した Seat に接続。主画面に入力するときは `seats` に `seat0` を含める |
| `alice.command("move 120 100")` / `alice.info()` | 入力を送り、画面寸法・ポインター座標・カメラ位置・倍率・フォーカスを照合 |
| `alice.windows()` / `alice.viewports()` / `alice.wmc("move #1")` | 追加 Seat で一覧の取得や WMC の実行。JSON をデコードした値を返す |
| `alice.capture()` | [画像とフレーム ID](../../../tools/axial_socket.py) を取得。`pixels` は左上から並ぶ BGRA8 で、1 行は `width × 4` バイト |

### 性能を比較する

`tests/benchmarks/<名前>/` も同じ構成です。任意の `warmup(axial)` の後、`test(axial)` 中の提出だけを集計します。起動から終了までの `trace.csv` と計測区間の `interval.json` を残します。Viewport ごとに区間内の提出数・物理 PageFlip 数と各指標の標本数、合計、p95（Nearest Rank）を算出します。GPU 時間は提出時刻を基準とし、区間後の完了も含めます。取得不能な指標は標本数 0 で合計・p95 を省略し、実測した 0 は値として残します。提出・PageFlip・更新判定のいずれもない区間は `views` が空になります。

`./test.sh bench zoom` は 1280×720 の画面で Zenity に同じテキストを表示し、等倍と半分の間を毎秒 1 往復します。1 秒の準備後、3 秒間を計測します。

`./test.sh bench damage-single damage-rows damage-square damage-dense damage-sparse damage-callbacks` で、1 行、離れた 2 行、4×4 の 16 箇所、密集・分散した 64 箇所、フレーム通知のみを比較します。準備後の 120 回を計測します。

`./test.sh bench damage-single damage-occluded damage-sparse damage-overlap` で、同じ更新を単独表示と重ねた状態で比較します。`damage-occluded` は帯状更新を完全に隠し、`damage-overlap` は分散更新の右半分を角丸の Window で覆います。GPU に送る `upload_bytes` と CPU が SHM からコピーする `shm_bytes` を別々に確認してください。

`./test.sh bench capture-rows` は離れた 2 行を共有します。静止中に新しい画像が届かないことを確認し、再開から 60 回の取得を測ります。[session.yaml](../../../tests/benchmarks/capture-rows/session.yaml) の `AXIAL_TEST_CAPTURE` で `shm`（既定）、`dmabuf`（転送のみ）、`av1`（転送と符号化）を選べます。後者 2 つは RD の Vulkan Video エンコーダーを初期化します。ネットワーク接続は不要です。

`Capture` 行の GPU p95 はコピーを含む提出全体の時間です。合成も含みます。AV1 の符号化呼び出しにかかった時間は `run.log` の `encode_ns` に 60 回分の合計として記録します。

`--save` は新規ディレクトリに結果と生データを保存します。`--compare` は CPU・GPU・ドライバー・ケースファイル・反復数・計測器の組み合わせが一致した場合に「今回 − 保存値」を表示します。JSON 内の時間は ns です。合否は計測の成否を示します。

選択したケースがすべて成功すると、`report.json` の隣に合計の `totals.json` を保存します。`--compare` では保存側も今回の選択分だけを集計します。起動と準備を除き、計測器ごとに電力量を合計し、その計測器の合計秒数で割って平均 W を求めます。測定範囲が重なる可能性があるため、異なる計測器の値は足しません。CPU 使用率も合計 CPU 時間を合計経過時間で割って求めます。

#### 電力とレイテンシを分けて測る

通常の `./test.sh bench` でも、[Axial のプロセス CPU 時計](https://man7.org/linux/man-pages/man3/clock_getcpuclockid.3.html)を区間の前後で読みます。`cpu_ns` は全スレッドの合計で、テスト用クライアントと Python ランナーは含みません。`cpu_percent` は CPU 時間を経過時間で割った使用率です。論理 CPU 1 個を使い切ると 100% になり、並列処理では 100% を超えます。差分はパーセントポイント（pp）です。

```sh
./test.sh bench idle damage-dense --energy nvidia:0 --loops 15 --save target/before-power
./test.sh bench idle damage-dense --energy nvidia:0 --loops 15 --compare target/before-power
```

`--loops` は準備を 1 回行った後、同じセッションで操作を指定回数繰り返し、まとめて 1 区間として測ります。既定は 1 回です。`--energy` を省くと計測器には触れません。CPU パッケージと GPU の電力量を同時に測るには `--energy` を繰り返します。下の例は `name` が `package-0` で、実行ユーザーが `energy_uj` を読める環境向けです。読み取れない場合はその指定を省いてください。CPU 時間から電力量を推定することはありません。

```sh
cat /sys/class/powercap/intel-rapl:0/name
./test.sh bench damage-rows damage-sparse --loops 15 \
  --energy /sys/class/powercap/intel-rapl:0/energy_uj --energy nvidia:0
```

| 指定例 | 測定範囲 |
|---|---|
| `nvidia:0` | [NVML](https://docs.nvidia.com/deploy/nvml-api/620/api/group__nvmlDeviceQueries.html) の GPU 番号 0 全体。UUID を記録します。複数 GPU では描画先と番号を照合してください |
| `/sys/class/powercap/intel-rapl:0/energy_uj` | [powercap](https://www.kernel.org/doc/html/latest/power/powercap/powercap.html) の指定ゾーン。隣の `name` で対象を確認します |
| `/sys/class/hwmon/hwmon2/energy1_input` | [hwmon](https://docs.kernel.org/hwmon/sysfs-interface.html) の該当センサー |
| `/sys/class/power_supply/BAT0/energy_now` | 放電中の[バッテリー](https://docs.kernel.org/power/power_supply_class.html)から供給したエネルギーの推定。単一の電源で測り、途中で充電状態を変えないでください |

- **省電力**　区間の前後だけで積算値を読み、単調時計と µJ 換算値を CPU 時間とともに `interval.json` に保存します。電池残量は符号を反転します。`metrics.energy` 内の各計測器の `joules` は差分、`mean_watts` は差分を読み取り間隔の秒数で割った値です。読めない、値が進まない、巻き戻る場合は計測エラーです。粗い計測器では区間を長くしてください。
- **レイテンシ**　提出から GPU 完了を CPU が観測するまでが `completion_ns`、物理 PageFlip までが `presentation_ns` です。後者はヘッドレスでは取得できません。どちらも入力から表示までの遅延を示すものではありません。
- **処理時間と仕事量**　CPU の描画記録、GPU 実行、転送量、再描画画素、描画命令を比較します。応答や電力への効果は該当する実測値で判断します。

同じ環境で実行順を入れ替えて反復し、同じ操作量なら J、静止時は平均 W を比較します。パッケージや GPU の電力量には他のアプリの負荷も含まれます。異なる測定範囲を合算しないでください。[最適化の記録](../damage-benchmarks.md)に各変更の測定条件と判断を残します。

**起動中の確認**には [WMC](controls.md#wmc) の `info stats` を使います。計測対象の画面でパネルを更新すると負荷が加わります。比較試験の前には閉じてください。`--stats-csv` の `submit_ns` は `vkQueueSubmit2` の呼び出しにかかった経過時間です。ファイルへの書き込みは別スレッドで行い、終了時に残りを回収します。書き込みキューが満杯になった記録には `end` を付けず、集計時に失敗として扱います。

**描画統計**は `./run.sh --stats -- alacritty` で各 Viewport の左上に表示できます。直近の合成フレームと物理 PageFlip の ID、件数、CPU・GPU 時間、再描画理由を表示します。ヘッドレスや仮想画面では物理表示時刻は `N/A` です。静止中は計測のために再描画しません。

**更新範囲の表示**　物理画面で **Mod + /** → `debug damage` → **Enter**。もう一度実行すると消えます。薄い青は直前の表示から変わった領域、橙の枠はバッファの再利用や Blur を考慮した通常の再描画範囲です。静止中は最後の表示を保持します。

PrintScreen（grim）は表示中の印も保存します。配信と同じ読み戻しを共有する場合は印を省きます。印の描画と消去にも負荷がかかるので、性能計測の前にオフにしてください。

**ベンチマーク**では `--stats` の代わりに `--stats-csv run.csv` を使います。既存ファイルは上書きしません。Release ビルドで同じ操作を繰り返し、起動直後を除いて Viewport と操作ごとに比較します。標準エラーに出る Vulkan デバイス名・ドライバー・選択理由と、物理出力では DRM カードと端子も記録してください。

`event` ごとの行数を数え、`at_ns`（単調時計）で区間を切ります。`start` から `end` まで、行のない区間の件数はゼロです。計測用のタイマーはありません。空欄は対象外または取得不能です。

- `wake` はイベントループの dispatch 1 回です。`wake` 列は Wayland 1、入力 2、DRM 4、制御 8、期限到達 16、GPU 通知 32、システム 64 のビット和です。初回や待ち時間ゼロの処理も含み、CPU のスリープ復帰回数とは異なります。
- `submit`、`gpu`、`flip` は同じ `frame` で結びます。提出時刻、GPU 完了を処理した時刻、物理 PageFlip 時刻を示します。個別ウィンドウ取得では `viewport` に `window-ID` が入ります。
- `layout_ns`、`list_ns`、`record_ns` は CPU 時間、`gpu_ns` は GPU 時間です。`redraw_pixels` は合成画素数、`full_redraw` は全面描画の理由（初回・無効化、変更範囲、遷移、シェーダー、ぼかし）です。`upload_bytes` はステージング転送量、`copy_bytes` は画面取得のコピー量です。
- `scanout_copy_bytes` は表示用に GPU コピーを指示した領域のバイト数です。直結と PRIME 直接描画では 0 です。バス上の実転送量は計測しません。
- `flip` の `refresh_millihz` から画面ごとの表示周期を求めます。`over_interval_total` は提出から PageFlip までが 1 周期を超えた回数です。表示期限の超過を直接測る指標ではありません。
- `inspect` は更新の判定に使い、描画には使わなかった Layout・DrawList の構築時間です。提出の時間とは分けて `inspect_*_samples` と `inspect_*_total` に集計します。
- `shm` は Commit 時の CPU コピーです。`shm_bytes` は提出前に差し替えた分も含めて一度だけ数えます。`damage_rects` は合成層で統合する前の変更数、`redraw_rects` は実際の再描画矩形数、`draw_calls` は描画命令数です。
- `reasons` は Surface 1、WM 2、カーソル 4、アニメーション 8、Callback 16、取得 32、出力変更 64 のビット和です。

## 画面を切り替えない検証

今のデスクトップを使ったまま試すには、リポジトリで `./run.sh --headless 1280x720 --duration 30 --agent seat0` を実行します。モニターには表示されません。30 秒間、[ソケット](../api/control.md)から画面を取得し、入力できます。

Headless では最初に要件を満たす Vulkan GPU を使います。比較には `--headless 1280x720 --gpu /dev/dri/renderD128` のように指定します。物理出力では `--probe` で出力カード、`--gpu` で描画 GPU を選択します。検査時には設定ファイルを読みません。

以下の検証には Vulkan Validation Layers と、ログイン時に設定される `XDG_RUNTIME_DIR` を使います。

```bash
python3 packaging/cargo.py build --workspace --locked
python3 packaging/cargo.py test --workspace --locked
export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
export VK_LAYER_VALIDATE_SYNC=1
cargo run --locked -p axial-renderer --example offscreen
python3 packaging/cargo.py test --workspace --locked -- --ignored --nocapture
grep -H '^connected$' /sys/class/drm/card*-*/status
target/debug/axial --list-gpus
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60 --gpu /dev/dri/renderD128
```

`offscreen` は4K画像の色・透明度・描画順に加え、補間中の矩形の四辺とグリッドの位置を照合します。また、2 枚の描画先を交互に使い、4 方向の回転で部分合成と全面合成の全画素が一致することを確認します。カーソルあり・なしの交互取得で、古いカーソルの消去と履歴切れ時の全面転送範囲も確認します。`same_size_viewports` は同じ解像度の取得元を切り替え、復帰時の再描画が 0 画素になることと、サイズ変更後の全面描画を確認します。`shm_tree` は専用ソケットで実際のクライアントを動かし、同期サブサーフェス、再アタッチ、アニメーション中の描画と入力座標、フレーム通知を検証します。ページフリップの完了だけをテスト側から通知します。`control` はヘッドレスで主画面の読み取り制限、Seat ごとの画像・操作の独立性、再接続時のキーとボタンの解放を確認します。

`--probe` は GBM で表示用バッファを2枚確保し、DMA-BUF として Vulkan に取り込んで描画します。再取得した各バッファに色の異なる非対称な矩形を描き、読み戻して全画素を照合します。DRM にも同じ2枚を登録し、カーネルから読み戻した形式、寸法、modifier、pitch、offset を照合します。モード変更や画面への表示は行いません。`card2` と `DP-5` は `--list-gpus` で確認した名前に置き換えてください。別 GPU を試す場合は `renderD128` も変更し、ログの `DRM PRIME`（直接描画）または `GPU copy`（転送）を確認します。後者では転送先の表示バッファもマップして照合します。Atomic Commit、PageFlip と実表示は TTY で別途確認します。

## TTY での表示確認

別の TTY にログインし、一般ユーザーでリポジトリのルートから起動します。ここではリポジトリの設定例を直接読み込み、120秒で自動終了します。

```bash
target/debug/axial --config ./config.yaml --output DP-5 --hz 60 --duration 120
```

カードをまたぐ場合は `--list-gpus` で接続先を確認し、端子名と周波数を置き換えます。片側で動画を再生しながら他方で入力し、ケーブルの抜き差し、VT 復帰、画面共有も確認します。描画 GPU を固定して比較するには `--gpu` を追加します。

```bash
target/debug/axial --config ./config.yaml --output card1-eDP-1 --hz 60 \
  --secondary card2-DP-1 120 1920 0 --stats-csv displays.csv --duration 120
```

**Home + Enter** で端末を開けます。既定の端末は Konsole です。**Mod + Q** で端末を閉じても Axial は動作を続けます。**Ctrl + Alt + Esc** で Axial を終了します。`--config` を省くとユーザーの設定、`--duration` を省くと時間制限なしで起動します。

ログ付きで 30 秒試す場合は `./test.sh display DP-5 60 30` を実行します。端子名と Hz は実機に合わせてください。起動時にログの保存先を表示します。

サイズ変更を試す場合は、次のように Zenity のテキスト表示を起動できます。`--` の後に指定したクライアントを閉じると Axial も終了します。

```bash
GDK_BACKEND=wayland target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- \
  zenity --text-info --filename=docs/jp/guide.md --width=800 --height=600
```

### アニメーションの手動確認

1. 画面端にカーソルを置いて Mod を押し、画面中央を基準に縮小して等倍枠の左右と上下に均等な余白ができることを確認します。
2. カーソルを画面端に置いたままホイールを両方向に回し、画面中央の目印が動かず、等倍枠も中央に保たれることを確認します。
3. Mod + 矢印で移動してから Mod を離し、移動先で 100% に戻ることを確認します。
4. Mod + Alt を押したままマウスをゆっくり左右に動かし、片側の辺だけがグリッド線ごとに移動することを確認します。離した瞬間にもう一度ずれないことも確認します。

Mod キーとグリッドの既定値は `--print-config` で確認できます。`--` の前に `--mod capslock --grid 64x48` を加えるか、環境変数 `AXIAL_MOD` と `AXIAL_GRID` を設定します。コマンドラインの指定を優先します。キー名は `super`、`leftsuper`、`rightsuper`、`home`、`capslock`、または Linux evdev キーコードの数値（例 `102` は Home）が使えます。Home は既定の端末起動キーと重なるため、先に [ショートカット](settings.md#ショートカット)を変更してください。

### 画面配置と描画の同期を試す

1. 2 台接続し、[Arrange displays](settings.md#複数の物理出力) で片方を回転して配置を変え、**Apply** を押す。15 秒間操作せず、両画面の向き、ポインタが通れる辺、パネルの位置が元に戻ることを確認する。
2. **Revert** と試用中の設定画面の終了でも復元を確認する。次は **Keep changes** を押し、再接続・再起動後も確定した配置が残ることを確認する。
3. [Scheduling](settings.md#描画の同期) で固定余裕と同期優先度を変更する。試用中と取り消し後は `config.yaml` が変わらず、確認後だけ保存されることを確かめる。GPU と Hz は再起動まで変わらない。

### 終了と通知の確認

作業中のアプリとは別のプロセスで、空のテスト用ウィンドウを開きます。通常の **Mod + Q** はアプリに終了を要求するので、長押しを試すときは一時的に `shortcuts.force_close` を `Mod+Shift+Q` に設定します。

1. **Mod + Shift + Q** を短く押し、ウィンドウが残ることを確認します。
2. 長押しで **Hold 5s to force quit** が表示されたら、5 秒以内に離します。通知が消え、アプリが操作できれば正常です。
3. もう一度長押しし、警告から 5 秒後に対象のプロセスが終了することを確認します。終了後はキーを離し、割り当てを元に戻します。

### 2ウィンドウでの確認

次の例では、片方をクリックして Mod + Ctrl でマウスを動かし、選んだ方だけが画面上にとどまることを確認できます。続けて Alt も押し、リサイズが加わることを試してください。

```bash
GDK_BACKEND=wayland target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- sh -c '
    zenity --text-info --filename=docs/jp/guide.md --width=800 --height=600 &
    zenity --text-info --filename=docs/jp/architecture.md --width=640 --height=480
    wait'
```

Zenity を左上から中央、右端、右下へ移動し、背景に別の画面の断片が出ないか、ウィンドウやポインタが途中で切れないかを確認します。サイズ変更、クリック位置、静止後と終了時の応答も確認してください。2台接続時は `--output` を変更して1台ずつ試します。`--hz 30` と `--hz 60` の違いを調べるときは同じ出力で比較してください。周波数だけでは DSC の有無は判定できません。

## 4K で画面が帯状に崩れる場合

RTX 4070 SUPER では、Vulkan が確保した画像を直接 KMS に渡すと、GPU で全画素が一致していても実画面では左上以外が崩れる例がありました。[Gamescope の類似報告](https://github.com/ValveSoftware/gamescope/issues/2309)を参考に、同じ GPU で描画・出力する場合は GBM に `SCANOUT | RENDERING` を指定して確保したメモリに Vulkan で直接描画します。起動ログの `GBM scanout` 2行で使用した配置とバイト数を確認できます。実表示の判定には TTY での確認が必要です。
