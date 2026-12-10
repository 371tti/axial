# T003 — Phase 0 Root Cause and Correction

**Status:** In progress
**Plan:** [Architecture Phase 0](../plans/full/Rendering-Architecture.md#phase-0-correctness-and-baseline), [Validation Protocol §1.3](../plans/full/Rendering-Validation-and-Benchmark.md#13-additional-isolation-runs)

## Goal

ReadbackとPresentation/同期の記録を用いて描画破損の発生段階を確定し、確認できた根本原因だけを修正する。

## Acceptance criteria

- 少なくとも再現条件・正常条件を記録し、追加切り分けでは原則1変数ずつ変更する。
- Shader出力、Presentation Image、実画面のどの境界で破損が生じるか証拠を示す。
- Semaphore/Fence/Present wait、Image extent/transform、Format/row pitch、出力別Device/Queueなどの候補を観測で除外または確認する。
- 修正は対応する不変条件を明記し、該当するSelf-Testと再現条件で再検証する。
- 根本原因未確認のままDriver Bug扱い、またはBackend全面移行で隠蔽しない。

## Progress log

- 2026-12-07: 調査候補は複数残っており、現時点で根本原因は未確定。
- 2026-12-07: 既存の30Hz実行ログではRTX 4070 SUPER、NVIDIA 620.85.02、DP-5 `3840x2160@29970mHz`、DP-6 `3840x2160@30000mHz`を確認。画面下部の水平ノイズが残り、Kernel Logに`nv_flip == NULL`とhead 0/1のflip event timeoutがある。終了自体は正常だが、当該実行はself-testではなく、GPU Readback・Vulkan Validation結果もないため、原因箇所やDriver起因を確定する証拠ではない。詳細は[30Hz実行ログ](../test-logs/dsc-check-20261207-032350-39455-max-30hz.log)と[既知問題・回避策](../docs/workarounds.md)。
- 2026-12-07: 静的コード確認では、`Vulkan::create_output()`が出力ごとにVkDeviceとQueue、Swapchain、Frame同期物を作成している。単一Physical Deviceにつき1 Logical Deviceという設計方針と異なるため調査候補として残すが、これだけでは描画破損との因果関係は示せない。また通常経路はPresent完了を無期限waitし、各出力のsubmit後に出力ごとにwaitする。いずれも変更せず、実機self-testのReadback・Validation・Present結果と照合する。
- 2026-12-07: NVIDIA Developer Forumでは620.70.06 / 620.73.04と複数Outputで`Flip event timeout` / `nv_flip == NULL`が複数報告され、NVIDIA側がinternal bug 7126445を調査中と回答している。Axialの30Hzログにも同じ文字列があるためPresentation経路の相関候補として追加したが、Axialの実症状を同Driver問題に帰属させる証拠ではない。Axialの記録は620.85.02であり、出力条件も一致していない。比較元と範囲は[既知問題・回避策](../docs/workarounds.md#nvidia-drm-flip-event-timeouts-on-r620-drivers)に記録。
- 2026-12-07: `src/vulkan.rs`の静的追跡を追加。各Outputは個別のVkDevice / Queue / Swapchain / FrameSyncを持つ。FrameSyncはOutputごとに1組の`image_available`、`render_finished`、Fenceで構成され、描画前にFenceを待ち、Image取得後にSubmitし、Present後にPresent IDを待ってから次の描画へ進む。少なくともソース上は同一OutputのFrameを複数同時に積まず、Acquire Semaphoreは前回Submit Fence完了後に再利用している。Present Semaphoreは1個をSwapchain内の全Imageで共有するため、Present完了待ちがそのSemaphoreの再利用条件を満たすかをSynchronization Validationで確認する。KhronosのSemaphore Reuseガイドは安全な再利用の根拠として同じSwapchain Imageの再取得、または`VK_EXT_swapchain_maintenance1`のPresent Fenceを示しており、現在の実機Validation結果なしにこの経路を合格とも原因とも判断しない。
- 2026-12-07: Present Semaphoreの再利用経路を仕様資料と照合。現実装はOutputごとの単一`render_finished`をSwapchain全Imageに共用し、`vkWaitForPresentKHR`後に再Submitする。Khronosが説明する明示的な再利用根拠は、SemaphoreをImage Indexに対応させ同じImageの再取得後に使う方法、または`VK_EXT_swapchain_maintenance1`のPresent Fenceであり、現コードはどちらも使っていない。したがって同期の具体的な疑義として優先して検証するが、Validation結果と実画面の相関がないため根本原因確定とはしない。Self-Test Reportの比較Sampleへ取得Image Indexを加え、先頭の比較Sampleと不一致SampleをPresent IDと対応できるようにした。[Khronos Swapchain Semaphore Reuse](https://docs.vulkan.org/guide/latest/swapchain_semaphore_reuse.html)、[vkWaitForPresentKHR](https://docs.vulkan.org/refpages/latest/refpages/source/vkWaitForPresentKHR.html)
- 2026-12-07: 静的追跡から通常経路の同期変更は行わない。次回TTY3実機試験ではself-test JSONのSynchronization Validationと、同時刻のKernel Logに加えて、各OutputのPresent timeout / errorと取得可能なValidation Messageを確認する。Present Semaphore再利用の判定には[KHRONOS Vulkan Guide: Swapchain Semaphore Reuse](https://docs.vulkan.org/guide/latest/swapchain_semaphore_reuse.html)、`vkWaitForPresentKHR`の意味には[Khronos Vulkan Specification: VK_KHR_present_wait](https://registry.khronos.org/vulkan/specs/latest-ratified/pdf/vkspec.pdf#page=3227)を参照する。
- 2026-12-07: 実機で該当Outputと失敗段階を識別できるよう、Frame Submit、Present Wait、Self-Test Fence Wait、Pause時のWait ErrorにOutput名を付加し、Present WaitにはPresent IDも記録する。通常同期動作は変更していない。
- 2026-12-07: 8種類のSmithay Transformについて、Shaderのphysical-to-logical mappingとCPU Referenceのlogical-to-physical mappingを`Transform::transform_point_in` / `transform_rect_in`の規約と静的に照合した。コード上の変換ペアは逆変換になっており、式の90°/270°取り違えは見つからない。ただしGPU Readbackと実画面での回転結果は未検証。WSI Current TransformとSwapchain Pre-transformをself-test JSONへ追加し、Outputの論理Rotationとは分けて実測できるようにした。
- 2026-12-07: extent / strideの静的追跡では、`Output.extent`がShader寸法、Compute Target確保、Swapchain Image Extent、Buffer↔Image Copy範囲、Readback長の共通値になっている。Compute Targetは`y * width + x`の連続配置で、`VkBufferImageCopy`のrow length / image heightは0（Vulkan仕様上は`imageExtent`に沿ってtight-packed）。この範囲ではコード上のextent不一致や明示row-pitch誤指定は見つからない。これは内部のCPU/GPU記述の確認であり、GPU実出力・Presentation・Scanoutの異常を除外する証拠ではない。[Vulkan Reference: VkBufferImageCopy](https://docs.vulkan.org/refpages/latest/refpages/source/VkBufferImageCopy.html)
- 2026-12-07: TTY3で10秒Self-Testを2回実行（各Run: RTX 4070 SUPER / NVIDIA 620.85.02 / Linux 7.3.7-2-cachyos / DP-5 3840x2160@29970mHz / DP-6 3840x2160@30000mHz / 30Hz cap）。両OutputのTransformとWSI Current / Pre-transformはNormal / IDENTITY、Swapchainは各3 Images。各Runは各Output 1 Frameだけ完了し、Compute Targetと`presentation_image_before_present`は同じHashで完全一致（`fcd9cdc657e30b83`）。一方、Synchronization Validationは各OutputのAcquire済みImageに対するLayout Transitionで`WRITE_AFTER_READ`を報告。Kernel Logには`nv_flip == NULL`とhead 0/1のFlip Event Timeout、写真には前回同様の画面下部の横縞がある。RunのDurationは要求10秒に対し約24.8秒で、Presentation経路の停止も伴った。[Run 1 JSON / Log](../test-logs/self-test-20261207-103744-82318.json) · [Run 2 JSON / Log](../test-logs/self-test-20261207-103816-82454.json)
- 2026-12-07: Validation対象Barrierの`srcStageMask`が`TOP_OF_PIPE`、Acquire Semaphoreの`wait_dst_stage_mask`が`TRANSFER`だった。Layout TransitionがAcquire待ちより前に実行可能というValidation診断と一致するため、同じ`TRANSFER` Stageを両方に使用する修正を実装。これはAcquire後の最初のImage Layout Transitionを取得完了後に順序付ける変更で、Present Semaphore再利用問題とは別の箇所。今回の各Runは1 Frameのみのため、Present Semaphore再利用は再現・検証されていない。GPU/物理画面での修正後再検証待ち。
- 2026-12-07: 修正後に`cargo fmt --all -- --check`、`cargo build`、`cargo build --features debug-test`、`git diff --check`が成功。修正後のSynchronization Validationと実画面はTTY3で再確認する。
- 2026-12-07: 修正後のTTY3 Runは`passed`でSynchronization Validation error/warningは0、両OutputのCompute Target / Presentation Image Readbackは完全一致（Hash `fcd9cdc657e30b83`）。しかし各Output 1 Frame、要求10秒に対し24.788秒を要し、ユーザー報告では物理表示が修正前と同じ。Kernel Logの`nv_flip == NULL`およびhead 0/1のFlip Timeoutも継続。これによりAcquire Layout TransitionのValidation違反は解消したが、下側ノイズの原因ではない可能性が高い。Readbackと物理表示の境界に異常が残るが、これだけでDriver起因とは断定しない。[修正後Run JSON / Log](../test-logs/self-test-20261207-114744-89065.json) · [修正後Run Log](../test-logs/axial-diagnostic-20261207-114744-89065.log)
- 2026-12-07: `debug-test`専用にAcquire / Queue Submit / Queue Present / Present Wait / Render Fence / Readback Fenceの所要時間を比較Sampleへ追加。次は出力数だけを変えDP-5単独とDP-6単独で同じ30Hz・連続パターンを比較し、各Outputのpresent時間と物理ノイズ、Kernel Logを照合する。コマンドは[T001の実機手順](T001-phase-0-self-test.md#下側ノイズのoutput単独比較)。現開発環境からTTY3を操作できないため、次の実機結果を待つ。
