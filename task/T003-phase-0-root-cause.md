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
- 次の切り分けはTTY3で`./test.sh --self-test 10`を実行し、Compute Targetと対応可能なPresentation Imageの比較結果、Vulkan/Synchronization Validation、Kernel Log、実画面の症状を同じ実行記録に揃える。現環境はVT1かつ非TTYであり、この操作と物理画面確認は実施できない。
