# クライアントバッファと GPU 同期

[English](../en/buffers.md)

[設計の目次](architecture.md) · [Surface の状態確定](wayland.md#surface-の状態確定) · [描画](rendering.md) · [Scanout](outputs.md#double-buffering)

## バッファの取り込み

### Commit ごとの解放通知

[通常のビルド](../../packaging/patches/smithay-compositor.patch)では `wl_compositor` v7 を公開する。`wl_compositor.release` で作成済みの Surface や Region の寿命は変わらない。

`wl_surface.get_release` は次の Commit で最後に Attach したバッファに結び付く。Attach の前後どちらでも、同じ更新に複数回要求できる。前回のバッファを維持するだけの Commit や、最後の Attach が NULL の場合は `wl_surface.error.no_buffer` となる。

- SHM と単色バッファはコピーの終了時、DMA-BUF はその Commit の Texture を参照する Surface や描画処理がなくなった時点で、要求ごとに `wl_callback.done(0)` を一度送る。Explicit Sync の Release 同期点も同じ利用終了に合わせる。
- 同期した子 Surface で、確定済みの更新が適用前に差し替えられた場合も通知する。Commit 前に Surface を破棄した場合、その未確定の要求には通知しない。`wl_buffer` や Surface を破棄しても、利用中の画像の通知は利用終了まで待つ。
- `wl_buffer.release` は暗黙同期で共有するバッファ単位の通知。同じメモリを複数の Commit で使った場合、クライアントはすべての利用終了を確認してから上書きする。

### Linux DMA-BUF

Vulkan で Sampled Image として取り込める FourCC と DRM modifier の組だけを通知する。クライアントから受け取った寸法、Plane、Offset、Stride を検証し、FD を複製して取り込む。DMA-BUF の内容を CPU で転送しない。レンダリング完了を待つための同期と、外部所有権の移譲を区別する。

単一 Plane の AR24 と XR24 を扱う。Vulkan への取り込み成功後に `wl_buffer` の作成成功を通知し、同じ Buffer への再 Attach では Image を再利用する。暗黙同期では提出直前に [DMA-BUF の poll](https://docs.kernel.org/driver-api/dma-buf.html#implicit-fence-poll-support) で待ち時間を 0 にして調べる。読み取りは `POLLIN`、取得先への書き込みは `POLLOUT` を使う。必要なアクセスが既に可能なら待機を省く。未完了なら sync file を取り出し、一時的な Vulkan Semaphore として GPU で待つ。判定結果は次の提出へ持ち越さない。Queue Family の所有権は FOREIGN から取得し、Sample 後に FOREIGN へ返す。

確定済み Surface と実行中の Submission が Texture を共有する。最後の参照が消えるまで対応する Buffer の利用権を維持する。未確定の Attach、再 Attach、複数 Surface、クライアント切断でも早期 Release や二重 Release を起こさない。利用権は `wl_buffer` 単位で管理し、クライアントは Release まで同じメモリを別名でも上書きしない。

### Explicit Sync

[linux-drm-syncobj-v1](https://wayland.app/protocols/linux-drm-syncobj-v1) は選択した GPU の Render Node で Timeline の取り込み、通知登録、Signal と完了通知の受信を確認してから公開する。Commit 時に Acquire の完了を待ち時間 0 で確認する。完了済みなら待機を登録しない。未提出・未完了なら eventfd で Smithay のトランザクションを解除する。どちらも同期サブサーフェスの適用順序と Release の条件は共通。

- WL は明示同期を選んだ Surface の非 NULL の DMA-BUF Attach ごとに、Acquire と Release の同期点を Commit と一緒に確定する。未対応の Buffer や不正な同期点はプロトコルエラーとする。明示同期を使わない Surface は既存の暗黙同期を維持する。
- Acquire 完了までは該当する更新を読み取らず、他のクライアントの描画や入力を止めない。明示同期の画像に暗黙同期の待機を重ねない。Vulkan のメモリ依存と外部所有権の移譲は維持する。
- Release は Commit ごとに管理する。今後の参照がなく、全出力・画面取得を含む最後の GPU 利用が完了した時点で一度だけ通知する。読み取らずに破棄した更新は Acquire 前でも解放できる。クライアント画像の解放と KMS の Scanout Buffer の再利用は別に判定する。

### SHM

Runtime は Surface ごとの現在の Texture を保持する。Renderer は Texture の Image・Staging・Upload 状態を管理する。

```text
Client SHM
    → CPU Copy into Renderer-owned Staging
    → GPU Upload
    → Sampled Image
```

新しい SHM Buffer が確定した時点で Client Memory を Renderer 所有の Staging にコピーする。Runtime は WL の読み取り処理と Renderer の Staging Allocation を接続する。

- Smithay の SHM 読み取り機構を利用し、Format・Extent・Stride・Offset・メモリ範囲を検証する。
- ARGB8888 / XRGB8888 を初期対応 Format とする。
- SHM プールは複数画像を格納できる。コピー対象の有効画素を1画像 64 MiB、コピー待ち合計 128 MiB までとし、プール全体のサイズと区別する。
- 単色バッファ（`wp_single_pixel_buffer_manager_v1`）も、`wl_buffer.destroy` と接続終了のどちらでも管理表から外す。コピー中の画素はその処理が終わるまで保持する。
- 同じ GPU・寸法・形式の SHM 画像を単独で所有し、更新範囲が確定していれば、全面更新でも既存の Image を再利用する。GPU が使用中の画像や終了アニメーションなどが参照する画像は更新せず、新規 Image を全面初期化する。
- [未送信の Staging](../../crates/axial-renderer/src/resource.rs) の一つの転送矩形に今回の全変更が収まれば、変更画素だけを一度に読み、成功後に該当する行の該当部分を置き換える。途中で読み取りに失敗しても、前回確定した画素と世代は変わらない。
- 既存の転送矩形から全て離れていれば、空き容量と矩形数の上限内で末尾へ直接追記する。どちらにも該当しなければ、未送信分と今回の変更を合わせて別の Staging に詰め、成功時に交換する。
- 転送元はホストから書き込み可能でキャッシュの明示的な反映が要らないメモリを使う。GPU には転送矩形を格納順に一回のコピー命令で渡す。初回は全面転送し、合成履歴には今回の変更だけを記録する。
- 同じ `wl_buffer` の再 Attach も新たな Content として扱い、ID の一致だけでコピーを省略しない。
- 新たな Buffer の Attach を伴わない Commit は、既存のコピー済み Content を維持して確定した Surface State を反映する。
- NULL Buffer の Attach が確定した場合は Content を除去する。
- Client Memory を今後参照しないことを確認した時点で、WL が Buffer Release を処理する。未確定状態や複数 Surface での利用も考慮し、同じ Buffer の残存利用を無視しない。
- コピー済み Texture の寿命は `wl_buffer` の寿命から独立させる。

Texture は論理的に不変とし、更新時は参照を置き換える。
GPU Allocation は実際の利用完了後に再利用してよい。

GPU Upload は Texture が初めて描画される Submission に含める。独立した Upload Job Queue は持たない。描画前に置き換えられた未使用 Texture は破棄できる。

GPU が使用中の Texture と Staging は Submission が保持する。GPU 完了を確認した Staging と、送信前に置き換えた Staging のうち、Renderer は割り当てサイズが 4 MiB 以下のものを最大 1 本だけ予備として保持する。待機中の分も Renderer の総メモリ上限に含める。

次の Upload で容量が足りれば、そのバッファを Texture に引き渡す。足りなければ解放して必要なサイズを確保する。書き込み・転送・統計の対象は今回使う先頭の範囲だけとする。

## Resource Limits

Buffer Extent、Client ごとの Surface / Buffer / Protocol Resource 数、未処理 Frame Callback 数、Staging Memory、GPU Memory に有限の上限を設ける。

- 個々のサイズだけでなく、Current・Pending・InFlight を含む実際の総使用量を制限する。
- Renderer 自身の割り当ては合計 1 GiB までとする。クライアントや出力がすでに確保した DMA-BUF は別に集計し、Vulkan の各メモリヒープ容量の半分まで取り込む。どちらも Vulkan の単一割り当てサイズと総割り当て数の上限に従う。
- 計算時の整数 Overflow と割り当て失敗を処理する。
- 上限超過時は未処理要求を無制限に保持せず、該当する Protocol のエラー処理、または Client の切断を行う。
- 汎用 Backpressure / Admission Engine は導入しない。

## GPU Synchronization / Lifetime

Renderer は同時に一つだけ [Submission](../../crates/axial-renderer/src/lib.rs) を保持する。

- GPU が使用する Texture・Staging・Pipeline・Descriptor・Target 等を完了まで保持する。
- 論理状態の更新によって提出済みの描画入力が変化しないようにする。
- GPU Completion は Fence の状態によって確認する。
- 提出に成功したら専用スレッドがその Fence を待ち、結果を渡してから eventfd で EventLoop を起こす。未提出時は休止する。結果の回収とリソースの解放は描画側だけで行い、期限超過を完了と見なさない。
- GPU Completion を待つために EventLoop を停止しない。
- Command Buffer・Descriptor・一時メモリは GPU 完了後に再利用する。

Barrier は固定された経路ごとに明示する。

```text
Host Write → Upload / Transfer Write → Shader Read
External Target Acquire → Color Attachment
Color Attachment → External Target Release
```

Image Layout・必要なアクセス同期・外部 Queue Family Ownership を Vulkan と対象 Driver の契約に従って処理する。

InFlight 1 や Fence 完了を理由に Memory Dependency を省略しない。

GPU Completion と KMS による利用終了は独立した条件である。

汎用 AccessState Engine・複数 Queue・Timeline Scheduler・固定フレーム数によるリソース解放は導入しない。
