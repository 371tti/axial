# 設定キー一覧

[目次](../index.md)

[設定の保存と検証](../configuration/settings.md) · [config.yaml](../../../config.yaml) · [wmc.yaml](#wmcyaml) · [rd.yaml](#rdyaml)

[アプリ](#セッションとアプリ) · [接続](#画面取得と接続) · [出力](#outputs) · [同期](#client_sync) · [外観と配置](#animation) · [入力](#keyboard) · [キー割り当て](#shortcuts)

`.` は YAML の階層、`[]` は配列の各要素を表します。省略時は組み込みの既定値を使います。インストーラーが作るファイルには明示的な上書きがあります。未定義の設定項目はエラーになります。既存のセクションに追記し、キーを重複させないでください。

- **保存** は稼働中のファイルを保存し、全 Seat の入力操作が終わった時点、**起動** は次回の Axial 起動時です。
- 範囲は両端を含みます。`u32` は整数 0〜4,294,967,295、`i32` と `i64` は符号付き 32・64 ビット整数、`usize` は環境のポインター幅の符号なし整数です。RGB は sRGB の実数 3 個、各 0〜1 です。
- コマンドは実行ファイル名から始まる文字列配列です。先頭は空白だけにできず、全要素で NUL は使えません。

## セッションとアプリ

| キー | 既定値 | 型・制約 | 反映 |
|---|---|---|---|
| `terminal` | `[konsole, --separate]` | コマンド。`shortcuts.terminal` で実行します。 | 保存 |
| `shell` | `[]` | コマンド。空なら起動しません。 | 起動 |
| `shell_helpers` | `[]` | 実行ファイルの絶対パス配列。シェルの直接の子に権限を与えます。`shell` が必要です。 | 起動 |
| `clipboard_helpers` | `[]` | 実行ファイルの絶対パス配列。単独で起動しても選択内容を読み書きできます。 | 起動 |
| `single_seat_apps` | `[]` | 実行ファイルの絶対パス配列。主 Seat だけを公開します。 | 保存後の新規接続 |
| `xwayland` | `false` | 真偽値。X11 を有効にします。 | 起動 |
| `ime` | `fcitx5` | `fcitx5` / `ibus` / `inherit`（環境を引き継ぎます） | 起動 |
| `decorations` | `none` | `none` / `client`（アプリのタイトルバー） | 起動 |

3 種類の実行ファイル一覧については、検証時に各ファイルの存在と実行ビットを確認します。[起動方法と権限](../configuration/programs.md) · [デスクトップ連携](../integrations/desktop.md)

## 画面取得と接続

| キー | 既定値 | 型・制約 | 反映 |
|---|---|---|---|
| `capture` | `true` | 真偽値。同一ユーザー用の取得ソケット | 起動 |
| `mcp` | `true` | 真偽値。画面取得が無効なら使えません。 | 起動時に画面取得が有効なら保存時 |
| `rd_server` | `null` | IPv4 / IPv6 アドレス文字列または `null`（自動起動なし）。アドレスを指定するには `capture: true` が必要です。 | 起動時に画面取得が有効なら保存時 |
| `mcp_defaults.cursor_duration_ms` | `0` | 整数 0〜1000 ms。0 ならすぐに移動します。 | `axial-mcp` 起動 |
| `mcp_defaults.idle_timeout_secs` | `300` | 正の `u32` 秒 | `axial-mcp` 起動 |

## outputs

[画面の設定](../configuration/displays.md)で保存する物理配置は別ファイルです。`outputs` の先頭が主画面です。

| キー | 既定値 | 型・制約 | 反映 |
|---|---|---|---|
| `gpu` | `null` | DRM ノードの絶対パスまたは `null`（自動） | 起動 |
| `outputs` | `[]` | 出力の配列。空なら自動検出します。 | 起動 |
| `outputs[].connector` | 必須 | 空でなく空白を含まない一意の端子名 | 起動 |
| `outputs[].hz` | `null` | 正の `u32` Hz または `null`（自動） | 起動 |
| `outputs[].origin` | `null` | `[i64, i64]`。左下の World 座標（論理 px）です。`null` なら主画面を `[0, 0]` に置き、以降は右に並べます。 | 起動 |
| `outputs[].sync` | `true` | 真偽値。`false` なら更新要求に応じて空き時間に描画します。 | 保存※ |
| `outputs[].sync_priority` | `0` | `i32`。値の大きい順に時間を確保します。 | 保存※ |
| `outputs[].sync_period_us` | `null` | 正の `u32` µs。`null` または画面の周期より短い値なら、画面の周期を使います。 | 保存※ |
| `rotations` | `{}` | 端子名 → 時計回りの整数度 `0` / `90` / `180` / `270`。保存済みの配置がない場合の既定は 0 度です。 | 起動 |
| `subpixel` | `{}` | 端子名 → `rgb` / `bgr` / `vrgb` / `vbgr` / `none`。省略時は DRM の報告値を使います。 | 起動 |

※ YAML から起動時に選んだ同名端子だけに適用します。自動検出、CLI 指定、ヘッドレスでは個別の値を使いません。

## client_sync

すべて保存時に反映します。アプリの指定はフレーム通知だけに作用します。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `client_scheduling` | `immediate` | `immediate` / `spread` / `batch` / `hybrid`。後者 3 つは削除予定です。 |
| `frame_margin_us` | `100` | 正の `u32` µs。見積もりごとの固定余裕 |
| `client_sync` | `{}` | 空白だけでない Wayland アプリ ID または X11 クラス名 → 同期規則。完全一致 |
| `client_sync.<id>.sync` | `true` | 真偽値。`false` の場合、通知を要求しただけでは自動更新されません。 |
| `client_sync.<id>.sync_period_us` | `null` | 正の `u32` µs または `null`（制限なし）。同期時の Surface ごとの最短通知間隔 |

## animation

[外観と配置](../configuration/appearance.md)のうち `grid` は起動時、ほかは保存時に反映します。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `grid` | `[120, 135]` | 幅と高さ。各整数 1〜2,147,483,647 論理 px |
| `initial_size` | `[50vw, 100vh]` | 起動時の幅と高さ。各 `u32`（マス）、`u32` に `px` / `vw` / `vh` を付けた値、または `full` |
| `initial_position` | `cascade` | 起動・復元時の `center` / `cascade` / `avoid` |
| `theme` | `fixed` | `fixed` / `relative`（Desktop） |
| `accent` | `null` | 固定テーマの RGB または `null`（内蔵色） |
| `unfocused_border_color` | `[0.32, 0.35, 0.40]` | RGB または `null`（非フォーカス枠なし） |
| `window_corner_radius` | `10` | 整数 0〜255 画面 px。0 なら直角です。 |
| `animation.duration_ms` | `150` | 整数 0〜2000 ms。0 なら即座に切り替わります。 |
| `animation.easing` | `[0.25, 1, 0.5, 1]` | 3 次 Bézier の `[x1, y1, x2, y2]`。x は 0〜1 の実数、y は有限の実数です。 |
| `animation.mod_zoom` | `0.90` | Mod 押下時の倍率。実数 0.05〜1 |
| `animation.grid_opacity` | `0.06` | 不透明度。実数 0〜1。0 なら非表示です。 |
| `thumbnail_fps` | `null` | 整数 0〜255 回/秒または `null`（通常）。0 なら等倍枠外のフレーム通知を保留します。 |
| `shaders.window_border`, `shaders.viewport_border`, `shaders.grid` | `null` | それぞれ Slang パスまたは `null`（内蔵）。相対パスの基準は `config.yaml` のあるディレクトリです。 |

## keyboard

[入力の設定](../configuration/input.md)は `preallocated_seats` を除き保存時に反映します。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `keyboard.layout` | `jp` | XKB 配列の文字列。複数の配列はカンマで区切ります。 |
| `keyboard.model` | `jp106` | XKB モデル名 |
| `keyboard.variant` | `""` | 配列に対応する XKB バリアント文字列 |
| `keyboard.options` | `""` | XKB オプション文字列 |
| `keyboard.repeat_delay_ms` | `600` | 非負の `i32` ms |
| `keyboard.repeat_rate` | `25` | 非負の `i32` 回/秒。0 で無効になります。 |
| `physical_seats` | `[{name: seat0}]` | 1 件以上の配列。先頭が主 Seat です。空きが足りない場合は次回起動時に反映します。 |
| `physical_seats[].name` | 必須 | 半角英数字・`-`・`_` を使い、1〜32 文字で一意の名前を付けます。`reserved-` で始まる名前は使えません。`seat0` は先頭専用です。 |
| `physical_seats[].devices` | `[]` | `/dev/input/by-path/` または `/dev/input/by-id/` 直下の `-event` を含むパスの配列。同じ Seat 内では重複できません。 |
| `preallocated_seats` | `16` | 起動時の予備数。`usize` で、設定画面では 0〜255 を指定できます。 |

## shortcuts

すべて `shortcuts` の下に書き、保存時に反映します。[操作一覧](keys.md) · [変更手順](../configuration/input.md)

- キー名は Linux の物理キー名で、大文字小文字を区別せず `KEY_` は省略できます。evdev 番号は 1〜767 です。通常キーの 1 桁の数字は数字列のキーを表します。
- 修飾キー列は `Mod` / `Super` / `Ctrl` / `Alt` / `Shift` を重複なく `+` で連結します。キーの組み合わせは末尾を通常キーにし、その前に修飾キーと通常の前置キー最大 1 個を指定できます。`Ctrl+Alt+Esc` と `Ctrl+Alt+F1`〜`F12` は予約済みです。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `mod` | `Super` | 左右の Super が使えます。`LeftSuper` / `RightSuper` や別の物理キーも指定できます。 |
| `terminal`, `next_seat` | `Home+Enter` / `Mod+F6` | 端末起動と Seat 切替のキー |
| `resize_full`, `minimize`, `restore` | `Mod+F` / `Mod+H` / `Mod+Tab` | サイズ変更、最小化、復元のキー |
| `close`, `force_close` | `Mod+Q` / `Mod+Q` | 終了要求と長押しのキー。この組だけは同じキーを指定できます。 |
| `reset_view` | `Mod+0` | 表示を戻すキー |
| `zoom_in`, `zoom_out` | `Mod+PageUp` / `Mod+PageDown` | `Mod` を含むキー |
| `left`, `right`, `up`, `down` | `Left` / `Right` / `Up` / `Down` | 各方向の通常キー |
| `pan`, `pan_boundary` | `Mod` / `Mod+Shift` | 方向キー用修飾キー列。`pan` はマウス移動にも使います。 |
| `carry`, `swap` | `Mod+Ctrl` / `Mod+Ctrl+Shift` | 方向キー用修飾キー列。`carry` はマウス移動にも使います。 |
| `resize`, `resize_boundary` | `Mod+Alt` / `Mod+Alt+Shift` | 方向キー用修飾キー列。`resize` はマウス移動にも使います。 |
| `focus`, `focus_visible` | `Mod+Ctrl+Alt` / `Mod+Ctrl+Alt+Shift` | 方向キー用修飾キー列 |
| `carry_resize`, `zoom` | `Mod+Ctrl+Alt` / `Mod` | マウス移動とホイール用の修飾キー列 |
| `commands` | `{Mod+Enter: [alacritty]}` | キーまたは `BTN_*` → コマンド、メディア操作名、`null`（標準割り当て解除） |
| `screenshot_editor` | `[]` | PNG を標準入力で受けるコマンド。空なら直接保存します。 |
| `wmc` | `{Mod+M: "move ", Mod+C: "call ", Mod+Slash: ""}` | キー → 制御文字のない初期入力文字列。末尾の空白を保持します。 |
| `global` | `[]` | アプリへの許可の配列 |

`commands` と `wmc` は指定するとそれぞれマップ全体を置き換えます。メディア操作名は `volume_up`、`volume_down`、`mute`、`mic_mute`、`play_pause`、`play`、`pause`、`stop`、`previous`、`next` です。

`global[]` の 5 フィールドはすべて必須です。`app` と `id` は空白だけでない文字列で、組は一意です。`description` は説明文字列です。これら 3 項目は制御文字を含められません。`trigger` は前置キーなしのキーの組み合わせ、`seats` は 1 件以上の名前配列です。仮想 Seat は `virtual:writer` のように書きます。同じ Seat での重複や Axial との競合はエラーです。

## wmc.yaml

[WMC](../controls/wmc.md) を開くたびに読みます。名前表示のフォントとアクセント色は Axial の起動時と再読み込み時にも更新します。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `font` | `UDEV Gothic NFLG` | 文字列。空白だけの名前や制御文字は使えません。 |
| `history_limit` | `100` | `usize` 件。0 なら履歴を残しません。 |
| `preview` | `true` | 真偽値。プレビュー |
| `completion` | `true` | 真偽値。入力補完 |
| `palette_file` | `null` | パレットのパスまたは `null`。相対パスの基準は `wmc.yaml` のあるディレクトリです。 |
| `background`, `text`, `accent`, `selection` | `null` | 各 RGB または `null`。パレットファイルに指定できるのもこの 4 項目だけです。 |
| `keys` | [操作ごとの既定値](../../../wmc.yaml) | 操作名 → XKB キー名（`XK_` なし）。`Ctrl` と `Shift` を併用できます。指定した操作の既定値を上書きします。キーは重複できません。 |

色ごとに個別指定 → パレットファイル → デスクトップ配色 → 内蔵色の順に採用します。内蔵色は上記の順に `[0.047, 0.063, 0.094]`、`[0.95, 0.97, 1]`、`[0.43, 0.84, 0.98]`、`[0.18, 0.35, 0.62]` です。

## rd.yaml

[RD サーバー](../integrations/rd.md)起動時に読みます。映像の 3 項目はクライアントが指定したものだけ接続ごとに上書きします。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `port` | `4433` | 整数 1〜65535、UDP |
| `stats` | `false` | 真偽値。映像と通信の統計ログ |
| `fps` | `30` | 整数 1〜240 フレーム/秒 |
| `bitrate` | `5000000` | 整数 500000〜500000000 bit/s |
| `max_q_index` | `200` | AV1 量子化指数の上限。整数 1〜220 |
