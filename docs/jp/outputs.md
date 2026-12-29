# 物理出力・画面取得・Headless

[English](../en/outputs.md)

[設計の目次](architecture.md) · [Viewport と倍率](wm.md#viewport-と倍率) · [フレーム通知](frames.md) · [RD](remote-desktop.md)

## 物理出力

実画面の登録時に DRM コネクター名へ `-Viewport` を付け、Viewport と `wl_output` の共通名とする。例は `DP-5-Viewport`。検出順による連番は使わない。

### 描画 GPU と出力カード

KMS を開く前に Vulkan 1.3、Graphics Queue、Dynamic Rendering、Synchronization2、画像形式とデバイス上限を検査する。物理出力では DRM ノードと DMA-BUF 取り込みも必須とする。

#### 選択の優先順位

通常起動では `--gpu` が設定の `gpu` より優先される。指定時は DRM デバイス番号が一致する描画 GPU に限定し、使えなければ理由を示して終了する。出力カードは描画 GPU とは独立に選ぶ。`--probe` は設定ファイルを読まず、指定した出力カードだけを調べる。描画 GPU も固定する場合は `--gpu` を併用する。

指定した端子はすべて同時に使えることを要求する。自動選択では接続画面すべてを試し、全画面を使える候補がなければ、使用できる画面が最も多い組を採用する。使えなかった経路と理由は起動ログに残す。

描画 GPU の試行順は次のとおり。同じ画面数なら先に成功した候補を優先する。

1. 別カードに送る画面の幅 × 高さ × Hz の合計が小さい GPU。対象は自動選択時の全画面、または端子を指定した画面。全面更新時の画素数で見積もる。
2. 主画面の候補が直結している GPU。主画面の指定がなければ直結の端子から試す。
3. 起動時の表示 GPU（PCI の `boot_vga=1`）。
4. Vulkan のデバイス種別で単体 GPU → 内蔵 GPU → 仮想 GPU → その他 → CPU の順。
5. 描画 GPU の DRM デバイス番号の昇順。同番号なら Vulkan の列挙順。

VRAM 容量は表示のみに使う。Headless と `--list-gpus` は 3 以降の順で並ぶ。各端子で次の経路を試す。

| 優先順 | バッファの確保 | 描画と表示 |
|---|---|---|
| 1. 同一 GPU・直接描画 | 出力側 GBM、`SCANOUT \| RENDERING` | 共通の Modifier で表示バッファに描画 |
| 2. 別 GPU・直接描画 | 描画側 GBM、`RENDERING` | LINEAR に描画し、出力カードが DRM PRIME で取り込む |
| 3. 別 GPU・GPU コピー | 出力側 GBM、`SCANOUT` | 描画 GPU 内で合成し、出力側の LINEAR バッファへコピー |

別 GPU の経路は実験段階。出力側は Vulkan 不要。直接描画には PRIME 取り込み、コピーには出力側の GBM と描画側の転送先としての DMA-BUF 取り込みが必要。いずれも単一プレーンの LINEAR を明示できること。各組で 2 枚とも Vulkan への取り込み、DRM 登録とレイアウト照合、起動時の Atomic `TEST_ONLY` を確認する。失敗した候補は理由を記録し、次の候補を試す。

GPU コピーでは表示バッファごとに合成画像を 1 枚保持し、その画像に今回描き直した物理領域だけを同じ GPU 提出内で転送する。初回と履歴不足時は全面転送。通常表示は CPU へ読み戻さず、GPU 完了後に KMS へ提出する。新しい画面は同じ描画 GPU で経路を選び、モード変更時はその画面の経路でバッファを再確保する。[クライアントの画像を取り込む条件](buffers.md#linux-dma-buf)は別に検証する。

Renderer は RenderTarget の GPU Resource と GPU 利用状態を所有する。WL は DRM Framebuffer と KMS 利用状態を所有する。Runtime は Target ID の対応と利用順序を調停する。

### Capability

- `VK_EXT_physical_device_drm` により Vulkan と DRM Device を対応付ける。
- Rendering・External Memory Import・KMS Scanout の共通 Format / Modifier を検証する。
- Vulkan の External Image Format Capability と Plane Layout を取得する。
- DRM Framebuffer の Fourcc・Modifier・Plane・Pitch・Offset を正しく設定する。
- Modifier の内部構造を独自に解釈しない。
- FD の寿命と所有権移譲を RAII で管理する。

### 複数カードでの同時出力

- World、テクスチャ、描画用の Vulkan デバイスは共通。KMS の FD とイベント処理はカードごとに持ち、VT 復帰時は各カードの未完了の PageFlip を確認する。
- 端子はカードとコネクターの組で識別する。同名端子が複数カードにあれば、未接続の端子も数えて `card2-DP-1-Viewport` のように区別する。[起動時の指定方法](guide/settings.md#複数の物理出力)を参照。
- Format と Modifier は画面ごとに選ぶ。別カード宛ての LINEAR 制約は直結画面に影響しない。PageFlip はカードと CRTC が一致した画面の旧バッファだけを解放する。
- 複数カードの同時表示は実機未確認。DMA-BUF を共有できない場合の CPU 転送には対応しない。

## Multiple Outputs

[設定の `outputs`](guide/settings.md#複数の物理出力) は先頭を主画面とし、端子ごとに Hz と World 原点を指定できる。出力の起動引数を一つでも指定した場合は一覧全体を置き換える。

一覧が空で `--output`、`--secondary`、`--hz` をすべて省略すると、起動時に開いたすべての DRM カードから利用可能な画面を検出し、直結画面から順に右へ並べる。画面ごとに最大画素数、次に最大リフレッシュレートの順でモードを選択する。明示された端子と周波数を優先する。

- 各 DRM Connector は固有の Output ID、Mode、物理寸法、Transform、Refresh Rate、Scanout Buffer と PageFlip 状態を持つ。
- 各物理 Output は独立した Viewport を通して、同じ論理 Window 空間を参照する。異なる Output が同じ論理領域を表示してよい。重複は複製表示として扱い、Window と Texture の状態を複製しない。
- Output ごとに `wl_output` を公開する。Output の有効化・無効化・Mode 変更は対象 Output の所有資源だけを更新し、別 Output の Scanout を停止しない。
- Output の Refresh Rate はその Output の描画期限にだけ適用する。異なる周期の Output を単一の共通 FrameClock に揃えず、待機中の Output に描画を強制しない。
- 各物理 Seat は主画面から開始する。Seat ごとにポインタが上下左右の共有辺を越えると、その位置で接する画面へ入力先を移す。隣の画面がない部分では端に留める。Grab 中と Mod 操作中は画面を移らない。
- 複数 Output の GPU 描画と KMS 提出は Output ごとに独立した所有状態を持つ。共有 Queue は Submit を直列化するが、他 Output の PageFlip 完了を待って対象 Output の期限処理を止めない。

## 実画面の配置

[wlr-output-management-unstable-v1](https://wayland.app/protocols/wlr-output-management-unstable-v1) で Axial が管理する実画面の配置を取得・変更する。[設定画面](guide/settings.md#複数の物理出力)も同じプロトコルを使い、適用時は取得時のシリアルと画面構成を照合する。RD 専用の仮想画面や Headless は配置対象に含めない。RD から既存の実画面を共有しても、その画面の扱いは変わらない。

出力管理は v3 まで公開し、Head と Mode はクライアントが交渉したバージョンで作る。取り外し時は Mode、Head の順に `finished` を送り、v3 では各 `release` を受け付ける。

- 各実画面の左上位置と回転・スケール反映後の論理寸法で配置を表す。Wayland の右向き・下向き正の座標で負の位置も許可する。`wl_output`、`xdg-output`、ポインタの画面間移動は同じ配置を参照する。
- `set_position` が変更するのは実画面同士の位置関係だけとする。World 上の `Viewport.rect`、Window、Seat の割り当ては維持する。カメラのパンやズームも実画面の配置に影響しない。
- 位置変更と 0、90、180、270 度の回転を受け付ける。物理 Mode を維持し、回転後の論理寸法を Viewport、パネル、ポインタ、画面共有に反映する。解像度、周波数、倍率の変更、反転、出力の無効化には対応しない。`test` は配置を変更せずに検証し、`apply` は全画面分を一括で反映する。構成が古ければ `cancelled`、未対応の変更を含む場合は `failed` を返し、既存の配置を維持する。
- 通常の `apply` は出力名ごとの座標と回転を `$XDG_STATE_HOME/axial/outputs.json` に一括保存する。未接続の端子の記録は残し、初期化・追加時に出力名で復元する。保存に失敗したら `failed` を返し、配置を変更しない。`test` では保存しない。
- [設定画面からの試用](architecture.md#設定画面からの試用)を指定した構成だけは、`apply` で元の配置を保持して一時的に表示を切り替える。この間は他の配置変更を受け付けない。15 秒以内に確認した時点で保存し、未確認または保存失敗なら元の配置を復元する。

## Output Hotplug

- 自動選択時は起動時に開いた全カードの新規接続を検出し、保存位置のない画面を右端に追加する。GPU 自体の追加には再起動が必要。明示指定時は起動時に選んだ端子の抜き差しのみを扱う。
- 切断時は対象の物理表示を止め、`wl_output` の公開を解除し、そのパネルと物理画面の共有を閉じる。Viewport と ID は保持する。
- 再接続時は起動時の条件で Mode を再選択し、`wl_output` を新規公開する。同じ端子の設定済み位置を保持し、他の画面を検出順に並べ直さない。指定 Hz を満たせない出力は停止したままにする。画面共有は再選択を要する。
- 使用中のバッファは GPU と PageFlip の完了を確認するまで保持する。通知が欠落した場合も時間経過だけで再利用しない。

## Double Buffering

物理出力ごとに RenderTarget は 2 枚、未完了の PageFlip は 1 件までとする。

```text
Available → Rendering → Ready → Queued → ScanningOut
    ↑                                          │
    └────── Replaced by a completed flip ──────┘
```

この図はライフサイクルを表し、GPU と KMS の状態を重複して保持する統合 State Registry を設けない。

- 初回 Modeset は有効な描画済み Target を用いて行う。初回には旧 Front が存在しない場合がある。
- GPU と KMS の双方から利用されていない Target のみを描画先に選択する。
- GPU 完了と外部 Ownership Release を確認してから Atomic KMS Commit を行う。
- Commit 成功時は新 Target を Queued とし、旧 Front は引き続き ScanningOut として扱う。
- PageFlip 完了時に新 Target を Front とし、置き換えられた旧 Front を再利用可能とする。
- KMS Commit 失敗時は旧 Front を維持する。新 Target は未 Queued であることを確認した場合のみ再利用できる。
- KMS の利用状態が不明な場合は Target を再利用せず、安全な停止に移行する。
- 初期構成・Mode 設定には Atomic Test Commit を利用する。

初期実装では GPU 完了前の KMS 提出、追加 Scanout Buffer、Direct Scanout、Hardware Overlay、Hardware Cursor を導入しない。

## Capture と Headless

### Viewport 取得の内部インターフェイス

Runtime に実画面・仮想画面で共通の取得処理を設ける。公開側で取得許可を確認し、対象を Viewport ID に、転送先を検証済みのバッファに解決する。映像取得に Seat の割り当ては要求しない。入力権限、Viewport の生成・破棄、映像の符号化はこのインターフェイスの対象外とする。

- 1 回の要求に対象 Viewport、カーソルの有無、転送先を渡す。Runtime は通常の合成経路を使う。取得元と転送先の検証は WL、接続とスロット番号の管理は RD が担う。
- 転送先を読み出せる時点でフレーム情報とともに完了を非同期で通知する。失敗や対象消失も要求元に返す。取得待ちで通常描画や入力を止めず、切断時も GPU が使用中のバッファは完了まで保持する。

外部公開には既存の [ext-image-capture-source-v1](https://wayland.app/protocols/ext-image-capture-source-v1) と [ext-image-copy-capture-v1](https://wayland.app/protocols/ext-image-copy-capture-v1) を優先する。許可された `wl_output` から取得元を選び、クライアントが提示した `wl_buffer` へ転送する。DMA-BUF は書き込み可能な形式・modifier の組だけを通知する。同じ機能のために独自プロトコルを追加しない。

[カーソル単独の取得](wayland.md#カーソル単独の取得)では、別 Viewport のポインターも入力時の座標を投影する。画像は乗算済みアルファの ARGB8888 SHM に転送し、範囲外や非表示の間は転送を休止する。RD の映像には引き続きカーソルを含め、MCP の観察画像には含めない。

[取得経路の選択](../../crates/axial-wl/src/wayland/screencopy.rs)は、描画予定を決めるときと実際に要求を取り出すときで共通にする。実画面と同じカーソル付きの CPU 読み戻しは表示用の合成結果を共有できる。別画像が必要なときは、読み戻し枠が空いた SHM 要求と、この枠を使わない DMA-BUF 要求から、取得元ごとに処理できる最古の要求を選ぶ。カーソルの有無が異なる要求はまとめない。

`--screencopy` 有効時、通常のソケットに接続した `/usr/bin/grim` には `wlr-screencopy` v1 とロックされていない物理出力を公開する。結合時に重ならないよう各出力の論理位置を通知する。独立 Viewport と個別 Window は含めない。

単一 Viewport の取得専用接続では、スクリーンショット用に `wlr-screencopy` v1 も公開する。カーソルの有無を指定でき、指定矩形を Viewport 内に切り詰めて XRGB8888 SHM に転送する。取得元の世代を検証し、物理画面のロックや切断をまたいで古い要求を再利用しない。Portal には出力・Window ともに上記の ext 系プロトコルを公開する。

Window 単位の取得には `ext_foreign_toplevel_image_capture_source_manager_v1` を使う。取得を許可された Toplevel 自体を取得元とし、他の Window が重なってもその内容を混ぜない。許可された Portal にだけ公開する。Window Geometry 内の本体とサブサーフェスを合成し、サイズ変更時は取得先の寸法を再通知する。アンマップ時に取得を終了する。転送は Viewport 取得と共通にする。個別 Window は物理出力に紐づかないので[画面ロック](wayland.md#画面ロック)中も取得できる。

範囲撮影では指定した論理矩形を出力回転に合わせて変換し、GPU から該当部分だけを読み戻す。同じ取得元・カーソル条件で同時に処理する SHM 要求は読み戻しを共有し、取得先ごとに指定範囲と交差する部分だけを書き込む。

連続取得では各セッションが最後に `ready` を返した Content 世代と、要求時のみ Cursor 世代を記録する。そこからの変更を `damage` で知らせる。クライアントは取得先ごとに前回使用後の変更を `damage_buffer` で申告し、初回は全面を指定する。取得先だけの不足は変更通知に含めない。両方の差分を合成と同じ規則で重ならない矩形列にまとめ、SHM は読み戻し用バッファへ隙間なく、DMA-BUF は画像上の対応位置へ、1 回のコピー命令で転送する。基準がない場合と転送失敗後は全面を転送する。

### 現行の読み戻しと Headless

物理出力 ID と仮想 Viewport ID を区別する。物理出力の取得要求は対象の Mode で受け付ける。実画面と共有する画像は当該出力の PageFlip 完了時に返す。カーソル除外の取得専用画像は画面へ提出せず、GPU 完了時に返す。異なる出力の完了順序には依存しない。

`render` と `read_region` は同じ DrawList と描画コマンドを使う。要求時だけ色添付の書き込みから転送読み取りに同期し、KMS に所有権を返す前に最終画像を転送する。Fence 完了後に読み取れるデータは Frame ID と上から下に詰めた BGRA8 である。取得結果は合成画像であり、物理パネルの表示完了を表さない。ホストへのコピー失敗は取得要求に返す。Device Lost は引き続きセッションの致命的エラーとする。

Headless は KMS、VT、libinput を使わず、Explicit Sync には DRM Render Node を使う。通常と同じ Wayland サーバーと Vulkan に接続する。GPU 完了を表示完了に用い、主画面の連続更新を指定 Hz に制限する。外部取得用の画像は Viewport または個別 Window ごとに必要時に確保する。解像度が等しくても取得元をまたいで共有しない。サイズ変更・再公開時は画像を作り直し、不要な画像は GPU 完了後に解放する。追加画像で物理出力の Enter / Leave や KMS 所有権を変更しない。

Wayland の取得先は XRGB8888 の `wl_shm` と単一 plane の DMA-BUF に対応する。DMA-BUF は [取り込み](buffers.md#linux-dma-buf) と GPU 転送先の両方に対応する modifier を通知する。実画面・仮想画面ともに正立した取得用 Target から GPU 内でコピーする。出力先の先行読み書きを待ち、外部への所有権返却と GPU 完了後にだけ `ready` を返す。次の要求は画面に変化があるまで保留できる。

## Initialization / Error Handling

```text
Initialize → Active ⇄ Paused
Active / Paused → Shutdown
```

起動時に Session・GPU・Output・Mode・Format / Modifier を確定する。初期化不能な構成では原因を明示して終了する。

物理キーボードの Ctrl + Alt + F1〜F12 で VT 切り替えを予約する。実画面への新規提出を止め、描画中の処理と提出済み Page Flip の完了を待って 管理する全 CRTC の Scanout を 1 回のブロッキング Atomic Commit で解除してから、libseat に切り替えを要求する。Session Pause 中はローカル入力と物理画面への新規描画・Commit を停止する。物理 Seat の押下状態を解放し、他の Seat やウィンドウは維持する。復帰時に入力を再開する。未完了の Flip がなければ、管理する CRTC に現在接続されている端子と Plane をまとめて解除する。端子状態と Plane の割り当てを再取得して各画面を再設定・再描画する。Pause 中の経過時間で Page Flip をタイムアウトさせず、未完了の Scanout Buffer は実際の完了通知まで再利用しない。

一時的な KMS エラーは有限の再試行を許容する。継続不能な場合は安全に停止する。

Device Lost は致命的エラーとし、正常な GPU Completion として扱わない。
端子の切断は [Output Hotplug](#output-hotplug) に従う。DRM カード自体の取り外し・Session Revocation・継続不能な構成変更では新規描画と権限を失った KMS 操作を停止する。

終了時は Session の規則に従い、可能な範囲で Scanout を停止し、GPU・KMS・DRM Framebuffer の利用状態に応じてリソースを破棄する。

通常経路では `vkDeviceWaitIdle` を使用しない。正常終了時の GPU 完了待ちは許容する。Device Lost や権限喪失時に完了を無条件に仮定しない。

自動 Device Recovery・DeviceEpoch・復旧用画像バックアップは導入しない。
