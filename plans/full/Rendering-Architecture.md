# Axial Rendering Architecture

## 1. Objective

Axialの描画基盤を、頑強性・柔軟性・低遅延性・高い描画性能を
両立するアーキテクチャへ再設計する。

描画処理、表示処理、入力処理、リソース管理を独立させ、
必要な依存関係のみを明示的に同期する。

設計においては以下を重視する。

- 正確なリソース所有権と寿命管理
- CPU、GPU、Display Controllerの非同期動作
- 入力から表示までの低遅延性
- 最新のScene Stateの優先
- 不必要な描画、コピー、待機、割り当ての排除
- ハードウェア機能の直接的な利用
- マルチモニターおよびマルチGPUへの対応
- 障害の局所化と復旧可能性
- GPUベンダーへの依存の最小化
- 実装複雑性に対する費用対効果

同期機構そのものを排除することは目的としない。

同期の対象、範囲、方向、タイミングを明確化し、
必要のない処理を停止させないことを目的とする。

---

## 2. Architectural Principles

### 2.1 Ownership First

リソースの安全性をSemaphoreやFenceの個別操作だけに依存させない。

各リソースについて、以下を明示的に管理する。

- 現在の所有者
- 使用中の処理
- 使用を終了する条件
- 再利用可能となる条件
- 破棄可能となる条件

CPU、GPU、Presentation Engine、Wayland Clientによる使用を区別する。

同期機構は、リソースの所有権を安全に移行するために使用する。

### 2.2 Asynchronous by Default

各処理は、依存関係が解決されている場合に実行する。

依存関係が解決されていない場合、処理の開始を延期する。
そのために主要なEvent Loopを停止させてはならない。

非同期化のために無制限なThread、Task、Channelを生成しない。

### 2.3 Latest State Wins

コンポジタの目的は、生成されたすべてのフレームを表示することではなく、
最新の論理状態を適切なタイミングで表示することである。

未処理のScene更新は可能な限り統合する。

古いフレームの処理によって最新の入力が遅延することを避ける。

ただし、Wayland Protocol上の状態遷移、Buffer Release、
Frame Callbackなどの意味を失ってはならない。

### 2.4 Bounded Pipeline

GPU Submission、描画バッファ、未表示フレームなどの数に上限を設ける。

処理能力を超える要求が発生した場合は、
キューを拡大するのではなくBackpressureによって制御する。

### 2.5 Hardware First

利用可能な場合は、GPUおよびDisplay Controllerの機能を直接使用する。

- DMA-BUF
- Hardware Cursor
- Direct Scanout
- Hardware Plane
- Variable Refresh Rate
- GPU Timeline Synchronization

ハードウェアによって処理できる操作を、
常にSoftware Compositionによって再実装する必要はない。

### 2.6 Minimal Abstraction

抽象化は実際に存在する責務の境界に対してのみ導入する。

以下を原則とする。

- 単純な状態管理のために独立したManagerを増やさない
- 論理的なコンポーネントとThreadを一対一に対応させない
- 非同期処理のために必ずしもAsync Runtimeを導入しない
- 実際の依存関係以上の抽象化を行わない
- 定常的な描画経路を可能な限り静的かつ単純に保つ

---

## 3. Overall Architecture

Axialの描画基盤を4つの主要な責務に分離する。

```text
Axial
├── Core
│   ├── Event Loop
│   ├── Wayland Protocol
│   ├── Input
│   ├── Window Management
│   ├── Viewport Management
│   └── Scene
│
├── Scheduler
│   ├── Output State
│   ├── Frame Scheduling
│   ├── Damage Tracking
│   └── Backpressure
│
├── Renderer
│   ├── Vulkan Device
│   ├── GPU Submission
│   ├── Resource Lifetime
│   ├── Buffer Allocation
│   └── Composition Pipeline
│
└── Presentation
    ├── Display Configuration
    ├── Scanout Buffer Ownership
    ├── Presentation Feedback
    └── DRM Atomic KMS
```

```mermaid
flowchart TD
    A[Wayland Clients] --> C[Scene]
    B[Input / Window Management] --> C

    C --> D[Frame Scheduler]
    D --> E[Vulkan Renderer]
    E --> F[Presentation Backend]
    F --> G[Display Controller]
    G --> H[Display]

    E -->|GPU Completion| D
    F -->|Presentation Feedback| D
    F -->|Buffer Release| E
```

Coreは論理状態を管理する。

Schedulerは、いつ、どのOutputを描画するかを決定する。

Rendererは、SceneをGPU上で描画する。

Presentationは、描画結果をディスプレイに表示する。

RendererはディスプレイのRefresh RateやVBlankを直接管理せず、
PresentationはSceneの描画方法を管理しない。

---

## 4. Execution Model

### 4.1 CPU, GPU and Display

CPU、GPU、Display Controllerを独立した処理系として扱う。

```text
CPU:
    Update Scene ─ Prepare Frame ─ Submit ─ Update Scene ...

GPU:
                       Render A ─ Render B ...

Display:
    Scanout Previous ──────── Scanout A ──────── Scanout B
```

CPUはGPU処理の完了を待たずに入力処理やScene更新を継続する。

GPUは、利用可能な描画リソースを使用して処理を実行する。

Display Controllerは、現在のScanout Bufferを使用して表示を継続する。

### 4.2 Event Loop

主要なEvent LoopはFDベースのイベント処理によって構成する。

対象となるイベントは以下の通り。

- Wayland Protocol Event
- Input Event
- DRM Event
- GPU Completion Notification
- Timer Event
- Session Event
- Output Hotplug Event

LinuxのepollまたはSmithayのcalloopなどを利用する。

主要なEvent LoopではGPUやPresentationの完了を待機しない。

### 4.3 Thread Model

初期実装では以下を基本とする。

```text
Main Thread
    Wayland Protocol
    Input
    Window Management
    Scene
    Frame Scheduling

GPU Worker
    Command Recording
    GPU Submission
    GPU Resource Management

GPU Completion Worker (one per Physical Device)
    GPU Completion Waiting
    Event Notification
```

Atomic KMSのイベント処理はMain Event Loopに統合する。

ただし、ブロッキングする可能性のあるModesetや
Driver Callについては必要に応じて分離する。

GPU WorkerはPhysical Device単位で管理する。

Vulkan QueueへのHostアクセスは単一の所有者によって直列化する。

Command Recordingの並列化や追加Threadの導入は、
実測によって必要性が確認された場合のみ行う。

GPU完了通知には、Physical Deviceごとに1つのGPU Completion Workerを使用する。

標準経路は以下とする。

```text
Timeline Semaphore
    → GPU Completion Worker
    → Completion Queue
    → eventfd
    → Main Event Loop
```

Workerは`vkWaitSemaphores`で待機し、初期Timeoutを5msとする。
完了時はTimeoutを待たずに通知し、複数の完了通知は可能な限り統合する。
未完了Submissionが存在しない場合はWorkerを休止する。
Idle PollingおよびBusy Waitingは行わない。

eventfdはWakeup専用とし、完了情報そのものはCompletion Queueで管理する。
DRM Syncobjによる直接的なFD通知は将来の最適化とする。

Driver Call自体の停止はTimeoutでは防止できない。
Worker停止時に無期限のjoinやDeviceの強制破棄を行わず、
安全に復旧できない場合は外部WatchdogによるProcess再起動へ移行する。

---

## 5. GPU Device Architecture

### 5.1 Device Sharing

OutputごとにVulkan Logical Deviceを生成する構成を廃止する。

原則としてPhysical Deviceごとに1つのLogical Deviceを生成する。

```text
Physical Device
└── Logical Device
    ├── Queue
    ├── Timeline
    ├── Pipelines
    ├── Descriptor Resources
    ├── Memory Allocations
    ├── Imported Client Images
    ├── Output A
    └── Output B
```

同一GPU上では、可能な限り以下を共有する。

- Pipeline
- Pipeline Cache
- Descriptor Resources
- Client Image
- Texture Cache
- Memory Allocator
- GPU Submission Infrastructure

Output固有の以下の状態は独立させる。

- Resolution
- Refresh Rate
- Transform
- Scanout Buffer Pool
- Damage History
- Frame Deadline
- Presentation State

