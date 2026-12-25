# クライアントバッファと GPU 同期

[English](../en/buffers.md)

[設計の目次](architecture.md) · [Surface の状態確定](wayland.md#surface-の状態確定) · [描画](rendering.md) · [Scanout](outputs.md#double-buffering)

## バッファの取り込み

### Linux DMA-BUF

Vulkan で Sampled Image として取り込める FourCC と DRM modifier の組だけを通知する。クライアントから受け取った寸法、Plane、Offset、Stride を検証し、FD を複製して取り込む。DMA-BUF の内容を CPU で転送しない。レンダリング完了を待つための同期と、外部所有権の移譲を区別する。

単一 Plane の AR24 と XR24 を扱う。Vulkan への取り込み成功後に `wl_buffer` の作成成功を通知し、同じ Buffer への再 Attach では Image を再利用する。描画時に DMA-BUF の書き込み完了を示す sync file を取り出し、一時的な Vulkan Semaphore として GPU で待つ。Queue Family の所有権は FOREIGN から取得し、Sample 後に FOREIGN へ返す。

確定済み Surface と実行中の Submission が Texture を共有する。最後の参照が消えるまで対応する Buffer の利用権を維持する。未確定の Attach、再 Attach、複数 Surface、クライアント切断でも早期 Release や二重 Release を起こさない。利用権は `wl_buffer` 単位で管理し、クライアントは Release まで同じメモリを別名でも上書きしない。

### Explicit Sync

[linux-drm-syncobj-v1](https://wayland.app/protocols/linux-drm-syncobj-v1) は選択した GPU の Render Node で Timeline の取り込み、通知登録、Signal と完了通知の受信を確認してから公開する。Acquire は eventfd で Smithay のトランザクションを解除し、同期サブサーフェスをまとめて適用する。

- WL は明示同期を選んだ Surface の非 NULL の DMA-BUF Attach ごとに、Acquire と Release の同期点を Commit と一緒に確定する。未対応の Buffer や不正な同期点はプロトコルエラーとする。明示同期を使わない Surface は既存の暗黙同期を維持する。
- Acquire 完了までは該当する更新を読み取らず、他のクライアントの描画や入力を止めない。明示同期の画像に暗黙同期の待機を重ねない。Vulkan のメモリ依存と外部所有権の移譲は維持する。
- Release は Commit ごとに管理する。今後の参照がなく、全出力・画面取得を含む最後の GPU 利用が完了した時点で一度だけ通知する。読み取らずに破棄した更新は Acquire 前でも解放できる。クライアント画像の解放と KMS の Scanout Buffer の再利用は別に判定する。

### SHM

Core は Surface ごとの現在の Texture を保持する。Renderer は Texture の Image・Staging・Upload 状態を管理する。

Frame・FrameStream・FramePolicy・Content Registry は導入しない。

```text
Client SHM
    → CPU Copy into Renderer-owned Staging
    → GPU Upload
    → Sampled Image
```

新しい SHM Buffer が確定した時点で Client Memory を Renderer 所有の Staging にコピーする。Core は WL の読み取り処理と Renderer の Staging Allocation を接続する。

- Smithay の SHM 読み取り機構を利用し、Format・Extent・Stride・Offset・メモリ範囲を検証する。
- ARGB8888 / XRGB8888 を初期対応 Format とする。
- SHM プールは複数画像を格納できる。コピー対象の有効画素を1画像 64 MiB、コピー待ち合計 128 MiB までとし、プール全体のサイズと区別する。
- 同じ寸法・形式の SHM 画像を単独で所有し、部分更新の範囲が確定していれば既存 Image を使う。GPU が使用中の画像や終了アニメーションなどが参照する画像は更新せず、新規 Image を全面初期化する。
- 未送信の Staging を単独で所有し、今回の変更が 1 矩形なら、既存の矩形と一致するときはその位置に上書きする。離れた矩形は空き容量と矩形数の上限内で末尾に追記する。それ以外は未送信分も含めて最新の SHM から詰め直す。初回の全面転送は省かず、合成履歴には今回の変更だけを記録する。[コピー量の比較](damage-benchmarks.md#avoided-work)
- 矩形を一度の SHM 読み取りで一つの Staging に順番に詰める。GPU には同じ順序のオフセットと範囲を一回のコピー命令で渡す。画像の全面初期化が必要な場合も、合成履歴には確定した変更範囲を使う。
- 同じ `wl_buffer` の再 Attach も新たな Content として扱い、ID の一致だけでコピーを省略しない。
- 新たな Buffer の Attach を伴わない Commit は、既存のコピー済み Content を維持して確定した Surface State を反映する。
- NULL Buffer の Attach が確定した場合は Content を除去する。
- Client Memory を今後参照しないことを確認した時点で、WL が Buffer Release を処理する。未確定状態や複数 Surface での利用も考慮し、同じ Buffer の残存利用を無視しない。
- コピー済み Texture の寿命は `wl_buffer` の寿命から独立させる。

Texture は論理的に不変とし、更新時は参照を置き換える。
GPU Allocation は実際の利用完了後に再利用してよい。

GPU Upload は Texture が初めて描画される Submission に含める。独立した Upload Job Queue は持たない。描画前に置き換えられた未使用 Texture は破棄できる。

GPU が使用中の Texture と Staging は Submission が保持する。GPU 完了を確認した Staging と、送信前に置き換えた Staging のうち、Renderer は割り当てサイズが 4 MiB 以下のものを最大 1 本だけ予備として保持する。待機中の分も Renderer の総メモリ上限に含める。

次の Upload で容量が足りれば、そのバッファを Texture に引き渡す。足りなければ解放して必要なサイズを確保する。書き込み・転送・統計の対象は今回使う先頭の範囲だけとする。非 Coherent メモリの Flush はその範囲を `nonCoherentAtomSize` の境界または割り当て末尾まで広げる。

## Resource Limits

Buffer Extent、Client ごとの Surface / Buffer / Protocol Resource 数、未処理 Frame Callback 数、Staging Memory、GPU Memory に有限の上限を設ける。

- 個々のサイズだけでなく、Current・Pending・InFlight を含む実際の総使用量を制限する。
- Renderer 自身の割り当ては合計 1 GiB までとする。クライアントや出力がすでに確保した DMA-BUF は別に集計し、Vulkan の各メモリヒープ容量の半分まで取り込む。どちらも Vulkan の単一割り当てサイズと総割り当て数の上限に従う。
- 計算時の整数 Overflow と割り当て失敗を処理する。
- 上限超過時は未処理要求を無制限に保持せず、該当する Protocol のエラー処理、または Client の切断を行う。
- 汎用 Backpressure / Admission Engine は導入しない。

## GPU Synchronization / Lifetime

Renderer は単一の InFlight Submission を保持する。

```rust
struct Submission {
    // Fence, CommandBuffer, Descriptor and execution resources
    resources: Vec<ResourceRef>,
}
```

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

非 Coherent Host Memory では必要な Flush を行う。Image Layout・必要なアクセス同期・外部 Queue Family Ownership を Vulkan と対象 Driver の契約に従って処理する。

InFlight 1 や Fence 完了を理由に Memory Dependency を省略しない。

GPU Completion と KMS による利用終了は独立した条件である。

汎用 AccessState Engine・複数 Queue・Timeline Scheduler・固定フレーム数によるリソース解放は導入しない。
