# Known issues and workarounds

This document records hardware/driver problems that require an operational workaround, including the evidence and limits of each workaround. A workaround can reduce the symptom without fixing its underlying cause.

## NVIDIA DisplayPort scanout corruption with DSC

**Status:** DSC was confirmed active on the affected display configuration. The reported symptom is a split/duplicated scanout, where the left portion of the image is repeated on the right. This matches a report for NVIDIA driver `620.73.04` at 5K above 60 Hz over DisplayPort with DSC enabled. That report says reducing the mode to 5K at 60 Hz or using driver `620.70.06` avoided the split; the report also reproduces on Mutter and COSMIC, outside Axial.

References: [NVIDIA Developer Forum report](https://forums.developer.nvidia.com/t/regression-620-73-04-5k-5120x2880-60hz-dsc-splits-display-vertically-into-left-right-halves-on-wayland/390444), [NVIDIA open kernel modules issue #1610](https://github.com/NVIDIA/open-gpu-kernel-modules/issues/1610).

### Temporary mitigation

Reduce the display link bandwidth by lowering the refresh rate. `test.sh` defaults to a global maximum of 30 Hz for every selected Vulkan display mode:

```sh
AXIAL_MAX_REFRESH_HZ=30 ./test.sh
```

Run it from TTY3. It records the selected outputs, global and per-output refresh caps, selected modes, NVIDIA userspace/kernel driver versions, Axial output, and kernel log in timestamped files under `test-logs/`. Axial picks the highest-resolution mode at or below each output's cap, then the highest refresh rate available at that resolution. Per-output limits use `AXIAL_OUTPUT_REFRESH_HZ='DP-5=30;DP-6=30'`; an output-specific limit overrides the global cap. `AXIAL_OUTPUTS=DP-5` selects only the named connected connector. If no mode is available under a selected cap, startup fails. Stop with Ctrl+Alt+Esc; if needed, send `SIGTERM` from another TTY with `pkill -TERM -x axial`.

For a direct run outside the diagnostic script, set `AXIAL_MAX_REFRESH_HZ=30` for the Axial process. Removing that variable restores uncapped mode selection. When using `test.sh`, a caller-provided `AXIAL_MAX_REFRESH_HZ` overrides its 30 Hz default, so set it to `30` when applying this workaround. Leave `AXIAL_OUTPUT_REFRESH_HZ` unset or set every selected output to at most 30 Hz.

**Limit:** 30 Hz is a bandwidth-reduction workaround and a diagnostic, not a driver fix. In the 2026-12-07 run, the RTX 4070 SUPER selected `3840x2160@29970mHz` on DP-5 and `3840x2160@30000mHz` on DP-6, but the F12 pattern still showed horizontal noise in the lower part of the image. Therefore, 30 Hz did not remove every observed artifact. The capture also recorded `nv_flip == NULL` in NVIDIA's `__nv_drm_handle_flip_event` handler and flip event timeouts on heads 0 and 1. See [the captured run](../test-logs/dsc-check-20261207-032350-39455-max-30hz.log).

The captured run used NVIDIA `620.85.02`, not the initially reported `620.73.04`; do not treat it as a direct reproduction on `620.73.04`. For a stable setup, keep affected outputs at a lower-bandwidth mode until the driver/display path is verified on the target configuration. Record the driver version, kernel, connector, mode, DSC state, and whether the left/right split and lower-screen noise are present.

## NVIDIA DRM flip-event timeouts on R620 drivers

The Axial `620.85.02` capture also recorded `Flip event timeout` and `nv_flip == NULL`. Separate reports describe the same kernel messages on NVIDIA `620.70.06` / `620.73.04` with multiple displays. One report covers an RTX 5080 with two 4K DisplayPort displays; NVIDIA staff replied that internal bug 7126445 had been filed and was being investigated ([report and response](https://forums.developer.nvidia.com/t/620-release-feedback-discussion/388030?page=5), [two-4K KMS report](https://forums.developer.nvidia.com/t/620-70-06-620-73-04-rtx-5080-2x-4k-displayport-kms-clients-never-get-a-flip-flip-event-timeout-atomic-modeset-22-xorg-fine-615-78-08-fine/389706)).

**Limit:** These reports make the matching Axial kernel messages a relevant presentation-path lead. They do not establish that NVIDIA caused Axial's duplicated scanout or lower-screen noise: the Axial capture used `620.85.02`, and GPU, kernel, compositor, and display modes differ. Keep the rendered-image corruption and flip-event messages as separate observations until an A/B run on the target configuration connects them.

## Lower-screen horizontal noise at 30 Hz

**Status:** Observed on the F12 diagnostic image in the 2026-12-07 30 Hz run, after the refresh cap was applied. The kernel log in that run also contains NVIDIA flip-event warnings and timeouts. The evidence does not establish whether this residual noise is caused by Vulkan synchronization, the NVIDIA driver, the display link, or another part of the scanout path.

**Workaround:** No verified workaround is known yet. The 30 Hz cap alone is insufficient for this symptom. Keep this separate from the DSC-related left/right duplication when comparing runs, and record each symptom independently.

After fixing the Acquire-to-layout-transition validation error, a 2026-12-07 self-test still produced the same lower-screen noise in the user's photo. Both Compute Target and pre-present Presentation Image Readbacks matched the CPU reference exactly, with no Vulkan or Synchronization Validation messages, but each output completed only one frame in 24.8 seconds and the kernel log still recorded flip timeouts on both heads. This narrows the observed fault to after the captured Presentation Image or to a condition not represented by that readback; it does not identify the cause. No mitigation is verified. The next controlled isolation is to run DP-5 and DP-6 separately at the same 30 Hz cap and compare their artifacts and per-stage call timings.

## Updating this file

Add an entry when an issue is confirmed in the target setup and requires a temporary operating change. Include the symptom, affected hardware/software configuration, steps that mitigate it, how to undo the mitigation, evidence, and any remaining symptoms. Keep suspected causes labeled as suspected until a controlled run confirms them.