### 5.2 Queue Strategy

DRM Atomic KMSではGraphicsおよびComputeに対応する単一Render Queueを使用する。
Vulkan WSIを使用しないため、Queue FamilyにSurface Presentation Supportを要求しない。

移行期間中のVulkan Direct Displayでは、以下の優先順位でQueueを選択する。

1. 全Surfaceの描画とPresentに対応する共通Queue
2. 共通Render Queueと共通Present Queue
3. 共通Render Queueと複数のOutput別Present Queue

異なるQueue Family間でSwapchain Imageを共有する場合は、
初期実装ではConcurrent Sharingを優先する。
QueueへのHostアクセスは単一の所有者によって直列化し、
Timeline SemaphoreはQueue単位で管理する。

HotplugでLogical Device生成時に確保していないQueue Familyが必要になった場合は、
該当Outputを一時的に無効化し、必要に応じてLogical Deviceを再生成する。

複数Queueの利用による並列化は、常に高速化をもたらすわけではない。

追加Queueによって以下が発生する可能性がある。

- Queue間の同期
- Queue Family Ownership Transfer
- GPU内部のリソース競合
- Submission管理の複雑化
- スケジューリング遅延

専用Compute QueueやTransfer Queueは、性能上の利点が実測で確認された場合のみ導入する。

---

## 6. Synchronization Model

### 6.1 Synchronization Domains

同期を以下の独立した領域に分ける。

| Domain | Mechanism |
|---|---|
| CPU / CPU | Ownership, Channel, Atomic |
| CPU / GPU | Timeline Semaphore |
| GPU / GPU | Synchronization2, Timeline Semaphore |
| Client / Compositor | DRM Syncobj, Sync File |
| GPU / Display | Explicit Fence |
| Presentation Completion | DRM Page Flip Event, Out Fence |

異なる同期領域の完了条件を混同してはならない。

特に以下は異なる事象である。

1. GPUが描画を完了した。
2. ディスプレイが新しいバッファに切り替わった。
3. 古いバッファが再利用可能になった。
4. クライアントのバッファが再利用可能になった。

### 6.2 GPU Timeline

GPU内部の処理完了管理にはTimeline Semaphoreを使用する。

各Submissionに単調増加するIDを割り当てる。

```rust
struct SubmissionId(u64);

struct GpuTimeline {
    semaphore: vk::Semaphore,
    submitted: SubmissionId,
    completed: SubmissionId,
}
```

```text
Submit A → Signal 101
Submit B → Signal 102
Submit C → Signal 103
```

GPU Timelineの値が102の場合、
適切に順序付けられたSubmission 102以前の完了が確認できる。

各リソースには最後に参照されたSubmission IDを保持する。

```rust
struct ResourceUsage {
    last_submission: SubmissionId,
}
```

```text
gpu_reusable =
    completed_submission >= last_submission
```

これによりGPU内部の以下の処理を統合する。

- Command Bufferの再利用
- Frame Slotの再利用
- Upload Bufferの再利用
- Descriptor Resourceの寿命管理
- ImageおよびBufferの遅延破棄

ただし、Timelineによる完了管理は、
対応するリソースアクセスがSignalの同期範囲に含まれていることを
前提とする。

単一QueueでSubmissionを順序付ける場合は、
単一Timelineによる管理を基本とする。

複数Queueの場合は、Queueごとの完了値または
明示的な依存関係によって管理する。

### 6.3 Synchronization2

GPU内部の実行依存関係およびメモリ依存関係には
Vulkan Synchronization2を使用する。

- vkQueueSubmit2
- vkCmdPipelineBarrier2
- VkDependencyInfo
- VkMemoryBarrier2
- VkBufferMemoryBarrier2
- VkImageMemoryBarrier2

同期範囲は実際にアクセスするPipeline StageとAccess Typeに限定する。

例えばCompute Shaderが生成したBufferをTransferによって使用する場合は、
以下の依存関係を設定する。

```text
COMPUTE_SHADER / SHADER_STORAGE_WRITE
                  ↓
TRANSFER / TRANSFER_READ
```

Timeline Semaphoreを使用しても、必要なMemory Barrier、
Image Layout Transition、Queue Family Ownership Transferが
不要になるわけではない。

### 6.4 External Synchronization

外部システムとの同期には以下を使用する。

- DRM Syncobj
- Sync File FD
- Binary Semaphore

内部表現を特定の外部同期形式に依存させず、
必要な境界において適切な形式へ変換する。

```text
Wayland Client
    ↓ Acquire Sync
Vulkan Renderer
    ↓ Render Completion Sync
DRM Atomic KMS
    ↓ Presentation Completion
Buffer Release
```

対応環境では以下のVulkan拡張を使用する。

- VK_EXT_external_semaphore_drm_syncobj
- VK_KHR_external_semaphore_fd
- VK_KHR_external_fence_fd

VK_EXT_external_semaphore_drm_syncobjが利用可能な場合、
Vulkan Timeline SemaphoreとDRM Syncobjの直接的な相互運用を行う。

利用できない場合は、対応するBinary SemaphoreとSync File FDによって
同期を橋渡しする。

Sync File FDは単一の完了条件を表現する。

Timeline SemaphoreをそのままSync File FDとして
エクスポートできることを前提としない。

### 6.5 Synchronization Constraints

以下を定常描画経路では使用しない。

- vkDeviceWaitIdle
- vkQueueWaitIdle
- 無期限のvkWaitForFences
- 無期限のvkAcquireNextImageKHR
- 無期限のPresentation待機

これらは初期化、限定的な診断、正常終了など、
必要性が明確な場合にのみ使用する。

待機時間に上限を設けることと、
Driver Callそのものが必ず有限時間で終了することは別である。

---

## 7. Resource Ownership and Lifetime

### 7.1 Resource Categories

寿命管理の異なるリソースを区別する。

| Category | Lifetime Condition |
|---|---|
| Command Buffer | GPU処理完了 |
| Upload Buffer | GPUによる参照終了 |
| Descriptor Resource | GPUによる参照終了 |
| Intermediate Image | GPUによる参照終了 |
| Scanout Image | GPU処理およびDisplay使用終了 |
| Client Image | GPUおよび外部使用終了 |
| Pipeline | 参照するGPU処理の完了 |

すべてのリソースを単一のFenceやTimelineだけで
管理しようとしてはならない。

### 7.2 Ownership Representation

リソースの使用状態を構造的に管理する。

概念的には以下の情報を保持する。

```rust
struct ResourceLifetime {
    last_gpu_use: Option<SubmissionId>,
    external_users: u32,
}
```

再利用または破棄の条件は以下とする。

```text
reusable =
    gpu_usage_completed
    && external_usage_completed
    && no_pending_cpu_reference
```

実際の実装では単純な参照カウントだけに依存せず、
外部所有者の識別と完了条件を追跡できる構造とする。

### 7.3 Deferred Destruction

CPU側から不要になったリソースは即座に破棄せず、
使用終了までRetirement Queueに保持する。

```text
Logical Release
       ↓
Retirement Queue
       ↓
All Usage Completed
       ↓
Destroy
```

通常のGPUリソースはTimelineによって回収する。

外部使用を伴うリソースは、
GPU Timelineと外部所有権の両方によって回収する。

リソース破棄のためにGPU全体を停止させない。

### 7.4 Rust Ownership

可能な限りRustの型システムによって
不正なリソース操作を制限する。

例えば以下の状態を区別する。

```rust
struct AvailableBuffer { /* ... */ }
struct RenderingBuffer { /* ... */ }
struct PendingScanout { /* ... */ }
struct ActiveScanout { /* ... */ }
```

所有権の移行は、対応する条件を検証した操作によって行う。

ただし、すべての状態を複雑なGeneric Typestateとして
表現する必要はない。

実装上の費用対効果を考慮し、
Enum、RAII、所有権Tokenなどを適切に組み合わせる。

---

## 8. Frame and Buffer Architecture

### 8.1 Frame Slot

CPUおよびGPUの一時的な描画リソースをFrame Slot単位で管理する。

```rust
struct FrameSlot {
    command_buffer: vk::CommandBuffer,
    descriptor_resources: DescriptorResources,
    upload_region: UploadRegion,
    last_submission: Option<SubmissionId>,
}
```

