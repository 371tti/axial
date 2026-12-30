# 設定キー一覧

[English](../../en/reference/config.md) · [目次](../index.md)

[設定の保存と検証](../configuration/settings.md) · [config.yaml](../../../config.yaml) · [wmc.yaml](#wmcyaml) · [rd.yaml](#rdyaml)

[アプリ](#セッションとアプリ) · [接続](#画面取得と接続) · [出力](#outputs) · [同期](#client_sync) · [外観と配置](#animation) · [入力](#keyboard) · [キー割り当て](#shortcuts)

`config.yaml` のキーをドット区切りで示します。`[]` は配列の各要素です。省略時は組み込みの既定値を使います。インストーラーが作るファイルには明示的な上書きがあります。未定義の設定項目はエラーになります。既存のセクションに追記し、キーを重複させないでください。

- **保存** は稼働中のファイルを保存し、全 Seat の入力操作が終わった時点、**起動** は次回の Axial 起動時です。
- 範囲は両端を含みます。`u32` は整数 0〜4,294,967,295、`i32` と `i64` は符号付き 32・64 ビット整数、`usize` は環境のポインター幅の符号なし整数です。RGB は sRGB の実数 3 個、各 0〜1 です。
- コマンドは実行ファイル名から始まる文字列配列です。先頭は空白だけにできず、全要素で NUL は使えません。`[]` を許す欄では個別に意味を示します。

## セッションとアプリ

| キー | 既定値 | 型・制約 | 反映 |
|---|---|---|---|
| `terminal` | `[konsole, --separate]` | コマンド。`shortcuts.terminal` で実行 | 保存 |
| `shell` | `[]` | コマンド。空なら起動しない | 起動 |
| `shell_helpers` | `[]` | 実行ファイルの絶対パス配列。シェルの直接の子を許可。`shell` 必須 | 起動 |
| `clipboard_helpers` | `[]` | 実行ファイルの絶対パス配列。単独起動時も選択を読み書き | 起動 |
| `single_seat_apps` | `[]` | 実行ファイルの絶対パス配列。主 Seat のみ公開 | 保存後の新規接続 |
| `xwayland` | `false` | 真偽値。X11 を有効化 | 起動 |
| `ime` | `fcitx5` | `fcitx5` / `ibus` / `inherit`（環境を引き継ぐ） | 起動 |
| `decorations` | `none` | `none` / `client`（アプリのタイトルバー） | 起動 |

3 種類の実行ファイル一覧は検証時にファイルの存在と実行ビットを確認します。[起動方法と権限](../configuration/programs.md) · [デスクトップ連携](../integrations/desktop.md)

## 画面取得と接続

| キー | 既定値 | 型・制約 | 反映 |
|---|---|---|---|
| `capture` | `true` | 真偽値。同一ユーザー用の取得ソケット | 起動 |
| `mcp` | `true` | 真偽値。画面取得が無効なら利用不可 | 起動時に画面取得が有効なら保存時 |
| `rd_server` | `null` | IPv4 / IPv6 アドレス文字列または `null`（自動起動なし）。指定時は `capture: true` 必須 | 起動時に画面取得が有効なら保存時 |
| `mcp_defaults.cursor_duration_ms` | `0` | 整数 0〜1000 ms。0 は即時移動 | `axial-mcp` 起動 |
| `mcp_defaults.idle_timeout_secs` | `300` | 正の `u32` 秒 | `axial-mcp` 起動 |

## outputs

[画面の設定](../configuration/displays.md)で保存する物理配置は別ファイルです。`outputs` の先頭が主画面です。

| キー | 既定値 | 型・制約 | 反映 |
|---|---|---|---|
| `gpu` | `null` | DRM ノードの絶対パスまたは `null`（自動） | 起動 |
| `outputs` | `[]` | 出力の配列。空で自動検出 | 起動 |
| `outputs[].connector` | 必須 | 空でなく空白を含まない一意の端子名 | 起動 |
| `outputs[].hz` | `null` | 正の `u32` Hz または `null`（自動） | 起動 |
| `outputs[].origin` | `null` | `[i64, i64]`。World 左下位置（論理 px）。`null` なら主画面は `[0, 0]`、以降は右へ | 起動 |
| `outputs[].sync` | `true` | 真偽値。`false` は更新要求時に空き時間を使う | 保存※ |
| `outputs[].sync_priority` | `0` | `i32`。大きい順に時間を確保 | 保存※ |
| `outputs[].sync_period_us` | `null` | 正の `u32` µs。`null` または画面周期未満なら画面周期 | 保存※ |
| `rotations` | `{}` | 端子名 → 時計回りの整数度 `0` / `90` / `180` / `270`。保存配置がなければ既定 0 | 起動 |
| `subpixel` | `{}` | 端子名 → `rgb` / `bgr` / `vrgb` / `vbgr` / `none`。省略時は DRM | 起動 |

※ YAML から起動時に選んだ同名端子だけに適用します。自動検出、CLI 指定、ヘッドレスでは個別の値を使いません。

## client_sync

すべて保存時に反映します。アプリの指定はフレーム通知だけに作用します。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `client_scheduling` | `immediate` | `immediate` / `spread` / `batch` / `hybrid`。後者 3 つは削除予定 |
| `frame_margin_us` | `100` | 正の `u32` µs。見積もりごとの固定余裕 |
| `client_sync` | `{}` | 空白だけでない Wayland アプリ ID または X11 クラス名 → 同期規則。完全一致 |
| `client_sync.<id>.sync` | `true` | 真偽値。`false` では通知要求だけで自動更新しない |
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
| `window_corner_radius` | `10` | 整数 0〜255 画面 px。0 は直角 |
| `animation.duration_ms` | `150` | 整数 0〜2000 ms。0 は即時 |
| `animation.easing` | `[0.25, 1, 0.5, 1]` | 3 次 Bézier の `[x1, y1, x2, y2]`。実数で x は 0〜1、y は有限 |
| `animation.mod_zoom` | `0.90` | Mod 押下時の倍率。実数 0.05〜1 |
| `animation.grid_opacity` | `0.06` | 不透明度。実数 0〜1。0 は非表示 |
| `thumbnail_fps` | `null` | 整数 0〜255 回/秒または `null`（通常）。等倍枠外のフレーム通知を 0 で保留 |
| `shaders.window_border`, `shaders.viewport_border`, `shaders.grid` | `null` | それぞれ Slang パスまたは `null`（内蔵）。相対パスは `config.yaml` 基準 |

## keyboard

[入力の設定](../configuration/input.md)は `preallocated_seats` を除き保存時に反映します。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `keyboard.layout` | `jp` | XKB 配列の文字列。複数はカンマ区切り |
| `keyboard.model` | `jp106` | XKB モデル名 |
| `keyboard.variant` | `""` | 配列に対応する XKB バリアント文字列 |
| `keyboard.options` | `""` | XKB オプション文字列 |
| `keyboard.repeat_delay_ms` | `600` | 非負の `i32` ms |
| `keyboard.repeat_rate` | `25` | 非負の `i32` 回/秒。0 で無効 |
| `physical_seats` | `[{name: seat0}]` | 1 件以上の配列。先頭が主 Seat。空き不足時は起動待ち |
| `physical_seats[].name` | 必須 | 一意の半角英数字・`-`・`_` で 1〜32 文字。`reserved-` で始まる名前は禁止、`seat0` は先頭専用 |
| `physical_seats[].devices` | `[]` | `/dev/input/by-path/` または `/dev/input/by-id/` 直下の `-event` を含むパスの配列。同じ Seat 内で重複不可 |
| `preallocated_seats` | `16` | 起動時の予備数。`usize`、設定画面は 0〜255 |

## shortcuts

すべて `shortcuts` の下に書き、保存時に反映します。[操作一覧](keys.md) · [変更手順](../configuration/input.md)

- キー名は Linux の物理キー名で、大文字小文字を区別せず `KEY_` は省略できます。evdev 番号は 1〜767 です。通常キーの 1 桁の数字は数字列のキーを表します。
- 修飾キー列は `Mod` / `Super` / `Ctrl` / `Alt` / `Shift` を重複なく `+` で連結します。キーの組み合わせは末尾を通常キーにし、その前に修飾キーと通常の前置キー最大 1 個を指定できます。`Ctrl+Alt+Esc` と `Ctrl+Alt+F1`〜`F12` は予約済みです。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `mod` | `Super` | 両 Super。`LeftSuper` / `RightSuper` や別の物理キーも可 |
| `terminal`, `next_seat` | `Home+Enter` / `Mod+F6` | 端末起動と Seat 切替のキー |
| `resize_full`, `minimize`, `restore` | `Mod+F` / `Mod+H` / `Mod+Tab` | サイズ変更、最小化、復元のキー |
| `close`, `force_close` | `Mod+Q` / `Mod+Q` | 終了要求と長押しのキー。この組だけ同じキーを許可 |
| `reset_view` | `Mod+0` | 表示を戻すキー |
| `zoom_in`, `zoom_out` | `Mod+PageUp` / `Mod+PageDown` | `Mod` を含むキー |
| `left`, `right`, `up`, `down` | `Left` / `Right` / `Up` / `Down` | 各方向の通常キー |
| `pan`, `pan_boundary` | `Mod` / `Mod+Shift` | 方向キー用修飾キー列。`pan` はマウス移動にも使用 |
| `carry`, `swap` | `Mod+Ctrl` / `Mod+Ctrl+Shift` | 方向キー用修飾キー列。`carry` はマウス移動にも使用 |
| `resize`, `resize_boundary` | `Mod+Alt` / `Mod+Alt+Shift` | 方向キー用修飾キー列。`resize` はマウス移動にも使用 |
| `focus`, `focus_visible` | `Mod+Ctrl+Alt` / `Mod+Ctrl+Alt+Shift` | 方向キー用修飾キー列 |
| `carry_resize`, `zoom` | `Mod+Ctrl+Alt` / `Mod` | マウス移動とホイール用の修飾キー列 |
| `commands` | `{Mod+Enter: [alacritty]}` | キーまたは `BTN_*` → コマンド、メディア操作名、`null`（標準割り当て解除） |
| `screenshot_editor` | `[]` | PNG を標準入力で受けるコマンド。空で直接保存 |
| `wmc` | `{Mod+M: "move ", Mod+C: "call ", Mod+Slash: ""}` | キー → 制御文字のない初期入力文字列。末尾の空白を保持 |
| `global` | `[]` | アプリへの許可の配列 |

`commands` と `wmc` は指定するとそれぞれマップ全体を置き換えます。メディア操作名は `volume_up`、`volume_down`、`mute`、`mic_mute`、`play_pause`、`play`、`pause`、`stop`、`previous`、`next` です。

`global[]` の 5 フィールドはすべて必須です。`app` と `id` は空白だけでない文字列で、組は一意です。`description` は説明文字列です。これら 3 項目は制御文字を含められません。`trigger` は前置キーなしのキーの組み合わせ、`seats` は 1 件以上の名前配列です。仮想 Seat は `virtual:writer` のように書きます。同じ Seat での重複や Axial との競合はエラーです。

## wmc.yaml

[WMC](../controls/wmc.md) を開くたびに読みます。名前表示のフォントとアクセント色は Axial の起動時と再読み込み時にも更新します。

| キー | 既定値 | 型・制約 |
|---|---|---|
| `font` | `UDEV Gothic NFLG` | 空白だけでなく、制御文字を含まない文字列 |
| `history_limit` | `100` | `usize` 件。0 は履歴なし |
| `preview` | `true` | 真偽値。プレビュー |
| `completion` | `true` | 真偽値。入力補完 |
| `palette_file` | `null` | パレットのパスまたは `null`。相対パスは `wmc.yaml` 基準 |
| `background`, `text`, `accent`, `selection` | `null` | 各 RGB または `null`。パレットファイルもこの 4 項目だけを許可 |
| `keys` | [操作ごとの既定値](../../../wmc.yaml) | 操作名 → XKB キー名（`XK_` なし）。`Ctrl` と `Shift` を併用可。既定に上書きし重複禁止 |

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
