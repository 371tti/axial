use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use smithay::utils::Transform;

const MAX_COMPARISON_SAMPLES: usize = 16;
pub const REQUIRED_READBACK_STAGE: &str = "compute_target_before_swapchain_copy";

pub type ValidationMessages = Arc<Mutex<Vec<(&'static str, String)>>>;

#[derive(Clone, Debug)]
pub struct Config {
    pub duration: Duration,
    pub continuous: bool,
    pub report_path: PathBuf,
}

#[derive(Debug)]
pub struct ReadbackCapture {
    pub stage: String,
    pub supported: bool,
    pub format: String,
    pub row_stride: u64,
    pub rgba: Vec<u8>,
}

#[derive(Debug)]
pub struct FrameCapture {
    pub output_id: String,
    pub extent: [u32; 2],
    pub logical_extent: [u32; 2],
    pub presentation_format: String,
    pub color_space: String,
    pub transform: Transform,
    pub surface_current_transform: String,
    pub swapchain_pre_transform: String,
    pub refresh_millihz: i32,
    pub gpu_name: String,
    pub vulkan_api_version: String,
    pub driver_version: u32,
    pub frame_id: u64,
    pub swapchain_image_index: u32,
    pub swapchain_image_count: u32,
    pub timings_ns: FrameTimingsNs,
    pub readbacks: Vec<ReadbackCapture>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameTimingsNs {
    pub render_fence_wait: u64,
    pub acquire_next_image: u64,
    pub queue_submit: u64,
    pub queue_present: u64,
    pub present_wait: u64,
    pub capture_fence_wait: u64,
}

#[derive(Default)]
struct OutputSummary {
    extent: [u32; 2],
    logical_extent: [u32; 2],
    presentation_format: String,
    color_space: String,
    transform: String,
    surface_current_transform: String,
    swapchain_pre_transform: String,
    refresh_millihz: i32,
    swapchain_image_count: u32,
    gpu_name: String,
    vulkan_api_version: String,
    driver_version: u32,
    presented_frames: u64,
    readbacks: BTreeMap<String, ReadbackSummary>,
}

#[derive(Default)]
struct ReadbackSummary {
    supported: bool,
    format: String,
    row_stride: u64,
    frames: u64,
    mismatch_count: u64,
    reference_hash: String,
    readback_hash: String,
    max_channel_error: u8,
    absolute_error_sum: u64,
    channel_count: u64,
    comparisons: Vec<Value>,
    mismatch_sample_saved: bool,
    artifact_saved: bool,
}

struct Artifact {
    reference_path: PathBuf,
    readback_path: PathBuf,
    difference_path: PathBuf,
    reference: Vec<u8>,
    readback: Vec<u8>,
    difference: Vec<u8>,
}

pub struct Session {
    config: Config,
    started: Option<Instant>,
    started_unix_ms: Option<u128>,
    presented_frames: u64,
    outputs: BTreeMap<String, OutputSummary>,
    validation_warnings: Vec<String>,
    validation_errors: Vec<String>,
    synchronization_validation: bool,
    validation_messages: ValidationMessages,
    errors: Vec<String>,
    artifacts: Vec<Artifact>,
}

impl Config {
    pub fn parse(args: impl Iterator<Item = OsString>) -> Result<Option<Self>, String> {
        let args = args
            .map(|arg| {
                arg.into_string()
                    .map_err(|_| "CLI arguments must be valid UTF-8".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        if args.is_empty() {
            return Ok(None);
        }
        if args[0] != "--self-test" {
            return Err("the only supported debug-test command is --self-test".into());
        }

        let mut duration = None;
        let mut pattern = None;
        let mut readback = false;
        let mut continuous = true;
        let mut report_path = None;
        let mut index = 1;
        while index < args.len() {
            match args[index].as_str() {
                "--duration" => {
                    index += 1;
                    let value = args.get(index).ok_or("--duration requires seconds")?;
                    let seconds = value
                        .parse::<u64>()
                        .map_err(|_| "--duration must be a positive integer")?;
                    if seconds == 0 {
                        return Err("--duration must be greater than zero".into());
                    }
                    duration = Some(Duration::from_secs(seconds));
                }
                "--pattern" => {
                    index += 1;
                    let value = args.get(index).ok_or("--pattern requires a value")?;
                    if value != "diagnostic" {
                        return Err("only --pattern diagnostic is supported".into());
                    }
                    pattern = Some(value.clone());
                }
                "--readback" => readback = true,
                "--static" => continuous = false,
                "--report" => {
                    index += 1;
                    let value = args.get(index).ok_or("--report requires a path")?;
                    if value.is_empty() {
                        return Err("--report path must not be empty".into());
                    }
                    report_path = Some(PathBuf::from(value));
                }
                option => return Err(format!("unknown self-test option: {option}")),
            }
            index += 1;
        }
        if !readback {
            return Err("--readback is required for the diagnostic self-test".into());
        }

        let _pattern = pattern.ok_or("--pattern diagnostic is required")?;
        Ok(Some(Self {
            duration: duration.ok_or("--duration is required")?,
            continuous,
            report_path: report_path.ok_or("--report is required")?,
        }))
    }
}

impl Session {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            started: None,
            started_unix_ms: None,
            presented_frames: 0,
            outputs: BTreeMap::new(),
            validation_warnings: Vec::new(),
            validation_errors: Vec::new(),
            synchronization_validation: false,
            validation_messages: Arc::new(Mutex::new(Vec::new())),
            errors: Vec::new(),
            artifacts: Vec::new(),
        }
    }

    pub fn duration(&self) -> Duration {
        self.config.duration
    }

    pub fn continuous(&self) -> bool {
        self.config.continuous
    }

    pub fn validation_messages(&self) -> ValidationMessages {
        Arc::clone(&self.validation_messages)
    }

    pub fn begin(&mut self) {
        self.started = Some(Instant::now());
        self.started_unix_ms = Some(now_unix_ms());
    }

    pub fn record_captures(&mut self, captures: Vec<FrameCapture>) {
        for capture in captures {
            self.presented_frames += 1;
            {
                let summary = self.outputs.entry(capture.output_id.clone()).or_default();
                summary.extent = capture.extent;
                summary.logical_extent = capture.logical_extent;
                summary
                    .presentation_format
                    .clone_from(&capture.presentation_format);
                summary.color_space.clone_from(&capture.color_space);
                summary.transform = format!("{:?}", capture.transform);
                summary
                    .surface_current_transform
                    .clone_from(&capture.surface_current_transform);
                summary
                    .swapchain_pre_transform
                    .clone_from(&capture.swapchain_pre_transform);
                summary.refresh_millihz = capture.refresh_millihz;
                summary.swapchain_image_count = capture.swapchain_image_count;
                summary.gpu_name.clone_from(&capture.gpu_name);
                summary
                    .vulkan_api_version
                    .clone_from(&capture.vulkan_api_version);
                summary.driver_version = capture.driver_version;
                summary.presented_frames += 1;
            }
            let reference = match diagnostic_reference(
                capture.extent,
                capture.logical_extent,
                capture.transform,
                capture.frame_id,
            ) {
                Ok(reference) => reference,
                Err(error) => {
                    self.record_error(format!(
                        "{} reference generation failed: {error}",
                        capture.output_id
                    ));
                    continue;
                }
            };
            let summary = self
                .outputs
                .get_mut(&capture.output_id)
                .expect("capture output summary was recorded");
            for readback in capture.readbacks {
                let stage = readback.stage.clone();
                let result = summary.readbacks.entry(stage.clone()).or_default();
                result.supported = readback.supported;
                result.format.clone_from(&readback.format);
                result.row_stride = readback.row_stride;
                if !readback.supported {
                    continue;
                }

                let comparison = compare(&reference, &readback.rgba, capture.extent);
                result.frames += 1;
                result.mismatch_count += comparison.mismatch_count;
                result.max_channel_error =
                    result.max_channel_error.max(comparison.max_channel_error);
                result.absolute_error_sum += comparison.absolute_error_sum;
                result.channel_count += comparison.channel_count;
                let reference_hash = format!("fnv1a64:{:016x}", hash64(&reference));
                let readback_hash = format!("fnv1a64:{:016x}", hash64(&readback.rgba));
                result.reference_hash.clone_from(&reference_hash);
                result.readback_hash.clone_from(&readback_hash);

                let artifacts = if comparison.mismatch_count > 0 && !result.artifact_saved {
                    let paths = artifact_paths(
                        &self.config.report_path,
                        &capture.output_id,
                        &stage,
                        capture.frame_id,
                    );
                    self.artifacts.push(Artifact {
                        reference_path: paths.0.clone(),
                        readback_path: paths.1.clone(),
                        difference_path: paths.2.clone(),
                        reference: reference.clone(),
                        readback: readback.rgba.clone(),
                        difference: difference_image(&reference, &readback.rgba),
                    });
                    result.artifact_saved = true;
                    Some(json!({
                        "reference": paths.0,
                        "readback": paths.1,
                        "difference": paths.2,
                        "pixel_format": "RGBA8",
                    }))
                } else {
                    None
                };
                let comparison_sample = json!({
                    "stage": stage,
                    "frame_id": capture.frame_id,
                    "swapchain_image_index": capture.swapchain_image_index,
                    "timings_ns": {
                        "render_fence_wait": capture.timings_ns.render_fence_wait,
                        "acquire_next_image": capture.timings_ns.acquire_next_image,
                        "queue_submit": capture.timings_ns.queue_submit,
                        "queue_present": capture.timings_ns.queue_present,
                        "present_wait": capture.timings_ns.present_wait,
                        "capture_fence_wait": capture.timings_ns.capture_fence_wait,
                    },
                    "reference_hash": reference_hash,
                    "readback_hash": readback_hash,
                    "mismatched_pixel_count": comparison.mismatch_count,
                    "mismatch_ratio": comparison.mismatch_count as f64
                        / (u64::from(capture.extent[0]) * u64::from(capture.extent[1])).max(1) as f64,
                    "maximum_channel_error": comparison.max_channel_error,
                    "mean_absolute_error": if comparison.channel_count == 0 {
                        0.0
                    } else {
                        comparison.absolute_error_sum as f64 / comparison.channel_count as f64
                    },
                    "mismatch_bounding_box": comparison.bounding_box,
                    "first_mismatched_coordinate": comparison.first_mismatch,
                    "artifacts": artifacts,
                });
                if result.comparisons.len() < MAX_COMPARISON_SAMPLES
                    || (comparison.mismatch_count > 0 && !result.mismatch_sample_saved)
                {
                    result.comparisons.push(comparison_sample);
                    result.mismatch_sample_saved |= comparison.mismatch_count > 0;
                }
            }
        }
    }

    pub fn record_validation_message(&mut self, severity: &str, message: String) {
        let messages = if severity == "error" {
            &mut self.validation_errors
        } else {
            &mut self.validation_warnings
        };
        if !messages.contains(&message) {
            messages.push(message);
        }
    }

    pub fn set_synchronization_validation_enabled(&mut self) {
        self.synchronization_validation = true;
    }

    pub fn record_error(&mut self, error: impl Into<String>) {
        self.errors.push(error.into());
    }

    pub fn finish(mut self, backend_error: Option<String>) -> u8 {
        let validation_messages = std::mem::take(
            &mut *self
                .validation_messages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for (severity, message) in validation_messages {
            self.record_validation_message(severity, message);
        }
        if let Some(error) = backend_error {
            self.record_error(error);
        }
        let elapsed = self
            .started
            .map_or(Duration::ZERO, |started| started.elapsed());
        if self.started.is_some() && elapsed < self.config.duration {
            self.record_error("self-test exited before the requested duration elapsed");
        }
        let setup_failed = self.started.is_none();
        let validation_unavailable = !self.synchronization_validation;
        let mismatch_count = self
            .outputs
            .values()
            .flat_map(|output| output.readbacks.values())
            .map(|readback| readback.mismatch_count)
            .sum::<u64>();
        let execution_failed = mismatch_count > 0
            || !self.validation_errors.is_empty()
            || (!setup_failed && !self.errors.is_empty());
        let readback_unavailable = self.presented_frames == 0
            || self.outputs.values().any(|output| {
                !output
                    .readbacks
                    .get(REQUIRED_READBACK_STAGE)
                    .is_some_and(|readback| readback.supported && readback.frames > 0)
            });
        let required_checks_unavailable = setup_failed
            || validation_unavailable
            || self.outputs.is_empty()
            || (!execution_failed && readback_unavailable);
        let passed = !required_checks_unavailable && !execution_failed;
        let status = if passed {
            "passed"
        } else if execution_failed {
            "failed"
        } else {
            "unsupported"
        };
        let exit_code = if passed {
            0
        } else if execution_failed {
            1
        } else {
            2
        };

        let output_reports = self
            .outputs
            .iter()
            .map(|(name, output)| {
                let required_readback_available = output
                    .readbacks
                    .get(REQUIRED_READBACK_STAGE)
                    .is_some_and(|readback| readback.supported && readback.frames > 0);
                let readback_reports = output
                    .readbacks
                    .iter()
                    .map(|(stage, readback)| {
                        json!({
                            "stage": stage,
                            "supported": readback.supported,
                            "status": if !readback.supported || readback.frames == 0 {
                                "unsupported"
                            } else if readback.mismatch_count > 0
                                || !self.errors.is_empty()
                                || !self.validation_errors.is_empty()
                            {
                                "failed"
                            } else {
                                "passed"
                            },
                            "format": readback.format,
                            "canonical_format": "RGBA8",
                            "row_stride_bytes": readback.row_stride,
                            "frame_count": readback.frames,
                            "mismatched_pixel_count": readback.mismatch_count,
                            "maximum_channel_error": readback.max_channel_error,
                            "mean_absolute_error": if readback.channel_count == 0 {
                                0.0
                            } else {
                                readback.absolute_error_sum as f64 / readback.channel_count as f64
                            },
                            "reference_hash": readback.reference_hash,
                            "readback_hash": readback.readback_hash,
                            "comparison_sample_limit": MAX_COMPARISON_SAMPLES,
                            "comparison_sample_count": readback.comparisons.len(),
                            "comparisons": readback.comparisons,
                        })
                    })
                    .collect::<Vec<_>>();
                json!({
                    "output_id": name,
                    "extent": output.extent,
                    "logical_extent": output.logical_extent,
                    "presentation_format": output.presentation_format,
                    "color_space": output.color_space,
                    "transform": output.transform,
                    "surface_current_transform": output.surface_current_transform,
                    "swapchain_pre_transform": output.swapchain_pre_transform,
                    "refresh_millihz": output.refresh_millihz,
                    "swapchain_image_count": output.swapchain_image_count,
                    "gpu": {
                        "name": output.gpu_name,
                        "vulkan_api_version": output.vulkan_api_version,
                        "driver_version": output.driver_version,
                    },
                    "dsc_state": "unknown",
                    "status": if !self.errors.is_empty() || !self.validation_errors.is_empty()
                        || output.readbacks.values().any(|readback| readback.mismatch_count > 0)
                    {
                        "failed"
                    } else if output.presented_frames == 0
                        || validation_unavailable
                        || !required_readback_available
                    {
                        "unsupported"
                    } else {
                        "passed"
                    },
                    "presented_frame_count": output.presented_frames,
                    "readbacks": readback_reports,
                })
            })
            .collect::<Vec<_>>();

        let mut report = json!({
            "schema_version": 1,
            "status": status,
            "started_unix_ms": self.started_unix_ms,
            "finished_unix_ms": now_unix_ms(),
            "duration_ms": elapsed.as_millis(),
            "requested_duration_ms": self.config.duration.as_millis(),
            "environment": {
                "axial_version": env!("CARGO_PKG_VERSION"),
                "build_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
                "test_case": std::env::var("AXIAL_TEST_CASE").ok(),
                "kernel_release": fs::read_to_string("/proc/sys/kernel/osrelease")
                    .ok().map(|value| value.trim().to_owned()),
            },
            "pattern": { "name": "diagnostic", "version": 1 },
            "render_mode": if self.config.continuous { "continuous" } else { "static" },
            "reference": {
                "implementation": "independent_cpu_integer",
                "coordinate_mapping": "logical_output_pixels_to_physical_image",
                "extent_space": "physical_output_image_pixels",
                "pixel_format": "RGBA8",
            },
            "readback": {
                "enabled": true,
                "canonical_format": "RGBA8",
                "coordinate_origin": "top_left",
            },
            "presented_frame_count": self.presented_frames,
            "mismatched_pixel_count": mismatch_count,
            "validation": {
                "layer": "VK_LAYER_KHRONOS_validation",
                "synchronization_validation": self.synchronization_validation,
                "warnings": self.validation_warnings,
                "errors": self.validation_errors,
            },
            "errors": self.errors,
            "outputs": output_reports,
        });

        let mut artifact_write_failed = false;
        if let Some(parent) = self
            .config
            .report_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            && let Err(error) = fs::create_dir_all(parent)
        {
            eprintln!(
                "failed to create report directory {}: {error}",
                parent.display()
            );
            return 2;
        }
        for artifact in self.artifacts {
            for (path, bytes) in [
                (&artifact.reference_path, &artifact.reference),
                (&artifact.readback_path, &artifact.readback),
                (&artifact.difference_path, &artifact.difference),
            ] {
                if let Err(error) = fs::write(path, bytes) {
                    if let Some(errors) = report.get_mut("errors").and_then(Value::as_array_mut) {
                        errors.push(json!(format!("write {}: {error}", path.display())));
                    }
                    report["status"] = json!("failed");
                    artifact_write_failed = true;
                }
            }
        }
        let report_bytes = match serde_json::to_vec_pretty(&report) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("failed to serialize self-test report: {error}");
                return 2;
            }
        };
        if let Err(error) = fs::write(&self.config.report_path, report_bytes) {
            eprintln!(
                "failed to write self-test report {}: {error}",
                self.config.report_path.display()
            );
            return 2;
        }
        if artifact_write_failed {
            2
        } else if report["status"] == "passed" {
            0
        } else {
            exit_code.max(1)
        }
    }
}

pub fn diagnostic_reference(
    physical_extent: [u32; 2],
    logical_extent: [u32; 2],
    transform: Transform,
    frame_id: u64,
) -> Result<Vec<u8>, String> {
    let [physical_width, physical_height] = physical_extent;
    let [width, height] = logical_extent;
    if physical_width == 0 || physical_height == 0 {
        return Err("physical image extent must be nonzero".into());
    }
    let swaps_axes = matches!(
        transform,
        Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
    );
    let expected_logical_extent = if swaps_axes {
        [physical_height, physical_width]
    } else {
        physical_extent
    };
    if logical_extent != expected_logical_extent {
        return Err(format!(
            "logical extent {logical_extent:?} does not match physical extent {physical_extent:?} and transform {transform:?}"
        ));
    }
    let physical_width_usize = usize::try_from(physical_width)
        .map_err(|_| "physical image width exceeds addressable memory")?;
    let pixel_bytes = physical_width_usize
        .checked_mul(
            usize::try_from(physical_height)
                .map_err(|_| "physical image height exceeds addressable memory")?,
        )
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or("physical image extent overflows reference buffer size")?;
    let mut pixels = vec![0; pixel_bytes];
    let short = width.min(height);
    let band = (short / 16).max(1);
    let corner = (band * 2).max(short / 8);
    let center_x = width / 2;
    let center_y = height / 2;
    let head_height = (short * 9 / 100).max(20);
    let stem_height = (short * 12 / 100).max(24);
    let head_half_width = (short * 35 / 1000).max(8);
    let stem_half_width = (short * 9 / 1000).max(2);
    let head_end = head_height * 65 / 100;
    let marker_x = center_x.saturating_sub(16);
    let marker_y = center_y.saturating_add(short / 4);

    for y in 0..height {
        for x in 0..width {
            let mut color = [20, 22, 30, 255];
            if ((x / 16 + y / 16) & 1) != 0 {
                color = [32, 34, 42, 255];
            }

            let bars_y = corner.saturating_add(band);
            let bars_height = band.max(1);
            if y >= bars_y && y < bars_y.saturating_add(bars_height) {
                let bar = (u64::from(x) * 6 / u64::from(width.max(1))).min(5) as usize;
                color = match bar {
                    0 => [255, 0, 0, 255],
                    1 => [0, 255, 0, 255],
                    2 => [0, 0, 255, 255],
                    3 => [255, 255, 255, 255],
                    4 => [128, 128, 128, 255],
                    _ => [0, 0, 0, 255],
                };
            }

            let grayscale_y = bars_y
                .saturating_add(bars_height)
                .saturating_add((band / 4).max(1));
            let grayscale_height = (band / 2).max(1);
            if y >= grayscale_y && y < grayscale_y.saturating_add(grayscale_height) {
                let gray = (u64::from(x) * 255 / u64::from(width.saturating_sub(1).max(1))) as u8;
                color = [gray, gray, gray, 255];
            }

            if x % 128 == 0 {
                color = [64, 192, 255, 255];
            }
            if y % 128 == 0 {
                color = [255, 160, 64, 255];
            }
            if x % 128 == 0 && y % 128 == 0 {
                color = [255, 255, 255, 255];
            }

            if y < band {
                color = [255, 0, 0, 255];
            }
            if x >= width.saturating_sub(band) {
                color = [0, 255, 0, 255];
            }
            if y >= height.saturating_sub(band) {
                color = [0, 64, 255, 255];
            }
            if x < band {
                color = [255, 255, 0, 255];
            }
            if x == band
                || y == band
                || x == width.saturating_sub(band.saturating_add(1))
                || y == height.saturating_sub(band.saturating_add(1))
            {
                color = [255, 255, 255, 255];
            }
            if x < corner && y < corner {
                color = [255, 0, 255, 255];
            } else if x >= width.saturating_sub(corner) && y < corner {
                color = [0, 255, 255, 255];
            } else if x >= width.saturating_sub(corner) && y >= height.saturating_sub(corner) {
                color = [255, 128, 0, 255];
            } else if x < corner && y >= height.saturating_sub(corner) {
                color = [255, 255, 255, 255];
            }

            let dx = (i64::from(x) - i64::from(center_x)).unsigned_abs();
            let dy = i64::from(y) - (i64::from(center_y) - i64::from(head_height));
            let arrow_head = dy >= 0
                && dy < i64::from(head_end)
                && dx * u64::from(head_end) <= dy as u64 * u64::from(head_half_width);
            let arrow_stem = dy >= i64::from(head_end)
                && dy <= i64::from(head_end + stem_height)
                && dx <= u64::from(stem_half_width);
            if arrow_head || arrow_stem {
                color = [255, 255, 255, 255];
            }

            if y >= marker_y && y < marker_y.saturating_add(8) && x >= marker_x {
                let bit = x - marker_x;
                if bit < 32 {
                    color = if frame_id & (1_u64 << bit) == 0 {
                        [0, 0, 0, 255]
                    } else {
                        [255, 255, 255, 255]
                    };
                }
            }

            let (physical_x, physical_y) =
                logical_to_physical(x, y, physical_width, physical_height, transform);
            let offset = (physical_y as usize * physical_width_usize + physical_x as usize) * 4;
            pixels[offset..offset + 4].copy_from_slice(&color);
        }
    }
    Ok(pixels)
}

fn logical_to_physical(
    x: u32,
    y: u32,
    physical_width: u32,
    physical_height: u32,
    transform: Transform,
) -> (u32, u32) {
    match transform {
        Transform::Normal => (x, y),
        Transform::_90 => (physical_width - 1 - y, x),
        Transform::_180 => (physical_width - 1 - x, physical_height - 1 - y),
        Transform::_270 => (y, physical_height - 1 - x),
        Transform::Flipped => (physical_width - 1 - x, y),
        Transform::Flipped90 => (physical_width - 1 - y, physical_height - 1 - x),
        Transform::Flipped180 => (x, physical_height - 1 - y),
        Transform::Flipped270 => (y, x),
    }
}

struct Comparison {
    mismatch_count: u64,
    max_channel_error: u8,
    absolute_error_sum: u64,
    channel_count: u64,
    first_mismatch: Option<[u32; 2]>,
    bounding_box: Option<[u32; 4]>,
}

fn compare(reference: &[u8], readback: &[u8], extent: [u32; 2]) -> Comparison {
    let mut result = Comparison {
        mismatch_count: 0,
        max_channel_error: 0,
        absolute_error_sum: 0,
        channel_count: reference.len().min(readback.len()) as u64,
        first_mismatch: None,
        bounding_box: None,
    };
    let mut bounds = [u32::MAX, u32::MAX, 0, 0];
    for (index, (expected, actual)) in reference.iter().zip(readback).enumerate() {
        let error = expected.abs_diff(*actual);
        result.absolute_error_sum += u64::from(error);
        result.max_channel_error = result.max_channel_error.max(error);
        if error == 0 {
            continue;
        }
        let pixel = index / 4;
        let x = (pixel as u32) % extent[0].max(1);
        let y = (pixel as u32) / extent[0].max(1);
        if result.first_mismatch.is_none() {
            result.first_mismatch = Some([x, y]);
        }
        bounds[0] = bounds[0].min(x);
        bounds[1] = bounds[1].min(y);
        bounds[2] = bounds[2].max(x);
        bounds[3] = bounds[3].max(y);
    }
    result.mismatch_count = count_mismatched_pixels(reference, readback);
    if reference.len() != readback.len() {
        let width = extent[0].max(1);
        let height = extent[1].max(1);
        let pixel = (reference.len().min(readback.len()) / 4) as u64;
        let pixel_count = u64::from(width) * u64::from(height);
        let (x, y) = if pixel >= pixel_count {
            (width - 1, height - 1)
        } else {
            (
                (pixel % u64::from(width)) as u32,
                (pixel / u64::from(width)) as u32,
            )
        };
        if result.first_mismatch.is_none() {
            result.first_mismatch = Some([x, y]);
        }
        bounds[0] = bounds[0].min(x);
        bounds[1] = bounds[1].min(y);
        bounds[2] = bounds[2].max(x);
        bounds[3] = bounds[3].max(y);
    }
    result.bounding_box = result.first_mismatch.map(|_| {
        [
            bounds[0],
            bounds[1],
            bounds[2] - bounds[0] + 1,
            bounds[3] - bounds[1] + 1,
        ]
    });
    result
}

fn count_mismatched_pixels(reference: &[u8], readback: &[u8]) -> u64 {
    reference
        .chunks(4)
        .zip(readback.chunks(4))
        .filter(|(expected, actual)| expected != actual)
        .count() as u64
        + reference.chunks(4).len().abs_diff(readback.chunks(4).len()) as u64
}

fn difference_image(reference: &[u8], readback: &[u8]) -> Vec<u8> {
    let pixels = reference.chunks(4).len().max(readback.chunks(4).len());
    let mut diff = Vec::with_capacity(pixels * 4);
    for pixel in 0..pixels {
        let expected = reference
            .get(pixel * 4..(pixel + 1) * 4)
            .unwrap_or_default();
        let actual = readback.get(pixel * 4..(pixel + 1) * 4).unwrap_or_default();
        let value = (0..4)
            .map(|channel| {
                expected
                    .get(channel)
                    .copied()
                    .unwrap_or_default()
                    .abs_diff(actual.get(channel).copied().unwrap_or_default())
            })
            .max()
            .unwrap_or_default();
        diff.extend_from_slice(&[value, value, value, 255]);
    }
    diff
}

fn artifact_paths(
    report: &Path,
    output_id: &str,
    stage: &str,
    frame_id: u64,
) -> (PathBuf, PathBuf, PathBuf) {
    let parent = report.parent().unwrap_or_else(|| Path::new("."));
    let stem = report.file_stem().unwrap_or_default().to_string_lossy();
    let safe_id = output_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let safe_stage = stage
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let prefix = format!("{stem}-{safe_id}-{safe_stage}-frame-{frame_id}");
    (
        parent.join(format!("{prefix}-reference.rgba")),
        parent.join(format!("{prefix}-readback.rgba")),
        parent.join(format!("{prefix}-difference.rgba")),
    )
}

fn hash64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