Frame Slotは対応するGPU処理が完了した時点で再利用できる。

Frame SlotとScanout Bufferは独立したリソースである。

Frame Slotが再利用可能になっても、
対応するScanout Bufferが再利用可能とは限らない。

### 8.2 Scanout Buffer Pool

OutputごとにScanout Buffer Poolを保持する。

```text
Output
├── Frame Scheduler
├── Frame Slots (2)
└── Scanout Buffers
    ├── Buffer A
    ├── Buffer B
    └── Buffer C
```

初期設定は以下とする。

| Parameter | Default |
|---|---:|
| Scanout Buffer Count | 3 |
| Frame Slots per Output | 2 |
| GPU Frames in Flight per Output | 1 |
| Maximum GPU Frames in Flight per Output | 2 |
| GPU Frames in Flight per Device | 2 |
| Pending Presentation per CRTC | 1 |
| Maximum Ready Frame per Output | 1 |

Triple Bufferingを採用しても、
3フレームを常に先行生成するわけではない。

Scanout Buffer数、Frame Slot数、先行描画数は独立して管理する。

GPU Frames in Flightは低遅延性を重視して通常1とする。

描画スループットが不足する場合のみ、
Outputあたり最大2フレームまで許容する。
Device全体の上限も2フレームとする。

Buffer Poolは固定サイズとし、通常描画中の動的拡張は行わない。

以下の状態は独立して管理する。

- GPU Frames in Flight: GPU処理が未完了のFrame
- Pending Presentation: KMSへ提出済みでCommit完了待ちのFrame
- Active Scanout: Displayが現在使用中のBuffer
- Ready Frame: GPU描画完了済みで未提出のFrame

Active ScanoutはPending Presentationに含めない。
Pending Presentationを1件に制限しても、GPU Frames in Flightを2件にすることは許容する。
例えば、Buffer AがActive、Buffer BがGPU RenderingかつPending、
Buffer CがGPU Renderingという状態を許容する。

### 8.3 Scanout Ownership

Atomic KMS Backendでは、
各Scanout Bufferの使用状態を明示的に追跡する。

```text
Available
    ↓
Rendering
    ↓
Pending Scanout
    ↓
Active Scanout
    ↓
Released
    ↓
Available
```

Rendering中のバッファを、
GPU描画完了Fence付きでPending Scanoutへ移行することを許容する。

これによりCPUがGPU完了を待たずにAtomic Commitを提出できる。

したがって、GPUによる使用状態とDisplayによる使用状態は
完全に排他的な状態ではない。

実装では必要に応じて以下を独立して保持する。

```rust
struct ScanoutUsage {
    gpu_submission: Option<SubmissionId>,
    display_state: DisplayState,
}

enum DisplayState {
    Free,
    Pending { commit_id: u64 },
    Active,
}
```

バッファの再利用条件は以下とする。

```text
CPU側の参照が存在しない
AND
GPUによる使用が終了している
AND
Pending Scanoutではない
AND
Active Scanoutではない
AND
その他の外部参照が存在しない
```

新しいBuffer BのPage Flip完了時、
置き換えられたBuffer AはDisplayによる使用を終了する。

```text
Before Page Flip:
    A = Active
    B = Pending

After Page Flip:
    A = Released
    B = Active
```

Buffer BはPage Flip完了後もScanoutに使用され続けるため、
その時点で再利用してはならない。

複数のCRTCやPlaneで同一Bufferを使用する場合は、
すべての使用が終了してから解放する。

### 8.4 Backpressure

利用可能なFrame SlotまたはScanout Bufferが存在しない場合は、
新規描画を延期する。

以下の処理は継続する。

- Input
- Wayland Protocol
- Window Management
- Scene更新
- Damage蓄積

未提出の古い描画要求は最新のScene Stateへ統合する。

提出済みのGPU処理やAtomic Commitは、
明示的に終了が保証されるまで保持する。

GPU処理が完了していないフレームを、
破棄されたという理由だけで再利用してはならない。

---

## 9. Scene Architecture

### 9.1 Logical Scene

Sceneの論理状態とGPUリソースを分離する。

```text
Logical Scene
├── Surface
├── Window
├── Position
├── Size
├── Z-Order
├── Viewport
├── Transform
└── Visual Properties
```

GPU Deviceの再生成によってWindow配置やViewportの状態が
失われない構造とする。

### 9.2 Scene Snapshot

描画時には一貫したScene Snapshotを参照する。

```rust
struct SceneSnapshot {
    generation: u64,
    output: OutputId,
    viewport: Viewport,
    surfaces: SurfaceReferences,
    damage: DamageRegion,
}
```

Snapshotは描画に必要な状態およびリソース参照のみを保持する。

巨大なScene全体を毎フレーム複製しない。

以下の方法を必要に応じて組み合わせる。

- Immutable Shared State
- Generation ID
- Reference Counting
- Copy-on-Write
- Compact Rendering Metadata

GPU処理中もCoreは新しい論理状態へ更新できる。

### 9.3 Scene Generation

描画に影響するScene更新ごとにGenerationを進める。

```text
Scene 100
Scene 101
Scene 102
Scene 103
```

Schedulerは描画開始時点における最新の描画可能なGenerationを選択する。

Scene Generation、GPU Submission ID、Presentation IDは、
それぞれ独立した識別子として管理する。

---

## 10. Frame Scheduling

### 10.1 Event-Driven Rendering

固定周期で無条件に描画を繰り返す方式を廃止する。

描画は以下のイベントによって要求される。

- Surface Content Update
- Window Movement
- Window Resize
- Viewport Movement
- Viewport Scaling
- Animation
- Cursor Update
- Output Configuration Change

変化のないOutputでは、原則として新規GPU描画および
Framebufferの再提出を行わない。

ただし、Wayland Frame CallbackやPresentation Feedbackは
プロトコルの要求に従って適切に処理する。

### 10.2 Output Scheduler

各Outputは独立したScheduling Stateを保持する。

```rust
struct OutputSchedule {
    dirty: bool,
    scene_generation: u64,
    displayed_generation: u64,
    pending_commit: Option<CommitId>,
    next_deadline: Option<Instant>,
}
```

概念的な処理は以下とする。

```text
Scene Changed
      ↓
Mark Output Dirty
      ↓
Determine Render Deadline
      ↓
Check Resource Availability
      ↓
Build Latest Render Snapshot
      ↓
Submit GPU Work
      ↓
Present
      ↓
Process Presentation Feedback
```

描画中に新たなScene更新が発生した場合は、
描画要求を消去せず、次回描画の対象として保持する。

### 10.3 Deadline-Based Rendering

次回表示時刻に合わせて描画開始時刻を決定する。

$$
t_{\mathrm{start}}
=
t_{\mathrm{present}}
-
t_{\mathrm{prepare}}
-
t_{\mathrm{queue}}
-
t_{\mathrm{gpu}}
-
t_{\mathrm{commit}}
-
t_{\mathrm{margin}}
$$

- t_present: 予測表示時刻
- t_prepare: CPUによる描画準備時間
- t_queue: GPU Queue上での待機時間
- t_gpu: GPU描画時間
- t_commit: Presentation提出に必要な時間
- t_margin: 処理時間の変動に対する余裕

描画時間の推定には以下を利用する。

- GPU Timestamp Query
- CPU Timing
- DRM Page Flip Timestamp
- Exponential Moving Average
- Recent Processing Time Distribution

単純な平均値だけではなく、
描画時間の変動やDeadline Missも考慮する。

初期実装では固定のSafety Marginを使用し、
計測結果に基づいて適応的な調整を導入する。

### 10.4 Frame Policy

Schedulerは以下の条件を優先する。

1. 新しい入力を可能な限り反映する。
2. 次回表示時刻に間に合わせる。
3. 未表示フレームを過剰に蓄積しない。
4. 不要なフレームを生成しない。
5. 他のOutputの処理を過度に妨げない。

レンダリングFPSの最大化を直接の目的としない。

例えば60HzのOutputに対して毎秒300フレームを生成しても、
多くの場合、GPU負荷と消費電力を増やすだけである。

### 10.5 Refresh Rate and VRR

固定Refresh Rate環境ではVBlankを基準に描画を制御する。

