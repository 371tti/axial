# 合成・シェーダー・アニメーション

[English](../en/rendering.md)

[設計の目次](architecture.md) · [World と Rect](wm.md#world-と-rect) · [GPU 同期](buffers.md) · [描画スケジュール](frames.md) · [最適化の判断基準](rendering-optimization.md)

## Composition

Runtime は WM の Layout と WL の確定済み SurfaceTree を組み合わせ、Viewport 座標の DrawList を生成する。

[DrawItem](../../crates/axial-core/src/scene.rs) は矩形、UV、描画内容、不透明領域、クリップ、シェーダーとその引数、補間情報を持つ。画像は型引数で受け取る。

- SurfaceTree は Smithay の順序付き Traversal を利用する。
- Buffer Transform・Buffer Scale・Surface Offset・Subsurface Position を反映する。
- XDG Window Geometry と Surface のローカル座標を区別する。
- Popup の座標・描画順序・Grab は Protocol の規則に従う。
- UV によって回転・反転・切り出しを表現する。
- Shader による変形を含む Visual Bounds で Viewport Culling を行う。
- Visual Bounds を保証できない描画は Culling しない。
- 同じ Texture を複数の DrawItem から参照可能とする。
- DrawList は実行直前に生成し、未実行の DrawList を蓄積しない。

論理形状と視覚的な変形は区別する。Shader が変形する場合も、描画契約と Bounds を WM が定義する。

### Surface の効果

`wp_alpha_modifier_v1` は Surface ごとに commit で確定し、線形・事前乗算済みの RGB と Alpha に同じ倍率を掛ける。入力領域は変えない。同期 Subsurface は親の commit まで待つ。

`ext_background_effect_v1` は合成先の GPU 内コピーが可能な場合に公開する。指定した領域を Surface 内に切り詰め、カメラとアニメーションを反映する。対象 Surface の描画直前に背景を保存し、物理画素上で 5×5 の加重平均を取る。中間画像は要求時に確保し、同じ寸法なら再利用する。CPU への読み戻しや画面共有の権限は不要。

## Renderer

[Renderer::prepare](../../crates/axial-renderer/src/frame.rs) は取得元の Composition、描画先の ID、描画項目の列、カーソルの開始位置から Frame を作る。Runtime は同じ Frame の差分を画面取得と合成に使う。[Renderer::render](../../crates/axial-renderer/src/lib.rs) は Frame と描画時刻を受け取り、命令を記録または再利用して直ちに提出する。Renderer は Window・Surface・World を認識しない。

```text
Required Uploads
    → Graphics Pipeline
    → Ordered Draws
    → Hardware Blending
    → RenderTarget
```

- 単一 PhysicalDevice / LogicalDevice / Graphics Queue。
- GPU Submission は同時に 1 件まで。
- Vulkan Dynamic Rendering と Synchronization2 を使用する。
- 頂点は Vertex Shader 内で生成する。
- Rasterization・Clipping・Scissor・Blending は GPU の固定機能を使用する。
- 通常の Descriptor Set を使い、描画対象の DrawItem ごとに描画命令を発行する。
- 描画順序を変更する Batching は行わない。

<a id="command-reuse"></a>
### 描画命令の再利用

[Renderer](../../crates/axial-renderer/src/commands.rs) は、再描画が 1 矩形、描画が 8 件以内で、画像の転送も背景のぼかしも要らない場合に、[記録済みの命令](../../crates/axial-renderer/src/commands/replay.rs)を最大 8 件保持する。描画先の初期レイアウトが未定義のときは再利用しない。

描画先の画像・レイアウト・回転、再描画矩形、シェーダーの世代、時刻計測の有無に加え、描画順に入力画像・シェーダー・定数を照合する。画像の識別には弱参照を使い、同じハンドル値を持つ別の画像を区別する。記録ごとに Descriptor Set を持ち、クライアントのバッファは記録のために保持しない。命令を再利用する場合も、今回の画像の利用権と [DMA-BUF の待機](buffers.md#linux-dma-buf)は提出ごとに扱う。

[NVIDIA のプロプライエタリドライバー](../../crates/axial-renderer/src/device.rs)ではリセット時の CPU 負荷を抑えるため `SIMULTANEOUS_USE` を使う。他のドライバーでは一度だけ提出する命令に限り `ONE_TIME_SUBMIT` を付ける。いずれも前の提出の Fence 完了を確認してから再利用する。

### 部分合成

Surface のテクスチャは縮小時だけバイリニア補間し、等倍と拡大では最近傍の画素を使う。ミップマップの生成や追加の描画パスは不要。

WL は Commit まで `damage` と `damage_buffer` を座標系ごとに最大 64 件保持し、超過分も最後の矩形に含める。確定した UV で画像座標に変換する。標準の描画で形状と UV が同じ場合、前回からの各変更をフィルターの参照範囲まで広げて個別に投影する。変更範囲が不明な Attach や画像の履歴不足では項目全体を描き直す。

Viewport と個別 Window の取得元ごとに、Content と Cursor の描画順・形状・色・UV・透明度・画像世代を独立して記録する。Viewport の名前タブは Content、Seat の名前タグは Cursor に含める。個別 Window の取得には名前タグを含めない。Cursor は描画命令の末尾部分とし、必要な場合だけ Content に重ねて同じ画像へ直接描く。カーソルを除外した取得では Cursor の履歴を進めない。表示の切り替え時は以前の位置を消し、必要な位置に描く。

描画順の照合では、末尾の矩形が一致する範囲をそろえ、項目数の差だけ追加・削除する。同数なら先頭からも一致する範囲を除く。残りが連続する 2 区間の入れ替えなら、順序変更による差分は両区間の重なりに限られる。要素の少ない区間を囲む矩形と他方の各矩形との交差を追加する。入れ替えを確認できない場合や対象区間に Blur・補間中の項目を含む場合は位置ごとに比較する。対応が決まったら末尾も含めて色・UV・画像世代などを比較する。GPU には常に新しい描画順で渡す。[測定結果](damage-benchmarks.md#draw-order-gpu)

Surface と各層は直近 8 回の変更領域を保持する。履歴にクライアントの画像やバッファ参照を残さない。合成時の履歴が足りなければ全面更新する。

変更・追加・削除した項目の旧位置と新位置を論理出力の範囲に切り詰め、外側に丸める。合成は最大 32 矩形、画像の転送と取得先へのコピーは最大 16 矩形。合成では、重なる 2 矩形の外接矩形が元の面積の和より大きく、上限内で分割できる場合は重複部分だけを取り除く。これで L 字の更新が隠れた角を塗り直すのを抑える。転送・コピーと Blur の入力は重なりをまとめる。上限を超えるときは追加面積が最小の領域にまとめる。背景 Blur の出力に及ぶ変更を履歴に含め、再構築する入力範囲は描画時に広げる。

[遮蔽判定](../../crates/axial-core/src/damage/visibility.rs)では、同時に届いた変更をまとめて手前から調べる。位置が変わらない項目は、変化した画素のうち見える範囲だけを履歴に残す。描画命令は描画先ごとに必要な再描画矩形から選ぶ。移動時は旧位置と新位置を再描画する。隠れていた間も画像の世代を追い、再露出時には最新の内容を描く。

- 標準 Shader で不透明度が 1 のとき、単色と XRGB は全面、ARGB はアプリが `wl_surface.set_opaque_region` で指定した範囲だけを遮蔽元にする。バッファの再添付がなくても、領域の変更・解除は Surface のコミットに合わせて反映する。
- 遮蔽範囲は内側に丸め、角丸の四隅、補間中の端、縮小時に透過部分と混ざる境界を残す。先に描く Blur の入力に重なる要素は遮蔽元から外す。可視部分の分割が上限を超える場合は未処理の変更列を二分する。単独の変更や描画命令の選択で引き切れない部分は残す。
- Viewport と単独 Window の取得元ごとに、そのフレームの画面座標で計算する。手前の項目で全域が覆われたらそこで走査を終える。可視部分の一時的な分割は 64 個まで。
- 各描画先の画像と各取得元の履歴は独立させる。遮蔽によって [Frame Callback](frames.md) や消灯抑止の判定を変えない。

回転後の物理座標で、単一矩形は Render Area のクリアを使う。複数矩形は描画開始をまとめ、対象だけをクリアして矩形ごとに Scissor を切り替える。各矩形で背景から順に合成し、実際に読む画像だけ転送と同期を準備する。差分が空でも必要な同期・コピー・表示は維持する。

標準 Vertex Shader の補間は開始と目標を囲む範囲、時刻依存の Fragment Shader はその項目を毎回更新する。各 Blur が参照する背景に変更があれば、影響がある領域を背景から再構築する。重なる Blur にも変更を伝える。Blur 自体の移動は項目単位でまとめて扱う。初回、回転変更、VT 復帰、物理ロック中、カメラの移動・ズーム、独自 Vertex Shader、補間の制御点が範囲を超える場合は全面合成する。

[背景のぼかし](wmc.md#セッションの操作)は出力上の半径で指定する。4 px までは等倍で、隣り合う画素を線形補間でまとめて三角フィルターを適用する。大きい半径では合成済みの背景だけを縦横 1/4 または 1/2 ずつ縮小し、縮小後の半径が 4 画素以内になったら最大 25 点でぼかす。例えば 32 px は縦横 1/8、512 px は 1/128 になる。作業画像は最大 2 枚で、最後に線形補間で拡大して元の解像度で角丸を適用する。

縮小の格子は物理出力の原点に固定する。差分更新・遮蔽判定・背景コピーは同じ参照範囲を使い、縮小時の平均と拡大時の補間に必要な画素を含める。[4K の GPU 計測](damage-benchmarks.md#blur-resolution)

Upload・Draw・外部出力に必要な命令と Barrier を直接記録する。汎用 RenderGraph・Operation Graph・自動 Hazard Analysis は導入しない。

## Shader / Animation

WM は起動時に信頼された Shader を登録できる。Shader は Slang から SPIR-V にコンパイルする。

共通 Interface は固定する。

- 矩形座標・UV
- Texture / Sampler
- 固定形式の Element Parameters
- Viewport Parameters
- 相対描画時刻

Shader Interface と必要な Device Limits を検証する。
Vertex Shader は頂点生成・座標変換・視覚的変形、Fragment Shader は Sampling・色変換・装飾・視覚効果を担当する。

描画結果の書き込みは Color Attachment に限定する。任意の Storage Buffer / Image 書き込み、Compute Shader、動的 Interface 生成は導入しない。Shader は信頼された WM のコードであり、外部 Shader を隔離する仕組みは設けない。

[枠とグリッドの装飾](guide/settings.md#枠とグリッドのシェーダー)には標準 Vertex Shader と固定の Fragment 入口を使い、利用者の `decorate(Decoration d)` を組み込む。起動時のコンパイルや Interface 検証に失敗した場合は起動を中止する。再読み込みに失敗した場合は適用中の Shader を維持する。

### 装飾のアニメーション

Runtime は入力処理後に Viewport とキーボードフォーカス先の組を WM に渡す。WM は同一の組を選んだ Seat をまとめ、最後の Seat が離れたときに枠を非フォーカス色へ戻す。再操作時は直前の補間値から次の目標に向かう。

`progress` と `motionProgress` は設定時間に対する線形の経過率で、終了時と継続時間 0 の場合は 1 とする。WM は色の補間率 `amount` に設定のイージングを適用し、0〜1 に収める。標準とカスタムの両方で同じ Fragment Shader 入口がリニア RGB の乗算済みアルファで色を補間する。

Window 本体、Subsurface、背後の Blur、終了時の Snapshot と枠には同じ補間済み矩形と四隅の指定を渡す。Fragment Shader が出力回転前の画面座標で輪郭までの距離を求め、乗算済み RGBA 全体に被覆率を掛ける。矩形、半径、直角にする角の変更は差分に含める。装飾用のカスタム関数は Window 枠、等倍枠と他の Viewport 枠、グリッドに適用し、Window の内容の切り取りは標準処理に保つ。

標準枠は角の弧を含む四辺だけ、カスタム枠は内側を含む矩形を描画範囲とする。装飾の状態は描画項目に含め、画面に入る枠の遷移中だけ次の描画を要求する。終了後の時刻の進行だけでは差分を発生させない。

### Animation

[World 上の配置](wm.md#world-と-rect)を表示用に補間する。入力には[目標配置](wayland.md#入力位置の判定)を使う。

Window と Viewport の幾何変化には同じ矩形補間を使う。操作を受け付けた時点で目標 Rect を確定する。描画のために毎フレーム論理座標を書き換えない。アニメーションを無効にしても WM の操作結果は変わらない。

1. 初回は変更前の矩形を開始値にする。遷移中の再操作では、その時刻の補間結果を端数ごと次の開始値にする。新しい移動量は直前の**目標**に加える。例えば X が 0 から 100 へ移動中に 40 で再度 +100 を入力すると、表示は 40 から 200 へ進む。
2. 対象ごとに開始矩形と開始時刻を保持する。終了値には対象の Rect を使い、操作中のズームでは通常の Rect から表示用の目標範囲を算出する。補間用の端数は確定した整数 Rect に書き戻さない。
3. 同一フレームでは共通の時刻を使い、Shader で四辺を `mix(from, target, easing(t))` により補間する。進捗は終了時に 1 とし、継続時間がゼロなら直ちに目標を使う。補間中も矩形の幅・高さを正に保つ。
4. Window の補間結果を各 Viewport の補間済みの観測範囲へ投影する。カメラだけが動くとき、個々の Window に遷移を作らない。Window の遷移はそれを見る全 Viewport で共有し、操作 Seat の切り替えで打ち切らない。

[リサイズ](wm.md#configure)では、補間中の枠の左上に確定済みの XDG Window Geometry の左上を合わせる。内容は Viewport の倍率を維持する。軸ごとに、枠からはみ出す部分を切り取り、不足する部分には端の画素を延長する。回転や切り出しを反映し、元の画像範囲外は参照しない。延長部分に入力領域は追加しない。ポップアップは枠で切り取らない。

ACK だけでは表示を変えない。新しい寸法が commit されたら補間を続けたまま内容を差し替える。応答後の内容が目標より小さい軸には[余白](wm.md#window)を残す。

初回表示は中央を固定して 90% から等倍へ拡大し、不透明度を 0 から 1 にする。終了はその逆とし、閉じる要求を送った時点では開始しない。実際に Window が非表示化（unmap）または破棄されたとき、最後に描画した本体と子 Surface だけを元の重なり順で縮小して消す。入力・フォーカス・フレーム通知の対象からは直ちに外す。再表示・設定変更・遷移終了で表示用のテクスチャ参照を解放する。提出済みの GPU 処理は完了まで自身の参照を持つ。

開始時に描画需要を発行する。`layout` の `next_frame` は各 Viewport で視覚的な変化が続く間だけ有効にする。経路の途中で画面に入る対象も考慮する。終了状態の表示に失敗した場合は再描画する。取得要求のない外部バッファへ連続描画は行わない。

Animation Engine・TransitionTable・Keyframe Registry は導入しない。

## Color / Alpha

`theme: relative` では、[XDG Settings ポータル](guide/settings.md#shell-の配色に合わせる) の `org.freedesktop.appearance` を起動時と変更通知時に描画ループ外で取得する。WM は `color-scheme`、`contrast`、`accent-color` から配色を決め、背景色とアクセント色をリニア RGB に変換する。背景は全 Layer の下に描画する。枠とグリッドは既存の不透明度を乗算して Shader に渡す。クライアントの内容やロック画面の配色には適用しない。

初期色域は sRGB とし、合成表現は Linear RGB + Premultiplied Alpha とする。

| 入力 | Alpha 表現 | Linear Premultiplied への変換 |
|---|---|---|
| XRGB8888 | Opaque | `Decode(RGB)`、Alpha = 1 |
| ARGB8888 | Premultiplied Encoded | `Decode(RGB / Alpha) * Alpha` |

Client Content は sRGB と仮定する。Alpha が 0 の場合は RGB を 0 とし、Alpha 自体には TransferFunction を適用しない。

ARGB8888 は UNORM Texture から取得し、Shader で明示的に変換する。初期 Sampling は Nearest に限定する。

固定機能による Premultiplied Source-over Blending には次の設定を使う。

```text
ColorBlendOp   = ADD
SrcColorFactor = ONE
DstColorFactor = ONE_MINUS_SRC_ALPHA
AlphaBlendOp   = ADD
SrcAlphaFactor = ONE
DstAlphaFactor = ONE_MINUS_SRC_ALPHA
```

Shader の出力は Linear Premultiplied とする。背景を含む最終画像は不透明とし、sRGB に符号化して Scanout する。

対象 GPU で sRGB Attachment と Export / Scanout の互換性が得られる場合は直接描画する。得られない場合は Linear Attachment と最終 Encode Pass を使用する。

初期実装では [Phase 0](validation.md#phase-0--hardware-verification) で一方の経路に固定する。両方の汎用切り替え機構は導入しない。TransferFunction の二重適用を禁止する。

HDR・広色域・ICC Profile・汎用 Color Management は扱わない。
