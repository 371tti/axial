# Axial 設計仕様

[English](../en/architecture.md)

Axial は一つの World に Window を置き、各 Viewport から必要な範囲を合成する Vulkan ベースの Wayland コンポジタ。実画面と外部バッファで同じ配置・入力判定・合成処理を使う。Seat は操作先の Viewport とフォーカス先の Window を別々に持つ。

ここには合意した目標仕様を記す。現行の使い方は [利用ガイド](guide.md)、公開済みの機能は [Wayland API 対応表](wayland-api.md)、実装順と未完了の作業は [タスク一覧](../../todo.md#対応順) を参照する。

## 分野別の仕様

| 調べたいこと | 参照先 |
|---|---|
| Window の配置、グリッド、同時操作 | [World と Rect](wm.md) · [Seat](wm.md#seat-と-layout) · [方向キー](wm.md#方向キーの操作) · [Swap](wm.md#swap) |
| コマンドで探す、移動する、呼び出す | [WMC](wmc.md) · [補完](wmc.md#wmc-の検索と補完) · [実行](wmc.md#wmc-の配置と実行) |
| アプリ・Shell と入力をやり取りする | [Wayland と入力](wayland.md) · [入力位置の判定](wayland.md#入力位置の判定) · [画面ロック](wayland.md#画面ロック) |
| クライアントの画像を取り込み、安全に再利用する | [DMA-BUF](buffers.md#linux-dma-buf) · [SHM](buffers.md#shm) · [GPU 同期](buffers.md#gpu-synchronization--lifetime) |
| 矩形を合成し、移動や変形を描く | [描画](rendering.md) · [アニメーション](rendering.md#animation) · [色と透過](rendering.md#color--alpha) |
| 実画面に表示する、外部から画像を取得する | [出力と KMS](outputs.md) · [実画面の配置](outputs.md#実画面の配置) · [画面取得](outputs.md#capture-と-headless) |
| いつ描画し、いつアプリに通知するか | [描画需要](frames.md) · [Frame Callback](frames.md#frame-callback) · [表示時刻](frames.md#presentation-feedback) · [計測](frames.md#viewport-ごとの描画計測) |
| リモートからログインして操作する | [RD](remote-desktop.md) · [接続と切断](remote-desktop.md#rd-の-viewport-選択と切断) · [AV1 映像](remote-desktop.md#rd-の映像経路) |
| AI から Viewport を観察・操作する | [axial-mcp](axial-mcp.md) |
| 変更後に何を確認するか | [検証の段階と受け入れ条件](validation.md) · [実機確認の手順](guide/testing.md#tty-での表示確認) |

## 責務とデータの流れ

軸に平行な矩形を基本単位とし、GPU の Graphics Pipeline と固定機能で合成する。配置・操作・視覚表現は WM が決める。

| Crate | 責務 |
|---|---|
| `axial-renderer` | GPU Resource、Texture、Shader、描画実行、GPU 同期 |
| `axial-wl` | Wayland Protocol、Surface、Input、Session、DRM/KMS |
| `axial-core` | EventLoop、WM API、描画入力生成、描画・表示の調停 |
| `axial-wm` | Layout、Interaction、Camera、Animation、Policy |
| `axial-management` | World のスナップショット、配置要求、IPC の形式と検証 |
| `axial-wmc` | UI 非依存の検索・補完、構文解析、配置計算、実行要求 |
| `axial-wmc-ui` | 別プロセスの Wayland 入力パネルと配置プレビュー |
| `axial-desktop` | RD と MCP が共有するローカルの Viewport 取得、Wayland 転送、Seat 入力 |
| `axial-mcp` | MCP ホストが別プロセスで起動する stdio サーバー。画面の観察、入力、カメラとウィンドウの操作 |
| `axial-rd-server` / `axial-rd-client` | リモート接続、入力の送受信、映像の符号化と復号 |
| `axial-rd-protocol` | RD のサーバーとクライアントが共有する通信形式 |
| `axial-rd-video` | AV1 の符号化・復号、色変換と表示。Linux は Vulkan Video、Windows クライアントは D3D11 Video と DXGI |

Renderer と WL は互いに依存しない。Renderer は単独利用可能とし、Core は両者を統合する WM 開発用 Runtime Library とする。

Core は境界で必要な値・FD・ID を受け渡す。これらの受け渡しだけを目的とした汎用 Backend Interface や追加 Crate は導入しない。

```text
WM Layout ──────────────┐
WL SurfaceTree ─────────┼─ Core: DrawList ─ Renderer ─┬─ KMS
Core Surface Texture ───┘                            └─ 外部バッファ
```

## 状態の所有者

| 状態 | 所有主体 |
|---|---|
| Protocol State / SurfaceTree / Window Role | WL / Smithay |
| Protocol Pending State | WL / Smithay |
| Seat / Focus / Grab / Output | WL |
| DRM Framebuffer / KMS 利用状態 | WL |
| Window Rect / Order / Viewport Rect / Animation | WM |
| Surface と現在の Texture の対応 | Core |
| 描画需要 / 提出と表示の対応 | Core |
| Texture / Pipeline / RenderTarget / GPU Submission | Renderer |

## 設計上の不変条件

既存の構造が正しさの確認を難しくする場合は、責務と状態の所有関係から積極的に作り直す。[RD](remote-desktop.md) はサーバー・クライアント・通信プロトコルを全面刷新した。旧 RD との互換性は維持せず、Viewport 取得・Seat 入力・Shell は本体の共通機構を使う。

1. 各状態の所有者は一つに決める。論理状態は一つのイベントループで更新し、共有可変状態や全体の世代管理、通知の連鎖を持ち込まない。
2. 関連する変更をすべて確定してから、必要なときだけ DrawList を生成する。Scene 全体の永続スナップショットや描画待ちのフレームを蓄積しない。
3. クライアントのバッファ、GPU の処理、画面表示はそれぞれ利用終了を確認する。使用中のリソースは変更・破棄・再利用しない。
4. Wayland と Vulkan の契約を守る。実際の要件がないコピー、待機、中間表現、汎用機構を追加しない。

## 設定の再読み込み

`config.yaml` の保存と同じディレクトリ内へのファイル置換を inotify で検出する。SIGHUP でも同じファイルを読み直す。Core がイベントをまとめ、全 Seat のキーとボタンが離れた時点で設定を適用する。CLI と環境変数による起動時の上書きは維持する。

- 実行中に変更できる項目は `theme`、`shortcuts`、`terminal`、`initial_size`、`animation`、`thumbnail_fps`。全 Seat の割り当てを一度に更新する。アニメーション設定を変えた場合は進行中の遷移を目標 Rect で完了する。
- `keyboard`、`ime`、`grid`、`rotations`、`decorations`、`shaders`、`preallocated_seats`、`shell`、`shell_helpers`、`clipboard_helpers`、`xwayland`、`capture`、`rd_server` は起動時に確定する。これらの変更や設定エラーがある場合はファイル全体の反映を見送り、理由を記録する。
- 成功時は直前に適用した設定との差分（項目名）か変更なしを、失敗時は理由を記録し、標準のデスクトップ通知で非同期に伝える。WMC のラベル設定の読み込みに失敗した場合は以前のスタイルを維持して警告する。通知サービスの応答をイベントループで待たない。
- Window、Viewport、フォーカス、接続中の Seat は維持する。WMC の UI 設定は引き続きパネル起動時に読む。

<a id="reload-plan"></a>
### 部分反映の設計（#76、未実装）

1. 設定の所有者は、現在有効な値だけを差分の基準にする。起動時と同じ上書き・検証を候補全体に行う。設定が不正なら状態を変えない。
2. 有効な候補を「今反映できる変更」と「再起動が必要な変更」に分ける。まず上記の実行中に変更できる 6 項目を対象とする。再起動待ちの値に依存する変更は一緒に保留する。
3. Core は入力が解放された時点で、準備済みの変更を全 Seat にまとめて反映する。準備失敗時は旧状態を維持する。成功時も差分の基準に書き戻すのは反映した値だけとする。
4. 通知は「反映済み」と「再起動待ち」を分ける。例えば `theme` と `grid` を変えると `theme` だけ反映される。同じ内容を再保存しても `grid` は保留に残り、稼働中の値に戻すと消える。

次に `keyboard` のリピート設定、配列、`shaders` の順で対象を広げる。キー設定は全 Seat と WM のリピート処理を揃える。シェーダーは同じパスの内容変更も再読み込み時に判定し、新しいパイプラインの準備後に切り替える。GPU が使い終えるまで旧リソースを保持する。

## 対象範囲

コンポジタ本体は単一 GPU、単一 Graphics Queue、同時に一つの GPU 提出を前提とする。物理出力は同一 DRM カード上で複数扱える。Headless は 1 出力。いずれも Viewport 数は予備 Seat 数に依存しない。クライアントのバッファは SHM、Linux DMA-BUF、Single Pixel に対応する。

以下の制限はコンポジタ本体に適用する。別プロセスの [RD の映像処理](remote-desktop.md#rd-の映像経路) は独自の Vulkan デバイスと映像用 Queue を使う。

### 非対応・非導入事項

- Explicit Sync Protocol
- 複数 GPU にまたがる物理出力
- Fractional Scaling Protocol
- FIFO / Commit Timing Protocol / 組み込みの X11 ウィンドウ管理（[外部 Satellite に委譲](wayland.md#セッションとシェル)）
- Direct Scanout / Hardware Overlay / Hardware Cursor
- Surface 内の Damage による部分転送 / 描画の Occlusion Culling
- Compute 合成 / HDR / ICC Profile / 広色域
- Bindless / 大規模 Instancing / Texture Atlas
- 汎用 WM 操作 IPC / GPU Device Recovery
- 永続 Scene / ECS / 汎用 SceneGraph / RenderGraph
- 汎用 Transaction / Frame Queue / Resource Hazard Engine

非対応機能のための Placeholder・Trait・Registry・設定項目は作らない。

## 参考資料

実装時には採用した Smithay のバージョン、対象 Vulkan Driver、Linux DRM/KMS の仕様を確認する。

- [Wayland Protocol Specification](https://wayland.freedesktop.org/docs/html/apa.html)
- [Smithay — Wayland Compositor](https://docs.rs/smithay/latest/smithay/wayland/compositor/)
- [Smithay — DRM Backend](https://smithay.github.io/smithay/smithay/backend/drm/index.html)
- [Vulkan Specification — Synchronization and Cache Control](https://docs.vulkan.org/spec/latest/chapters/synchronization.html)
- [Vulkan Specification — Additional Capabilities](https://docs.vulkan.org/spec/latest/chapters/capabilities.html)
- [Linux DRM/KMS Documentation](https://docs.kernel.org/gpu/drm-kms.html)