VRR環境では、利用可能なRefresh Intervalの範囲と
実際のPresentation Feedbackに基づいて制御する。

単一の固定FPS LimiterをすべてのOutputに適用しない。

### 10.6 Multi-Output Scheduling

各Outputは独立してDeadlineを保持する。

```text
Output A:  60 Hz
Output B: 144 Hz
Output C: 240 Hz
```

同一GPU上で複数Outputの描画要求が競合する場合は、
Deadlineと予測処理時間に基づいてSubmission順序を決定する。

初期段階ではEarliest Deadline Firstを基本とする。

ただし、GPU処理が任意の時点でPreempt可能であることを
前提としない。

高負荷のOutputによる他OutputのStarvationを避けるため、
必要に応じて公平性およびSubmission上限を導入する。

---

## 11. Presentation Architecture

### 11.1 Separation of Rendering and Presentation

RendererはSceneをImageへ描画することのみを担当する。

Presentation BackendはImageをディスプレイへ表示することを担当する。

```text
Renderer
    ↓ Rendered Image + Completion Dependency
Presentation Backend
    ↓ Display Commit
Display Controller
```

RendererがPresentationの詳細を直接管理する構成を避ける。

### 11.2 DRM Atomic KMS

最終的な主要Presentation BackendにはDRM Atomic KMSを採用する。
Atomic KMS BackendはAtomic KMS、Universal Planes、Nonblocking Atomic Commit、
Page Flip Event、およびVulkan/DRM間で共有可能なDMA-BUF Scanout Imageを必要とする。

これらの必須機能が対象環境で利用できない場合、移行期間中に限り
Vulkan Direct Displayを起動時のFallbackとして許容する。
実行中のBackend切り替えは行わない。

Vulkan Direct Displayは表示制御がドライバ内部へ抽象化されるため、
以下の制御を十分に行いにくい。

- Hardware Cursor
- Hardware Plane
- Explicit Scanout Ownership
- Direct Scanout
- VRR
- Display Mode
- Multi-Output Atomic Configuration
- Presentation Timing

Atomic KMSによって、これらを直接管理する。

### 11.3 Presentation Pipeline

```text
Vulkan Image
     ↓ DMA-BUF
DRM Framebuffer
     ↓ Atomic Commit
DRM Plane
     ↓
CRTC
     ↓
Connector
     ↓
Display
```

RendererはGPU描画完了の依存関係をPresentation Backendへ渡す。

Presentation Backendは必要な状態をAtomic Commitによって提出する。

可能な場合、以下のFlagを使用する。

- DRM_MODE_ATOMIC_NONBLOCK
- DRM_MODE_PAGE_FLIP_EVENT

Modesetを伴わない定常的なFramebuffer更新では、
可能な限り不要なProperty変更を避ける。

### 11.4 Explicit Presentation Synchronization

GPUによる描画完了と表示切り替えを、
CPUによる同期的待機なしで連携させる。

```text
GPU Submission
    ├── Internal Timeline Signal
    └── Exportable Completion Fence
                  ↓
              IN_FENCE_FD
                  ↓
          Nonblocking Atomic Commit
                  ↓
             Page Flip Event
                  ↓
         Previous Buffer Release
```

主要な同期機構は以下とする。

| Mechanism | Purpose |
|---|---|
| IN_FENCE_FD | 新しいBufferの描画完了を待機する |
| Page Flip Event | 標準のCommit完了通知。表示状態、Sequence、Timestampを更新する |
| OUT_FENCE_PTR | Page Flip Eventを補助するCommit完了通知 |
| DRM Syncobj | 外部同期およびTimeline間の連携 |

OUT_FENCE_PTRから得られるFenceは、
新しく表示されたFramebufferの使用終了を意味しない。

新しいFramebufferは、後続のCommitによって置き換えられるか、
Outputが安全に無効化されるまで保持する。

Commit完了はCommit IDとCRTC IDによって識別する。
Page Flip EventとOut Fenceの両方を利用する場合は、
同一Commitの完了処理を統合し、二重に適用しない。

IN_FENCE_FDが利用できない場合は、
GPU完了を非同期に確認した後にCommitする。

Atomic Commitが失敗した場合は、既存のActive Stateを維持する。
Page Flip Eventが欠落した場合はOut Fenceを確認する。
どちらでもCommit完了を確認できない場合は、関連BufferをQuarantine状態とし、
新規描画への利用を禁止する。
Output無効化またはSession Recoveryによって所有権を解決できた場合のみ再利用する。
TimeoutやFramebuffer Propertyの値だけを根拠にBufferを解放してはならない。

### 11.5 Atomic Configuration

Outputの構成変更はAtomic Transactionとして扱う。

対象には以下を含む。

- Connector
- CRTC
- Plane
- Framebuffer
- Resolution
- Refresh Rate
- Rotation
- VRR
- Color Properties

構成変更前には必要に応じてTEST_ONLY Commitを実行する。

検証が失敗した場合は既存の正常な構成を維持する。

通常のFrame更新ごとにTEST_ONLYを行う必要はない。

### 11.6 Vulkan Direct Display Backend

現在のVulkan Direct Display実装は、
Atomic KMSへ移行するまでの暫定Backendとして維持する。

WSIを使用する場合は以下の同期規則に従う。

- Acquire用SemaphoreはBinary Semaphoreとする
- Present待機用SemaphoreはBinary Semaphoreとする
- GPU内部の寿命管理にはTimeline Semaphoreを使用する
- Present待機用Semaphoreは原則としてSwapchain Image単位で管理する
- Image再取得に対応する同期完了によって安全な再利用を保証する
- GPU Submission完了だけではPresent Semaphoreを再利用しない
- Acquire済みImageの所有権を放棄したまま放置しない

対応環境ではVK_KHR_swapchain_maintenance1または
VK_EXT_swapchain_maintenance1によるPresent Fence、
Swapchain Image Releaseなどを利用できる。

VK_KHR_present_waitを必須機能としない。

WSIとAtomic KMSの両方を永久に完全実装し続ける必要はない。

Atomic KMS Backendの採用条件およびWSIの終了条件は、Section 11.7に定める。

### 11.7 Backend Migration and Retirement Criteria

Atomic KMSを既定Backendにするには、以下の機能、安定性、性能条件を満たす。

**Required functionality**

- 複数Outputと独立したRefresh Rate
- Rotation
- DMA-BUF Scanoutと正確なBuffer Ownership
- GPU / Display間の同期
- Nonblocking Atomic CommitとPage Flip Event
- VT SwitchingとSession Pause / Resume
- Output HotplugおよびOutput Recovery

Hardware Cursor、Direct Scanout、VRRは既定Backend化の必須条件としない。

**Stability**

- Phase 0の検証項目をすべて満たす。
- 8時間以上の連続描画試験を通過する。
- 描画破損および不正なBuffer再利用がない。
- Commit Failure、Event欠落、重複通知、Device Lostなどの異常系テストを通過する。

**Performance regression budget**

Vulkan Direct Displayとの同一条件比較で、以下を満たす。

| Metric | Maximum regression |
|---|---:|
| CPU processing time, p95 | < 10% |
| GPU render time, p95 | < 10% |
| Presentation latency, p95 | < 1 refresh interval |
| Deadline miss rate | < 1 percentage point |

性能計測のBuild、Scenario、Sample数、PercentileおよびRun集計方法は、
[Rendering Validation and Benchmark Protocol](Rendering-Validation-and-Benchmark.md)に従う。

静止画面で不要なGPU描画が発生しないことも必要とする。
条件を満たしたらAtomic KMSを既定Backendにする。

以後、Vulkan Direct Displayには正確性、セキュリティ、重大な互換性の修正以外の
新機能を追加しない。
Fallbackは原則として起動時のみ許可し、実行中にBackendを切り替えない。

Atomic KMSが対象環境で安定し、14日以上の通常使用を経てWSI固有の互換性上の利点が
ないことを確認したら、Vulkan Direct Display Backendを削除する。
永続的なDual Backend構成を前提としない。

---

## 12. GPU Rendering Pipeline

### 12.1 Target Pipeline

GPU中心のComposition Pipelineを構築する。

