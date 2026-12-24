# 検証項目と受け入れ条件

[English](../en/validation.md)

[設計の目次](architecture.md) · [検証手順](guide/testing.md#画面を切り替えない検証) · [タスク一覧](../../todo.md)

## 検証の段階

Phase は機能の依存関係に沿った検証区分。実機での合格状況を示すものではない。現在の作業順は [タスク一覧](../../todo.md#対応順) で管理する。

### Phase 0 — Hardware Verification

- Vulkan と DRM Device の対応付け。
- 必須 Feature と External Memory Capability の検証。
- RenderTarget の Export と DRM Framebuffer の作成。
- Atomic KMS による実機表示と Double Buffering。
- GPU と KMS の Ownership / Layout / Lifetime の検証。
- sRGB 出力経路の確定。

### Phase 1 — Renderer

- Texture Upload・矩形・UV・Draw Order。
- Linear Premultiplied Alpha Blending。
- 単一 Submission・Fence・Resource Lifetime。
- Wayland に依存しない Offscreen Rendering の検証。

### Phase 2 — Minimal Compositor

- Smithay・EventLoop・SHM Surface。
- XDG Shell・Popup・Subsurface。
- Input・Focus・Cursor。
- Buffer Release・Frame Callback。
- 物理 Output への表示と有限の Resource Limits。

### Phase 3 — Axial WM

- i64 Logical Space・Camera。
- 自由な Window Placement と Interaction。
- 固定 Interface の Custom Shader・Animation。

### Phase 4 — Desktop / Agent

- セッションの起動環境と外部シェル。パネルの配置、入力、予約領域を確認する。
- 実際の EGL / Vulkan クライアントで DMA-BUF の取り込み、表示、再利用を確認する。
- 同じ画面の描画と取得、同一または異なる Viewport に割り当てた複数 Seat での入力・画像・切断を確認する。

### Phase 5 — Multiple Physical Outputs の実機検証

- DRM Connector ごとの Output / Camera / Seat Input 対応。
- Output ごとの RenderTarget、Scanout、PageFlip、Refresh Rate。
- Output Hotplug、起動時の Mode 選択、Rotation。実行中の Mode 変更は未対応。
- 同一論理領域を表示する Output の重複と独立更新。

## 受け入れ条件

以下は合格の条件。変更に応じて[自動検証](guide/testing.md#自動検証)と [TTY での表示確認](guide/testing.md#tty-での表示確認)を選ぶ。実装が完了しても、[実機確認待ち](../../todo.md#実機確認待ち)の項目は実機で確認するまで合格としない。

### 表示とバッファ

- 対象 GPU / Output で Vulkan から Atomic KMS への表示が成立する。
- SHM Client の表示・移動・Resize ができる。
- 同期 Subsurface の関連状態が途中経過を表示せず反映される。
- Popup・Focus・Grab・Input Region・Cursor が整合する。
- Buffer Release 後の Client Memory 再利用が安全である。同一 Buffer の再 Attach・複数利用・Detach・破棄も確認する。
- GPU 実行中の Texture 置換・Window 破棄が安全である。
- 非表示 Surface の再表示と Frame Callback の進行が正常である。
- 提出後の Commit に対する Frame Callback を早期通知しない。
### 描画と操作

- Camera の遠方移動、拡大縮小、座標 Overflow を検証する。
- Alpha 0、半透明合成、描画順序、sRGB 出力が参照値と整合する。
- 静止画面で不要な GPU Submission を継続しない。
- 同じ Window を二つの Viewport から見て、Window の移動は両方に、カメラの移動は対象だけに反映される。最大化・全画面後も同じ規則を守る。
- [Swap の配置例](guide/controls.md#swap)で、右へ交換してから左へ戻すと各 Window が元の位置に戻る。A を B に重ねて右へ操作すると A だけが D の右へ移る。B と D の間に A が収まる隙間を作ると、そこで止まる。最後の図の角から左で B の上、下で B の右に移れる。A が等倍 Viewport に収まる限りカメラは動かない。
- 補間中の連続操作で表示が飛ばず、アニメーション有無で最終 Rect と入力判定が一致する。終了状態が表示される。
- 過剰な Client 供給や割り当て失敗時にも使用量が無制限に増加しない。
- KMS Commit 失敗時に ScanningOut / Queued Target を再利用しない。
- Vulkan Validation Layer で未解決のエラーがない。
- Custom Shader と Animation によって Axial 固有の表現が可能である。
- 上部パネルがある画面で、既定の起動サイズと WMC の `resize <target> 50vw 100vh` の寸法が一致する。タイトルバーの最大化と全画面が WMC の `resize <target> full` と同じ領域を使い、両方を解除すると元の矩形に戻る。シェルの重なり順とクリック対象が一致する。
- 手元・RD・MCP の Viewport を離し、各 Seat でショートカット・端末・シェルからアプリを起動する。トークンを渡さず起動元プロセスが終了する場合も試す。初期配置・最大化・フォーカスは起動側に適用され、他のカメラとフォーカスは変わらない。
- 別の Viewport を描画した直後に、親 Window からダイアログ・メニュー・サブメニューを開く。操作した Viewport を基準に配置・再配置されることを確認する。
- EGL / Vulkan クライアントの DMA-BUF を再利用しても同期や描画が破綻しない。
### 複数画面と外部接続

- 主画面の取得権限と追加 Seat の入力を分離し、切断時に押下を解放する。
- 複数 Viewport の同時要求で画像が混在せず、物理表示の進行も止まらない。
- 複数物理 Output が独立した Mode、Refresh Rate、PageFlip で動き、同じ論理領域の重複表示でも同期状態が混ざらない。
- 端子の追加・切断・再接続で他画面の表示と入力を維持し、切断前のバッファを早期再利用しない。
- 実画面の上下左右を入れ替えても、カメラ位置は変わらず、ポインタだけが新しい配置に従う。
- ロック中に出力が増えたりロッククライアントが終了したりしても、物理画面の表示・入力・配信を再開しない。独立 Viewport の既存・新規接続で Shell と同じ World の Window を操作でき、許可済みの個別 Window 配信も続く。
- リモート接続で連続映像と入力を確認し、切断後に予備 Seat を再利用できる。

Validation Layer の成功だけで外部同期や Protocol の正当性が保証されるわけではない。実機試験と失敗経路の試験も行う。
