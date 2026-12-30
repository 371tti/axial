# Axial 設計仕様

[English](../en/architecture.md) · [目次](../README.md)

Axial は一つの World に Window を置き、各 Viewport から必要な範囲を合成する Vulkan ベースの Wayland コンポジタ。実画面と外部バッファで同じ配置・入力判定・合成処理を使う。Seat は操作先の Viewport とフォーカス先の Window を別々に持つ。

ここには合意した目標仕様を記す。現行の使い方は [利用ガイド](guide.md)、外部連携は [API と安定性](api.md) と [Wayland API 対応表](wayland-api.md)、実装順と未完了の作業は [タスク一覧](../../todo.md#対応順) を参照する。

[コアと Runtime の分担](design/README.md)に、操作を受け付ける場所と、各描画先の差分を確定する時点をまとめる。

## 分野別の仕様

| 調べたいこと | 参照先 |
|---|---|
| Window の配置、グリッド、同時操作 | [World と Rect](wm.md) · [Seat](wm.md#seat-と-layout) · [方向キー](wm.md#方向キーの操作) · [Swap](wm.md#swap) |
| コマンドで探す、移動する、呼び出す | [WMC](wmc.md) · [展開式パネル](wmc.md#panel) · [補完](wmc.md#wmc-の検索と補完) · [実行](wmc.md#wmc-の配置と実行) |
| アプリ・Shell と入力をやり取りする | [Wayland と入力](wayland.md) · [単一 Seat への配送](wayland.md#入力に使う-seat-が一つの接続) · [入力位置の判定](wayland.md#入力位置の判定) · [画面ロック](wayland.md#画面ロック) |
| クライアントの画像を取り込み、安全に再利用する | [DMA-BUF](buffers.md#linux-dma-buf) · [SHM](buffers.md#shm) · [GPU 同期](buffers.md#gpu-synchronization--lifetime) |
| 矩形を合成し、移動や変形を描く | [描画](rendering.md) · [アニメーション](rendering.md#animation) · [色と透過](rendering.md#color--alpha) |
| 実画面に表示する、外部から画像を取得する | [出力と KMS](outputs.md) · [実画面の配置](outputs.md#実画面の配置) · [画面取得](outputs.md#capture-と-headless) |
| いつ描画し、いつアプリに通知するか | [描画需要](frames.md) · [Frame Callback](frames.md#frame-callback) · [表示時刻](frames.md#presentation-feedback) · [計測](frames.md#viewport-ごとの描画計測) |
| リモートからログインして操作する | [RD](remote-desktop.md) · [接続と切断](remote-desktop.md#rd-の-viewport-選択と切断) · [AV1 映像](remote-desktop.md#rd-の映像経路) |
| AI から Viewport を観察・操作する | [axial-mcp](axial-mcp.md) |
| 変更後に何を確認するか | [検証の段階と受け入れ条件](validation.md) · [実機確認の手順](guide/testing.md#tty-での表示確認) |
| 性能を比較し、変更の採否を決める | [判断基準](rendering-optimization.md) · [差分更新の測定記録](damage-benchmarks.md) · [RD の性能調査](rd-performance.md) |

## 責務とデータの流れ

軸に平行な矩形を基本単位とし、GPU の Graphics Pipeline と固定機能で合成する。配置・操作・視覚表現は WM が決める。

| Crate | 責務 |
|---|---|
| `axial-renderer` | GPU Resource、Texture、Shader、描画実行、GPU 同期 |
| `axial-wl` | Wayland Protocol、Surface、Input、Session、DRM/KMS |
| `axial` | Runtime、イベントループ、実行時の権限確認、描画入力生成、提出・表示・通知の調停 |
| `axial-core` | Window と入力の値型、座標変換、描画要素、可視領域、画像と合成の差分 |
| `axial-wm` | Layout、Interaction、Camera、Animation、Policy |
| `axial-management` | World のスナップショット、配置要求、IPC の形式と検証 |
| `axial-config` | 本体と設定画面で共有する設定型、ショートカットの解析、`config.yaml` と `wmc.yaml` の読み込み |
| `axial-management::command` | UI 非依存の検索・補完、構文解析、配置計算、実行要求 |
| `axial-ui` | 別プロセスの Wayland 入力パネル、配置プレビュー、情報・設定画面 |
| `axial-desktop` | RD と MCP が共有するローカルの Viewport 取得、Wayland 転送、Seat 入力 |
| `axial-mcp` | MCP ホストが別プロセスで起動する stdio サーバー。画面の観察、入力、カメラとウィンドウの操作 |
| `axial-rd-server` / `axial-rd-client` | リモート接続、入力の送受信、映像の取得と再生 |
| `axial-rd-android` / `android/app` | 共有 RD 通信と JNI、Android の操作画面と MediaCodec による映像表示 |
| `axial-rd` | 双方が共有する通信形式、AV1 の符号化・復号、色変換と表示。Linux は Vulkan Video、Windows クライアントは D3D11 Video と DXGI |

`axial settings` と `axial info` は同じディレクトリにある `axial-ui` を起動する。設定画面は GPU・出力の一覧取得時と保存前の検証時にだけ本体を呼び出す。保存時は本体の `--check-config` で一時ファイルを検証してから設定ファイルを置き換える。

[Runtime](../../src/runtime.rs) が [WM](../../crates/axial-wm/src/api.rs)、WL、Renderer を接続する。Renderer と WL は実行時に互いを参照しない。どちらも [Core の差分](../../crates/axial-core/src/damage.rs)を同じ論理座標と世代で扱う。Core にはプロトコルのオブジェクトや GPU ハンドルを渡さない。

```text
WM Layout ──────────────┐
WL SurfaceTree ─────────┼─ Runtime の DrawList → Core の差分 → Renderer ┬─ KMS
Desktop Surface Texture ┘                                              └─ 取得先
```

## 状態の所有者

| 状態 | 所有主体 |
|---|---|
| Protocol State / SurfaceTree / Window Role | WL / Smithay |
| Protocol Pending State | WL / Smithay |
| Seat / Focus / Grab / Output | WL |
| DRM Framebuffer / KMS 利用状態 | WL |
| Window Rect / Order / Viewport Rect / Animation | WM |
| Surface と現在の Texture の対応 | Runtime |
| 描画需要 / 提出と表示の対応 | Runtime |
| 論理合成の履歴 | 取得元ごとの Composition（Core） |
| Texture / Pipeline / RenderTarget / GPU Submission | Renderer |

## 設計上の不変条件

既存の構造が正しさの確認を難しくする場合は、責務と状態の所有関係から積極的に作り直す。[RD](remote-desktop.md) はサーバー・クライアント・通信プロトコルを全面刷新した。旧 RD との互換性は維持せず、Viewport 取得・Seat 入力・Shell は本体の共通機構を使う。

1. 各状態の所有者は一つに決める。論理状態は一つのイベントループで更新し、共有可変状態や全体の世代管理、通知の連鎖を持ち込まない。
2. 関連する変更をすべて確定してから、必要なときだけ DrawList を生成する。Scene 全体の永続スナップショットや描画待ちのフレームを蓄積しない。
3. クライアントのバッファ、GPU の処理、画面表示はそれぞれ利用終了を確認する。使用中のリソースは変更・破棄・再利用しない。
4. Wayland と Vulkan の契約を守る。実際の要件がないコピー、待機、中間表現、汎用機構を追加しない。

## ログインセッション

[greetd](https://man.archlinux.org/man/greetd.5.en) が認証とユーザー切り替えを管理する。[ログイン画面](guide/greeter.md)は専用 UID の Axial が起動し、UI が直接 greetd と通信する。[ログインセッション](../../src/runtime/greeter.rs)が UI と RD の子プロセスを直接所有する。通常のアプリの起動管理と設定の再読み込みはデスクトップでのみ行う。UI が異常終了した場合も、Runtime は提出済みの描画の完了を待ってから RD を回収し、KMS を解放する。greetd が利用者のセッションを別プロセスで起動する。World、Seat、接続、設定は引き継がない。

ログイン用 RD では Runtime が入力元の交代を管理する。最初の物理キー・ボタンを渡す前に配信を止め、操作した RD が切断されたらその UI を終了する。RD サーバーが閲覧を含む 1 配信の上限を管理し、Runtime は接続元の PID と対象 Viewport の世代を検証する。VT 休止時には RD を止め、キューに残った入力の権限も失効させる。

## 設定の再読み込み

`config.yaml` の保存と同じディレクトリ内へのファイル置換を inotify で検出する。SIGHUP でも同じファイルを読み直す。Runtime がイベントをまとめ、全 Seat のキーとボタンが離れた時点で設定を適用する。CLI と環境変数による起動時の上書きは維持する。

### アプリのショートカットとキー記録

専用 D-Bus の `xdg-desktop-portal` がアプリを識別する。Runtime は [GlobalShortcuts バックエンド](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.GlobalShortcuts.html) として、ポータルの現在の所有者からだけ要求を受け取る。許可画面は一件ずつ開く。`axial-config` が既存のキー割り当てと合わせて検証し、設定の反映後に登録結果を返す。

Runtime は許可された操作とアプリのセッション、現在の Seat 名から配送表を作る。RD・MCP の枠を貸し出すときと返却するときにも更新する。押下時に配送先を確定し、同じ操作を複数の Seat が押している間は最後の解放だけを通知する。

キー記録は `axial_settings_v1` を使い、設定画面のプロセスと直前の操作、キーボードフォーカスが一致した Seat で一組だけを記録する。バージョン 3 では、記録を開始した接続にだけ `started` で制限時間、`recording_key` で押下を通知する。設定画面はこれを表示に使い、`recorded` で確定した組み合わせだけを編集に使う。中止時は元の値を維持する。許可画面の行ごとの競合表示と設定読み込み時の検証は `axial-config` の同じ判定を使う。

### 設定画面からの試用

起動時に本体と同じディレクトリで確認した `axial-ui` にだけ、非公開の Wayland インターフェイス `axial_settings_v1` を提供する。編集対象がセッションの設定ファイルと一致するとき、起動時の画面取得の有効状態と、ファイルから同期設定を受け取る端子名を返す。

試用はセッションに一つとし、Wayland 側が接続と 15 秒の期限を管理する。確認できるのは開始した接続だけで、期限切れ、取り消し、切断、ロック、出力構成の変化で元に戻す。[画面配置](outputs.md#実画面の配置)は Wayland 側が保存する。描画の同期は設定画面が自動保存から分離し、書き換え不能にしたファイル記述子で渡す。Runtime は元の設定を保持し、稼働中の端子に一致する同期設定とアプリの設定、固定余裕を試す。確認を受理してから設定画面が `config.yaml` を検証・置換し、Runtime はファイルを読み直す。試用中の外部リロードも同じ経路を通り、読み込み失敗時は試用前の値に戻す。

<a id="reload-plan"></a>
### 部分反映

起動時と同じ上書きと検証を設定全体に行い、稼働中の値と比較する。準備に失敗した場合は以前の設定を維持する。適用した項目だけを次の比較の基準にする。

- [保存時に反映する項目](guide/settings.md#セッションの設定)を更新しても既存の Window とフォーカスを維持する。アニメーション設定の変更時は進行中の遷移を目標 Rect で完了する。
- `capture` は起動時に確定する。有効な場合は [RD](remote-desktop.md) の停止・待受 IP 変更時に Axial が起動したサーバーの接続を終了し、[MCP](axial-mcp.md) の無効化時に MCP の取得接続と Seat を解放する。ほかの利用者が残っている Viewport は維持する。
- 全 Seat の配列とリピート設定を WM のリピート処理と合わせて更新する。シェーダーは同じパスでも再コンパイルした結果を比較し、GPU の処理完了後に準備済みのパイプラインへ切り替える。
- ほかの項目は再起動時に反映する。例えば `theme` と `grid` の同時変更では `theme` が反映され、`grid` は再保存しても再起動待ちに残る。稼働中の値に戻すと待ちから外れる。
- 適用済みと再起動待ちの項目、変更なし、失敗理由をログと非同期のデスクトップ通知で伝える。`wmc.yaml` のラベル設定だけが不正な場合は以前のスタイルを維持して警告する。WMC の UI 設定はパネル起動時に読む。

## 対象範囲

コンポジタ本体は単一の描画 GPU、単一 Graphics Queue、同時に一つの GPU 提出を前提とする。複数の物理出力に対応し、画面ごとに転送経路を選ぶ。[複数カードでの同時出力](outputs.md#複数カードでの同時出力)は実験段階。Headless は 1 出力。いずれも Viewport 数は予備 Seat 数に依存しない。クライアントのバッファは SHM、Linux DMA-BUF、Single Pixel に対応する。

以下の制限はコンポジタ本体に適用する。別プロセスの [RD の映像処理](remote-desktop.md#rd-の映像経路) は独自の Vulkan デバイスと映像用 Queue を使う。

クライアントの DMA-BUF には [Explicit Sync](buffers.md#explicit-sync) をサポートする。未使用時は暗黙同期を維持する。

X11 アプリは [内蔵 XWM](xwayland.md) とシステムの Xwayland で扱う。直接統合は試験段階。

### 非対応・非導入事項

- 旧同期プロトコル `linux-explicit-synchronization-unstable-v1`
- Fractional Scaling Protocol
- FIFO / Commit Timing Protocol
- Direct Scanout / Hardware Overlay / Hardware Cursor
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