```text
Client DMA-BUF Images ─────┐
                           │
Scene Metadata ────────────┼── Composition
                           │        ↓
Visual Effect Parameters ──┘   Scanout Image
                                    ↓
                               DRM Atomic KMS
```

CPUは主に以下を担当する。

- Scene Metadata
- Window Geometry
- Viewport Transform
- Visibility
- Damage
- Scheduling

GPUは以下を担当する。

- Texture Sampling
- Coordinate Transform
- Composition
- Alpha Blending
- Visual Effects
- Color Conversion

現在のSlang Compute Pipelineを基礎として使用する。

### 12.2 Compute-Based Composition

Compute Shaderによる合成処理を基本とする。

ただし、すべての描画をCompute Shaderに限定する必要はない。

単純なTexture合成においてGraphics Pipelineの方が効率的な場合や、
Image Formatの制約がある場合には、
Graphics Pipelineの利用も許容する。

ComputeとGraphicsの選択は、
思想的な統一ではなく性能および互換性によって決定する。

### 12.3 Direct Image Rendering

現在の以下の描画経路を改善する。

```text
Compute Shader
    ↓
Storage Buffer
    ↓
Buffer to Image Copy
    ↓
Presentable Image
```

可能な場合はImageへ直接描画する。

```text
Compute Shader
    ↓
Storage Image
    ↓
Scanout
```

SlangではRWTexture2Dなどを使用する。

```slang
RWTexture2D<float4> output;
```

4K BGRA8 60Hzの場合、
フルフレームコピーを削減することで、
理論上は約3.98 GB/sの読み書き転送を削減できる。

ただし、実際の性能は以下に依存する。

- GPU Memory Layout
- Compression
- Cache
- DRM Format Modifier
- Image Format
- Storage Image Support
- Scanout Compatibility

直接描画可能なFormatおよびModifierが存在しない場合は、
中間ImageまたはGraphics Pipelineを利用する。

コピーの完全排除よりも、
総合的な性能と正確性を優先する。

### 12.4 Rendering Paths

利用可能なハードウェア機能とSceneの状態に応じて、
適切な描画経路を選択する。

```text
Scene
  ├── Direct Scanout
  ├── Hardware Plane Composition
  ├── GPU Direct Image Composition
  └── GPU Intermediate Composition
```

すべての描画要求を同一のPipelineへ強制しない。

---

## 13. Memory and Buffer Management

### 13.1 Persistent Mapping

CPUから頻繁に更新するHost Visible Memoryは、
原則としてPersistent Mappingを使用する。

毎フレームのvkMapMemoryおよびvkUnmapMemoryを廃止する。

```text
Allocate → Map → Repeated Updates → Unmap → Destroy
```

HOST_COHERENTでないMemoryでは、
必要な範囲を適切にFlushまたはInvalidateする。

Persistent Mappingは同期不要を意味しない。

GPUが参照中のMemory RegionをCPUから上書きしてはならない。

### 13.2 Upload Allocation

Scene Metadataの転送にはFrame Slot単位のUpload Regionを使用する。

```text
Upload Allocation
├── Region A
├── Region B
└── Region C
```

各Regionは対応するGPU Timelineの完了後に再利用する。

初期実装では固定サイズまたは再利用可能なFrame Arenaを使用する。

可変長Ring Bufferは、メモリ効率上の必要性が確認された場合に導入する。

### 13.3 GPU Memory Allocation

GPU Memory Allocationには可能な限りSuballocationを利用する。

用途に応じて以下を区別する。

- Host Visible Memory
- Device Local Memory
- Exportable Memory
- Imported External Memory
- Dedicated Allocation

既存のVulkan Memory Allocatorを利用できる場合、
汎用Allocatorを独自に再実装しない。

External Memoryに関するDedicated Allocation要件には従う。

### 13.4 DMA-BUF Import

Wayland ClientのDMA-BUFをVulkan ImageとしてImportする。

以下を検証する。

- DRM FourCC
- Vulkan Format
- DRM Format Modifier
- Plane Count
- Plane Offset
- Plane Stride
- Image Usage
- External Memory Capability
- External Synchronization
- Queue Family Ownership

DMA-BUF Importは可能な限りキャッシュする。

同一Bufferを毎フレームImportし直さない。

ただし、FD番号だけをBufferの識別子として使用してはならない。

FDの再利用およびBuffer Lifetimeを考慮する。

wl_shm Bufferなど、DMA-BUFを利用できないBufferについては、
GPUへのUploadによるフォールバックを提供する。

### 13.5 Scanout Allocation

Scanout BufferのFormatおよびModifierは、
Vulkan RendererとDRM Planeの共通対応範囲から選択する。

```text
Vulkan Renderable Formats
             ∩
Exportable Formats
             ∩
DRM Plane Scanout Formats
```

以下の順序を基本とする。

1. 対応する最適なModifier付きImage
2. 別の互換性のあるModifier付きImage
3. LINEAR Image
4. 中間Imageからのコピー

LINEARを常に優先しない。

LINEARは互換性や診断に有効だが、
GPUによってはTiled Layoutや圧縮可能なModifierの方が高速である。

初期化時にCapability Queryと必要な検証を行い、
選択結果を記録する。

対応関係が不明確なBufferを無理にScanoutへ使用しない。

---

## 14. Client Buffer Synchronization

### 14.1 Explicit Synchronization

Wayland Clientとの明示的同期には
linux-drm-syncobj-v1を優先する。

Clientは以下を指定する。

- Acquire Timeline Point
- Release Timeline Point

Acquire PointはClientによる描画の完了を示す。

Release PointはCompositorが該当Bufferを
必要としなくなったことを示す。

```text
Client Render
    ↓ Acquire Point
Compositor Usage
    ↓ Release Point
Client Reuse
```

Clientが提供したAcquire Pointを無条件にGPU Queueへ
投入して待機させてはならない。

未完了のClient依存関係によって共有GPU Queue全体が
停止する可能性があるためである。

可能な限りClient Bufferの準備状態を非同期に確認する。

準備が完了していない場合は、既存の表示可能なSurface Stateを維持するか、
該当する描画要求を延期する。

WaylandのSurface Commit順序および同期されたSubsurfaceの
適用条件を維持する。

### 14.2 Composited Client Buffer

GPU Compositionに使用するClient Bufferは、
Compositorが今後参照する必要がなくなり、
すべてのGPUアクセスが終了した時点でReleaseする。

GPUによって一度読み取られたことだけを根拠に
Client BufferをReleaseしてはならない。

現在のSurface Stateが将来の再合成において
同じBufferを必要とする場合は保持する。

### 14.3 Direct Scanout Client Buffer

Direct Scanoutに使用するClient Bufferは、
Display Controllerによる使用が終了するまで保持する。

```text
Client Buffer
    ↓
Direct Scanout
    ↓
Replaced by Another Framebuffer
    ↓
Release
```

複数Outputで使用される場合は、
すべてのOutputにおける使用終了を確認する。

### 14.4 Implicit Synchronization Fallback

明示的同期を使用できないClientとの互換性のために、
Linux DMA-BUFのImplicit Synchronizationにも対応する。

必要に応じて以下を利用する。

- DMA_BUF_IOCTL_EXPORT_SYNC_FILE
- DMA_BUF_IOCTL_IMPORT_SYNC_FILE

Implicit SynchronizationがVulkanによって常に
自動処理されることを前提としない。

外部Bufferへのアクセス前後に必要な同期を適切に橋渡しする。

---

## 15. Rendering Optimization

### 15.1 Damage Tracking

変更された領域のみを描画するDamage Trackingを導入する。

Damageには以下を含む。

- Client Surface Damage
- Window Movement
- Window Resize
- Window Visibility
- Z-Order Change
- Cursor Movement
- Visual Effect
- Viewport Movement
- Viewport Scaling

ウィンドウ移動時には移動後の領域だけでなく、
移動前の領域もDamageへ含める。

Blur、Shadow、Filteringなどについては、
影響範囲を含めてDamageを拡張する。

### 15.2 Buffer Age and Damage History

複数の描画Bufferを使用する場合、
現在のDamageだけを描画してはならない。

各Bufferは最後に描画されたScene Generationを保持する。

```text
Current Scene Generation: 105

Buffer A: Generation 104
Buffer B: Generation 102
Buffer C: Generation 100
```

