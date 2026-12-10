# Failure Causes and Anti-Cases

This note records what the archived implementation proved, what remained unresolved, and the implementation patterns the restart must avoid. The lower-screen scanout corruption did not reach a confirmed root cause.

## Observed failure

- On the RTX 4070 SUPER with NVIDIA driver `620.85.02`, the 4K landscape output showed horizontal noise near the bottom of the diagnostic image. Earlier photos also showed duplicated or mirrored portions. The landscape display was reported as worse than the portrait display.
- Capping selected modes at 30 Hz did not remove the lower-screen noise. DSC state was not measured, so this run does not establish that DSC was disabled.
- In the post-fix TTY3 self-test, DP-5 (`3840x2160@29.97 Hz`) and DP-6 (`3840x2160@30 Hz`) each completed one frame. The requested 10-second run took `24.788` seconds. The user reported that the photo looked the same as before.
- Compute Target and pre-present Presentation Image readbacks on both outputs matched the CPU reference with zero mismatches (`fnv1a64:fcd9cdc657e30b83`). Synchronization Validation reported zero errors and warnings in that run.
- The kernel log still recorded `nv_flip == NULL` and Flip Event Timeouts on heads 0 and 1.

## Confirmed implementation defect

The first two self-test runs reported `WRITE_AFTER_READ` for the acquired swapchain image's initial layout transition. The transition used `TOP_OF_PIPE`, while the queue submission waited for image acquisition at `TRANSFER`; validation therefore found that the transition was not ordered behind the acquire semaphore wait. Setting the transition source stage to `TRANSFER` removed that validation error in the next run.

This was a real synchronization defect, but it did not explain the visible corruption: the physical image remained noisy after the validation error disappeared. Do not treat this correction as the root-cause fix for scanout corruption.

## Unresolved causes and design risks

- Corruption lies beyond what the pre-present readback proves, or in a display path that readback does not observe. The test did not read pixels back from the physical scanout engine or panel.
- The correlation between flip-event timeouts and visible corruption is not causal proof. The Axial capture used driver `620.85.02`; reports initially used to form the NVIDIA hypothesis involved other 620-series versions and different hardware/configurations.
- Static review found `Output.extent` used consistently for shader dimensions, target allocation, copy extent, and readback length. `VkBufferImageCopy` used zero row length/image height, which requests tight packing. The CPU and shader transform mappings were inverse pairs. These checks did not establish physical scanout correctness or exclude every format/transform interaction.
- Each output created its own `VkDevice` and queue, contrary to the one-logical-device-per-physical-device design decision. This added independent device and synchronization state without evidence that it caused the artifact.
- Each output reused one `render_finished` semaphore across all swapchain images. The test produced only one frame per output, so repeated-frame semaphore reuse was not exercised; its correctness remained unproven.
- The render loop submitted and synchronously waited for presentation per output. The long run duration and one-frame count show that progress was poor, but per-stage timings were added only after this capture and have not yet been observed on hardware.

## Anti-cases

- Do not call the compositor or Phase 0 successful because a compute target or pre-present image matches a CPU reference. Physical scanout is a separate acceptance check.
- Do not treat a 30 Hz cap as proof that DSC is off, or as a fix for artifacts it did not remove.
- Do not attribute corruption to NVIDIA from matching kernel-log messages alone. Keep the versioned driver report as a hypothesis until a controlled comparison isolates it.
- Do not assume a synchronization validation fix resolved a visual symptom. Re-run the same physical-display condition after every fix.
- Do not claim width/height, rotation, row pitch, swapchain extent, or output-buffer sizing are correct based only on source inspection. Confirm them with independent CPU reference data and stage-specific readbacks.
- Do not reuse a presentation semaphore across swapchain images without a synchronization rule that proves its prior wait has completed. Track semaphore ownership against the acquired image or use a supported present-completion fence mechanism.
- Do not block the main event loop on sequential GPU/presentation waits. Completion should be represented as asynchronous per-output state, and wait duration or timeout must be visible in diagnostics.
- Do not return an unqualified `passed` result when a nominal 10-second test takes 24.8 seconds and produces one frame per output. Report frame progress and excessive waits as failures or explicit incomplete results.
- Do not make several changes at once during diagnosis. Isolate output count, refresh rate, transform, format, and synchronization one variable at a time.
- Do not leave a hardware test without a reliable automatic exit and a working signal/TTY termination path.