Buffer Bへ描画する場合、
Generation 103から105までのDamageを累積して適用する。

```text
effective_damage =
    union(damage_since_buffer_generation)
```

以下の場合は全画面を再描画する。

- Buffer内容が未初期化
- Damage Historyが不足している
- Resolutionが変更された
- FormatまたはColor Configurationが変更された
- Buffer内容の整合性を保証できない
- 部分更新より全画面描画の方が効率的

### 15.3 Spatial Culling

AxialのViewportは広い論理空間を移動するため、
画面外のWindowを効率的に除外する。

```text
World Space
    ↓ Viewport Intersection
Visible Windows
    ↓ Occlusion Culling
Renderable Surfaces
```

初期実装では単純なAABB Intersectionを利用する。

Window数の増加によって探索処理が問題となる場合は、
Spatial Hash、BVH、R-treeなどの導入を検討する。

常に高度な空間Indexを維持する必要はない。

### 15.4 Tile-Based Composition

Compute Compositionでは必要に応じて画面をTileへ分割する。

```text
Visible Windows
      ↓
Tile Assignment
      ↓
Per-Tile Surface List
      ↓
Parallel Pixel Composition
```

各PixelについてすべてのWindowを探索する方式を避ける。

Tileごとに影響するSurfaceの候補のみを参照する。

Tile Sizeの初期候補は16×16または32×32とする。

以下を実測して決定する。

- Window Count
- Overdraw
- Tile List Construction Cost
- GPU Occupancy
- Cache Efficiency
- Memory Access Pattern

Tileごとの候補リストが上限を超えた場合は、
正確性を維持できるフォールバックを使用する。

### 15.5 Occlusion Culling

不透明なSurfaceによって完全に覆われる領域は描画しない。

Z-Order、Opacity、Visual Effectを考慮する。

半透明SurfaceやBackdrop Effectが存在する場合は、
下層の描画が必要となることを考慮する。

### 15.6 Descriptor Management

Client Imageの参照には、必要に応じてDescriptor Indexingを利用する。

利用可能な場合、Descriptor ArrayまたはBindlessに近い構成によって、
多数のSurfaceを効率的に参照する。

ただし、以下を保証する。

- GPUが使用中のDescriptorを不正に更新しない
- Descriptorの寿命とImageの寿命を対応させる
- 未使用Indexへの不正アクセスを行わない
- Device LimitおよびFeatureの制約に従う

### 15.7 Hardware Cursor

利用可能な場合はHardware Cursor Planeを使用する。

```text
Cursor Movement
      ↓
Cursor Plane Position Update
      ↓
Display
```

カーソル移動による全画面Compositionを回避する。

Hardware Cursor Planeのサイズ、Format、Transform、
Scalingなどの制約を満たさない場合はSoftware Cursorを使用する。

### 15.8 Direct Scanout

条件を満たすClient Bufferは、
GPU Compositionを行わずに直接Scanoutする。

```text
Client DMA-BUF
      ↓
DRM Framebuffer
      ↓
Display
```

主な条件は以下とする。

- 表示領域を適切に覆っている
- 他のSurfaceとの合成が不要
- 必要なScalingおよびTransformを処理可能
- FormatおよびModifierが対応している
- Color Managementの条件を満たす
- 外部同期を正しく処理できる
- Atomic Configurationが検証を通過する

Hardware Cursorなどの独立したPlaneとの併用は許容する。

条件を満たさなくなった場合は通常のCompositionへ戻る。

### 15.9 Hardware Overlay

複数のSurfaceをHardware Planeによって直接合成できる場合、
GPU Compositionの一部または全部を省略する。

ただし、Plane Assignmentは以下の制約を持つ。

- Plane Count
- Format
- Modifier
- Scaling
- Rotation
- Z-Position
- Alpha
- Bandwidth
- Color Properties

複雑なPlane最適化は初期実装に含めない。

Direct ScanoutとHardware Cursorが安定した後に導入する。

---

## 16. Multi-GPU Architecture

Physical DeviceごとにRendererおよびGPUリソースを管理する。

```text
Core
├── GPU A
│   ├── Renderer
│   ├── Timeline
│   ├── Output A
│   └── Output B
│
└── GPU B
    ├── Renderer
    ├── Timeline
    └── Output C
```

基本的にはOutputを駆動しているGPUでCompositionを行う。

他GPU上で生成されたClient Bufferについては、
DMA-BUFによるImportを優先する。

直接Importできない場合は、必要に応じてGPU間コピーまたは
CPUを経由する互換経路を利用する。

異なるGPUのTimeline値を単純に比較してはならない。

Resource LifetimeはDeviceおよびQueueの識別子とともに管理する。

---

## 17. Fault Tolerance

### 17.1 Failure Isolation

障害を影響範囲によって分類する。

```rust
enum FailureScope {
    ClientBuffer,
    Frame,
    Output,
    GpuDevice,
    Session,
    Process,
}
```

可能な限り最小の影響範囲で復旧する。

1つのOutputのPresentation異常によって、
無関係なOutputやInput処理を停止させない。

ただし、同一GPU上のDriver Hangについては、
複数Outputへ影響する可能性がある。

### 17.2 Timeout

待機には適切な上限を設ける。

Timeout発生時には以下を行う。

- 新規処理の抑制
- 状態および進行状況の記録
- 対応する処理の異常判定
- 必要に応じたRecoveryの開始

Timeoutは処理完了を意味しない。

使用中のリソースを強制的に再利用または破棄してはならない。

単発のDeadline MissやPresentation遅延を、
直ちにGPU Hangとして扱わない。

### 17.3 Output Recovery

Output固有の異常では以下を段階的に実行する。

```text
Detect Failure
      ↓
Suspend New Presentation
      ↓
Reconcile Buffer Ownership
      ↓
Revalidate Output Configuration
      ↓
Recreate Required Resources
      ↓
Resume
```

現在の正常な表示内容を維持できる場合は維持する。

所有権を確認できないBufferは隔離する。

Atomic Commitの失敗時には、
提出予定の状態を確定済みの表示状態として扱わない。

### 17.4 Device Recovery

VK_ERROR_DEVICE_LOSTなどが発生した場合は、
該当するGPU Deviceへの新規Submissionを停止する。

```text
Device Lost
    ↓
Stop Submissions
    ↓
Invalidate Device Resources
    ↓
Reinitialize Device
    ↓
Recreate Pipelines
    ↓
Reimport Available Client Buffers
    ↓
Full Redraw
```

Window ManagementやViewportなどの論理状態は可能な限り保持する。

Device再生成後は以前のGPUリソースを誤って使用しないよう、
Device Generationを更新する。

Driver Call自体が停止している場合は、
同一Process内でのDevice Recoveryが成功するとは限らない。

### 17.5 Session and VT Switching

libseatなどを使用してSessionの状態を管理する。

Session Pause時には以下を行う。

- 新規Presentationの停止
- KMS Commitの停止
- DRMおよびInput Deviceの適切な解放
- 古いイベントの無効化

Session Resume時には以下を行う。

- Deviceの再取得
- Output Configurationの再確認
- 必要なFramebufferの再構築
- 新しいSession Generationの開始
- Full Redraw

古いSessionに対応するGPU CompletionやDRM Eventが
新しい状態を変更しないようにする。

### 17.6 External Watchdog

Process全体の停止に備えて、
必要に応じて外部Watchdogを利用する。

監視対象は以下とする。

- Main Event Loop Heartbeat
- Pending GPU Submission Progress
- Pending Presentation Progress
- Session State

正常なIdle状態を異常と判定してはならない。

外部Watchdogは初期段階ではsystemdによる監視など、
既存機構を利用する。

独自の監視ProcessやGPU WorkerのProcess分離は、
障害分離上の必要性が確認された場合に導入する。

GPU DriverやKernel自体が停止した場合、
ユーザー空間からの完全な復旧は保証できない。

---

## 18. Performance and Diagnostics

### 18.1 Metrics

性能を単純なFPSだけで評価しない。
[性能Baselineの実施・集計方法](Rendering-Validation-and-Benchmark.md#3-performance-baseline)は専用プロトコルに定める。

| Metric | Purpose |
|---|---|
| Event Loop Latency | 入力処理の応答性 |
| Scene Preparation Time | CPU側の描画準備負荷 |
| GPU Queue Time | Submissionの滞留 |
| GPU Render Time | GPU描画負荷 |
| Presentation Latency | 表示までの遅延 |
| Input-to-Presentation Latency | 入力反映までのソフトウェア上の遅延 |
| Deadline Miss Rate | スケジューリング精度 |
| Frames in Flight | 先行描画数 |
| Damage Ratio | 実際の描画領域 |
| GPU Memory Usage | GPUメモリ消費 |
| GPU Idle Ratio | 不要なGPU稼働の検出 |
| Buffer Pool Pressure | リソース不足の検出 |

可能な場合はGPU Timestamp Queryを利用する。

CPUとGPUの時刻を比較する場合は、
Clock Domainの違いを考慮する。

実際に画面から光が出るまでのInput-to-Photon Latencyと、
ソフトウェア上のPresentation Timestampは区別する。

### 18.2 Tracing

以下の識別子を使用して処理を追跡できるようにする。

- Scene Generation
- GPU Submission ID
- Output ID
- Buffer ID
- Atomic Commit ID
- Presentation Sequence
- Device Generation
- Session Generation

```text
Scene 104
  → Submission 231
  → Buffer 3
  → Commit 90
  → Presentation 402
```

これにより、描画破損、フレーム欠落、異常な遅延などの
発生箇所を特定できるようにする。

通常動作時のTracingは低オーバーヘッドとする。

詳細なTracingは必要な場合のみ有効化する。

### 18.3 Debug Controls

以下を個別に切り替えられるようにする。

| Control | Purpose |
|---|---|
| Single Frame Rendering | 静止時の描画破損検証 |
| Max Frames in Flight | 並行処理の問題検証 |
| Force GPU Completion | GPU同期問題の切り分け |
| Force Linear Modifier | Memory Layoutの問題検証 |
| Force Intermediate Copy | Storage Image問題の検証 |
| Force Full Damage | 部分描画の問題検証 |
| Disable Hardware Cursor | Cursor Plane問題の検証 |
| Disable Direct Scanout | Direct Scanout問題の検証 |
| Disable VRR | Display Timing問題の検証 |
| Force Display Mode | 伝送帯域やDSC関連の検証 |
| Validation Layers | Vulkan API使用方法の検証 |
| Synchronization Validation | GPU同期の検証 |

診断用の強制同期待機などは、
通常の描画経路に恒久的に残さない。

### 18.4 Correctness Validation

以下のテストを実施する。

- 静止フレームを描画した状態での長時間表示
- 高解像度および高Refresh Rate
- 異なるRefresh Rateの複数Output
- 連続したViewport Movement
- 高速なWindow MovementおよびResize
- Client Bufferの遅延
- Buffer Poolの枯渇
- Output Hotplug
- VT Switching
- Session Pause / Resume
- Atomic Commit Failure
- Device Lost
- GPU Resourceの再生成
- NVIDIA、AMD、Intel間の互換性

部分描画と全画面描画の結果が一致することも検証する。

GPU ImageのReadbackと実際の表示結果を比較することで、
RendererとPresentationのどちらに異常が存在するかを切り分ける。
[ReadbackのReference生成、Pixel表現、色空間、比較許容差](Rendering-Validation-and-Benchmark.md#2-readback-comparison)および
[Phase 0の必須Test Matrix](Rendering-Validation-and-Benchmark.md#11-required-test-matrix)に従う。

### 18.5 Feature-Gated Self-Test

修正の反復確認に使うCLI自己診断をCargo Feature `debug-test`で提供する。
Featureはデフォルト無効とし、無効Buildには診断専用コードを含めない。

```bash
axial --self-test --duration 10 --pattern diagnostic --readback --report result.json
```

`debug-test`有効BuildをTTYから直接実行し、通常のOutput初期化、Scene描画、GPU同期、Presentation経路を通す。
指定時間後に終了し、Readback比較とソフトウェアから観測できるValidation、同期、Commit / Page Flip異常をJSONと終了コードで返す。
JSON形式、終了コード、Feature無効時の扱いは[検証プロトコル](Rendering-Validation-and-Benchmark.md#15-feature-gated-cli-self-test)に定める。

このSelf-Testは修正後の高速な再確認に使い、必須Test Matrix、物理ディスプレイの確認、長時間安定性試験を置き換えない。

---

## 19. Capability-Based Configuration

GPUおよびDisplay Driverの機能対応状況を実行時に確認し、
Core Required、Backend Required、Optionalに分類する。

### 19.1 Core Required

以下は起動に必要とする。

- Vulkan 1.3以上
- Timeline Semaphore
- Synchronization2
- GraphicsおよびComputeに対応するQueue
- Storage Buffer
- Host Visible Memory
- Device Local Memory

不足している場合は起動を中止する。
互換性維持のための旧式同期アーキテクチャは実装しない。

### 19.2 Atomic KMS Backend Required

Atomic KMS Backendには以下を必須とする。

- DRM Atomic KMS
- Universal Planes
- Nonblocking Atomic Commit
- Page Flip Event
- VulkanとDRMの間で共有できるDMA-BUF Image
- 対応するScanout FormatおよびMemory Layout

必須機能が不足する場合は、移行期間中に限りVulkan Direct Displayを
起動時Fallbackとして使用できる。

### 19.3 Optional Features and Fallbacks

| 機能 | 不足時の対応 |
|---|---|
| 非LINEAR DRM Modifier | LINEARまたは他の対応Modifier |
| Storage Image Scanout | 中間ImageからのCopy |
| IN_FENCE_FD | GPU完了後にAtomic Commit |
| OUT_FENCE_PTR | Page Flip Event |
| External Sync File | GPU Completion Worker |
| Vulkan DRM Syncobj Interop | Sync FileまたはCPU側の非同期同期 |
| Hardware Cursor | Software Cursor |
| Hardware Overlay | GPU Composition |
| Direct Scanout | GPU Composition |
| VRR | 固定Refresh Rate |
| Descriptor Indexing | 通常のDescriptor Set |

任意機能の不足は原則として表の経路へ縮退する。
Core Required機能が不足する場合はFallbackしない。
安全な同期を提供できないWayland ProtocolやBuffer形式は公開しない。

GPUベンダー名による分岐は可能な限り避ける。
ただし、実際に確認されたDriver Bugに対する限定的なWorkaroundは許容する。

```rust
struct DeviceCapabilities {
    timeline_semaphore: bool,
    synchronization2: bool,

    dma_buf_import: bool,
    dma_buf_export: bool,
    drm_format_modifier: bool,

    external_sync_file: bool,
    external_drm_syncobj: bool,

    descriptor_indexing: bool,
}
```

Output固有の機能については独立して管理する。

```rust
struct OutputCapabilities {
    atomic_modesetting: bool,
    explicit_in_fence: bool,
    explicit_out_fence: bool,

    hardware_cursor: bool,
    hardware_overlay: bool,
    variable_refresh_rate: bool,
}
```

実際の能力判定は単純なBooleanだけではなく、
Format、Modifier、Plane、Image Usageなどの組み合わせを考慮する。

Capabilityに基づいて最適な実行経路を選択する。

Fallback選択と機能縮退の結果を記録する。

---

## 20. Implementation Strategy

一度にすべての機能を導入しない。

各段階において、正確性と測定可能な改善を確認する。

### Phase 0: Correctness and Baseline

基準環境はRTX 4070 SUPERと2台の4K Displayとする。
現在の描画経路は[必須Test Matrix](Rendering-Validation-and-Benchmark.md#11-required-test-matrix)で検証する。
全条件の直積による総当たりは行わず、通常Sceneの操作とVT / Session検証は指定された代表ケースで行う。

- 単一Outputおよび2画面同時Output
- 0° / 90° Rotation（設置方向に応じて270°）
- 30Hz / 60Hzの必須構成
- F12静止・連続診断描画、GPU Readback、実ディスプレイ表示
- 通常SceneのViewport / Window操作は代表ケース
- DSC状態は各Caseで記録し、制御可能な構成のみ比較
- 修正の反復時は[Feature-Gated CLI Self-Test](Rendering-Validation-and-Benchmark.md#15-feature-gated-cli-self-test)をTTYから実行し、JSONと終了コードで確認

DSCの状態を確認できない場合はUnknownと記録する。
30Hzへの変更のみを根拠にDSC無効と判断しない。

- Vulkan Validation
- Synchronization Validation
- GPU描画結果のReadback
- Single Frame Rendering
- FormatおよびExtentの検証
- Image LayoutおよびBarrierの検証
- Present Semaphore再利用条件の検証
- GPU、CPU、Presentation Timingの計測
- 描画破損の原因切り分け

現在発生している描画異常を、
アーキテクチャ変更によって隠蔽しない。

Phase 0の完了には以下を必須とする。

- Vulkan ValidationおよびSynchronization Validationで実装起因のエラーがない。
- F12診断パターンのGPU Readbackが独立CPU Referenceと完全一致する。
- Final Presentation ImageのReadbackが取得可能な場合は正常である。
- 実ディスプレイに描画破損、縞、ちらつき、回転異常、意図しないTearingがない。
- 2台の4K Outputが正常に動作する。
- VT切り替えおよびSession Pause / Resumeが正常に動作する。
- CPU、GPU、Presentationの性能基準値が記録されている。

対応する必須Test Caseがすべて正常であることを要求する。主要な2画面構成T10では30分以上の連続描画試験を行う。
Readbackの比較条件および性能Baselineの計測・集計方法は[検証プロトコル](Rendering-Validation-and-Benchmark.md)に従う。
特定のDriverまたはDisplay Modeの問題であることを独立検証できた場合に限り、
既知の外部問題として記録し、正常な代替構成でPhase 1へ進むことを許容する。
未解決の描画破損を根拠なくDriver Bugとして扱わない。

### Phase 1: GPU Resource Architecture

- Physical Device単位のLogical Device共有
- Section 5.2に従ったRender / Present Queue管理
- Timeline Semaphore
- Synchronization2
- Frame Slot
- Persistent Mapping
- Deferred Destruction
- 無期限の待機の排除

既存の描画結果を維持したまま、
同期および寿命管理を改善する。

### Phase 2: Asynchronous Scheduling

- Scene Generation
- Lightweight Scene Snapshot
- Output単位のScheduling
- Bounded Frames in Flight
- Backpressure
- Event-Driven Rendering
- 最新状態への描画要求統合

CPU側の処理をGPUおよびPresentationから分離する。

### Phase 3: Atomic KMS

- DRM Atomic KMS Backend
- Scanout Buffer Pool
- DMA-BUF Export
- DRM Framebuffer
- Explicit Buffer Ownership
- IN_FENCE_FD
- OUT_FENCE_PTR
- Page Flip Event
- Session Management
- Output Hotplug

Presentationの制御をVulkan WSIから分離する。
Atomic KMSの既定Backend化およびWSI削除は、Section 11.7の機能、安定性、
性能基準を満たした後に行う。

### Phase 4: Client Buffer Integration

- DMA-BUF Import
- Client Buffer Lifetime
- linux-drm-syncobj-v1
- Implicit Synchronization Fallback
- Image Import Cache
- Direct Image Rendering
- Format / Modifier Negotiation

ClientからDisplayまでの不要なコピーと同期を削減する。

### Phase 5: Rendering Efficiency

- Damage Tracking
- Buffer Age
- Viewport Culling
- Hardware Cursor
- Direct Scanout
- Deadline-Based Rendering

実際のGPU稼働率、メモリ転送量、描画時間を削減する。

### Phase 6: Advanced Optimization

実測によって必要性が確認されたもののみ導入する。

- Tile-Based Composition
- Descriptor Indexing
- Hardware Overlay
- Adaptive Frame Scheduling
- VRR Optimization
- Multi-Queue Submission
- Parallel Command Recording
- Advanced Spatial Index
- GPU Process Isolation

Fault ToleranceおよびDiagnosticsは各Phaseで段階的に実装する。

---

## 21. Technology Selection

| Component | Technology |
|---|---|
| Programming Language | Rust |
| GPU API | Vulkan 1.3+ |
| Vulkan Binding | ash |
| Shader Language | Slang |
| Primary Rendering | Compute Composition |
| Alternative Rendering | Graphics Pipeline |
| GPU Completion | Timeline Semaphore |
| GPU Memory Synchronization | Synchronization2 |
| External Synchronization | DRM Syncobj / Sync File FD |
| Primary Presentation | DRM Atomic KMS |
| Transitional Presentation | Vulkan Direct Display |
| Buffer Sharing | DMA-BUF |
| Buffer Layout | DRM Format Modifier |
| Event Processing | epoll / calloop |
| Wayland Integration | Smithay |
| Session Management | libseat |
| Scheduling | Event-Driven / Deadline-Based |
| Lifetime Management | Explicit Ownership / Deferred Release |
| Memory Allocation | Existing Allocator / Frame Arena |
| Diagnostics | Validation Layers / Timestamp Query / Tracing |

---

## 22. Architectural Invariants

以下をアーキテクチャ全体の不変条件とする。

1. GPU処理完了とDisplayによる使用終了を混同しない。

2. 使用中のBuffer、Image、Descriptor、Command Bufferを
   再利用または破棄しない。

3. Main Event LoopをGPUやPresentationの待機によって停止させない。

4. 未完了のClient BufferによってGPU Queue全体を
   不必要に停止させない。

5. Scene Generation、GPU Submission、Presentationを区別する。

6. 未処理の描画要求は最新の状態へ可能な限り統合する。

7. フレームおよびリソースのキューを無制限に増加させない。

8. Timeoutをリソース使用終了の根拠としない。

9. 変更されていない画面を不必要に再描画しない。

10. 不要なGPUメモリコピーおよびCPU転送を行わない。

11. GPUリソースの寿命とWindow Managerの論理状態を分離する。

12. ハードウェアが直接処理できる操作は可能な限り直接処理する。

13. 対応していないFeature、Format、Modifierを仮定しない。

14. 不要なThread、Queue、Manager、Allocationを導入しない。

15. 性能改善および複雑化の妥当性は実測によって判断する。

---

## 23. Final Architecture

Axialの描画基盤は、以下の構成を最終目標とする。

```text
                     Input / Wayland
                            │
                            ▼
                    Logical Scene State
                            │
                            ▼
                 Per-Output Frame Scheduler
                            │
                   Latest Scene Snapshot
                            │
                            ▼
                    Vulkan GPU Queue
                      │           │
                      │        Timeline
                      │           │
                      ▼           ▼
                Scanout Image   Resource Release
                      │
                Explicit Fence
                      │
                      ▼
                 DRM Atomic KMS
                      │
                      ▼
               Display Controller
                      │
                      ▼
                    Display
                      │
               Presentation Feedback
                      │
                      └──→ Scheduler
```

CPUは論理状態を更新する。

GPUは必要なSceneを描画する。

Display Controllerは適切なタイミングで表示する。

同期はそれぞれの境界における依存関係と所有権の移行に限定する。

性能を最大化するために処理の並行性を確保しつつ、
低遅延性を維持するために先行処理を制限する。

安全性は広範囲なブロッキングではなく、
正確な依存関係、所有権、寿命管理によって保証する。

最終的な目標は、描画処理が速いだけではなく、
不要な処理を可能な限り行わず、
異常時にも整合性を失わないコンポジタを構築することである。

---

## References

- Vulkan Synchronization Specification
  https://docs.vulkan.org/spec/latest/chapters/synchronization.html

- Vulkan Synchronization Examples
  https://docs.vulkan.org/guide/latest/synchronization_examples.html

- Vulkan Swapchain Semaphore Reuse
  https://docs.vulkan.org/guide/latest/swapchain_semaphore_reuse.html

- Vulkan External Memory and Synchronization
  https://docs.vulkan.org/guide/latest/extensions/external.html

- VK_EXT_external_semaphore_drm_syncobj
  https://docs.vulkan.org/refpages/latest/refpages/source/VK_EXT_external_semaphore_drm_syncobj.html

- Linux DRM/KMS Documentation
  https://docs.kernel.org/gpu/drm-kms.html

- Wayland DRM Synchronization Object Protocol
  https://wayland.app/protocols/linux-drm-syncobj-v1
