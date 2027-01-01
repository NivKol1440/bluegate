use serde::Serialize;
use std::{thread, time::Duration};
use sysinfo::System;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemUsage {
    cpu_percent: Option<f32>,
    gpu_percent: Option<f32>,
    npu_percent: Option<f32>,
    memory_percent: Option<f32>,
    memory_used_bytes: u64,
    memory_total_bytes: u64,
    cpu_name: Option<String>,
    gpu_name: Option<String>,
    npu_name: Option<String>,
    memory_name: Option<String>,
    device_model: Option<String>,
    operating_system: Option<String>,
    architecture: String,
    gpu_status: String,
    npu_status: String,
}

pub struct SystemMonitor {
    system: System,
    hardware: SystemHardware,
}

struct SystemHardware {
    cpu_name: Option<String>,
    gpu_name: Option<String>,
    npu_name: Option<String>,
    memory_name: Option<String>,
    device_model: Option<String>,
}

impl SystemMonitor {
    pub fn new() -> Self {
        let mut system = System::new();
        system.refresh_cpu_usage();
        system.refresh_memory();
        let cpu_name = system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim().to_string())
            .filter(|name| !name.is_empty());
        let (device_model, gpu_name, npu_name, memory_name) = accelerator::hardware_info();
        Self {
            system,
            hardware: SystemHardware {
                cpu_name,
                gpu_name,
                npu_name,
                memory_name,
                device_model,
            },
        }
    }

    pub fn sample(&mut self) -> SystemUsage {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();

        let cpus = self.system.cpus();
        let cpu_percent = (!cpus.is_empty()).then(|| {
            bounded_percent(cpus.iter().map(|cpu| cpu.cpu_usage()).sum::<f32>() / cpus.len() as f32)
        });
        let memory_used_bytes = self.system.used_memory();
        let memory_total_bytes = self.system.total_memory();
        let memory_percent = percentage(memory_used_bytes, memory_total_bytes);
        let (gpu_percent, gpu_status, npu_percent, npu_status) = accelerator::usage();

        SystemUsage {
            cpu_percent,
            gpu_percent,
            npu_percent,
            memory_percent,
            memory_used_bytes,
            memory_total_bytes,
            cpu_name: self.hardware.cpu_name.clone(),
            gpu_name: self.hardware.gpu_name.clone(),
            npu_name: self.hardware.npu_name.clone(),
            memory_name: self.hardware.memory_name.clone(),
            device_model: self.hardware.device_model.clone(),
            operating_system: System::long_os_version().or_else(System::name),
            architecture: std::env::consts::ARCH.to_string(),
            gpu_status,
            npu_status,
        }
    }
}

fn percentage(used: u64, total: u64) -> Option<f32> {
    (total > 0).then(|| bounded_percent(used as f32 / total as f32 * 100.0))
}

fn bounded_percent(value: f32) -> f32 {
    value.clamp(0.0, 100.0)
}

#[cfg(target_os = "linux")]
mod accelerator {
    use nvml_wrapper::Nvml;
    use std::{fs, path::Path};

    pub fn hardware_info() -> (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) {
        let mut gpu_names = amd_gpu_names();
        if let Ok(nvml) = Nvml::init() {
            if let Ok(count) = nvml.device_count() {
                for index in 0..count {
                    if let Ok(device) = nvml.device_by_index(index) {
                        if let Ok(name) = device.name() {
                            gpu_names.push(name);
                        }
                    }
                }
            }
        }
        (
            device_model(),
            join_names(gpu_names),
            accel_device_names(),
            None,
        )
    }

    fn device_model() -> Option<String> {
        let manufacturer = read_trimmed("/sys/class/dmi/id/sys_vendor");
        let product = read_trimmed("/sys/class/dmi/id/product_name");
        let model = [manufacturer, product]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        if !model.is_empty() {
            return Some(model);
        }
        read_trimmed("/proc/device-tree/model")
    }

    fn read_trimmed(path: &str) -> Option<String> {
        fs::read_to_string(path)
            .ok()
            .map(|value| {
                value
                    .trim_matches(|character: char| character == '\0' || character.is_whitespace())
                    .to_string()
            })
            .filter(|value| !value.is_empty())
    }

    pub fn usage() -> (Option<f32>, String, Option<f32>, String) {
        if let Some(percent) = amd_gpu_usage() {
            return (
                Some(percent),
                "AMD GPU".into(),
                None,
                "NPU utilization is not exposed by the supported Linux drivers.".into(),
            );
        }
        let nvidia_percent = nvidia_gpu_usage();
        (
            nvidia_percent,
            if nvidia_percent.is_some() {
                "NVIDIA GPU".into()
            } else {
                "No AMD or NVIDIA GPU utilization counter is available.".into()
            },
            None,
            "NPU utilization is not exposed by the supported Linux drivers.".into(),
        )
    }

    fn amd_gpu_names() -> Vec<String> {
        fs::read_dir("/sys/class/drm")
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("card"))
            .filter_map(|entry| {
                fs::read_to_string(entry.path().join("device/product_name"))
                    .ok()
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty())
            })
            .collect()
    }

    fn accel_device_names() -> Option<String> {
        let devices = fs::read_dir("/sys/class/accel").ok()?;
        let names = devices
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let device = entry.path();
                ["name", "device/product_name"]
                    .iter()
                    .find_map(|relative| fs::read_to_string(device.join(relative)).ok())
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty())
            })
            .collect();
        join_names(names)
    }

    fn join_names(names: Vec<String>) -> Option<String> {
        let mut names = names;
        names.sort();
        names.dedup();
        (!names.is_empty()).then(|| names.join(" / "))
    }

    fn amd_gpu_usage() -> Option<f32> {
        let devices = fs::read_dir("/sys/class/drm").ok()?;
        let values = devices
            .filter_map(Result::ok)
            .filter_map(|entry| read_percent(&entry.path().join("device/gpu_busy_percent")))
            .collect::<Vec<_>>();
        values.into_iter().reduce(f32::max)
    }

    fn read_percent(path: &Path) -> Option<f32> {
        fs::read_to_string(path)
            .ok()?
            .trim()
            .parse::<f32>()
            .ok()
            .map(|value| value.clamp(0.0, 100.0))
    }

    fn nvidia_gpu_usage() -> Option<f32> {
        let nvml = Nvml::init().ok()?;
        let mut highest = None;
        for index in 0..nvml.device_count().ok()? {
            if let Ok(device) = nvml.device_by_index(index) {
                if let Ok(utilization) = device.utilization_rates() {
                    let value = utilization.gpu as f32;
                    highest = Some(highest.map_or(value, |current: f32| current.max(value)));
                }
            }
        }
        highest
    }
}

#[cfg(target_os = "windows")]
mod accelerator {
    use serde::Deserialize;
    use std::{os::windows::process::CommandExt, process::Command};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const HARDWARE_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$computer = Get-CimInstance Win32_ComputerSystem
$product = if ($computer.SystemFamily -and $computer.SystemFamily -ne $computer.Model) { $computer.SystemFamily } else { $computer.Model }
$manufacturer = @($computer.Manufacturer, $product | Where-Object { $_ }) -join ' '
$gpu = @(Get-CimInstance Win32_VideoController | ForEach-Object Name | Where-Object { $_ } | Sort-Object -Unique)
$npu = @(Get-CimInstance Win32_PnPEntity | Where-Object { $_.Name -match '(?i)(\bNPU\b|AI Boost|Neural Processor|Neural Engine)' } | ForEach-Object Name | Sort-Object -Unique)
$memory = @(Get-CimInstance Win32_PhysicalMemory)
$types = @{20='DDR';21='DDR2';24='DDR3';26='DDR4';30='LPDDR3';31='LPDDR4';34='DDR5';35='LPDDR5'}
$memoryTypes = @($memory | ForEach-Object { $types[[int]$_.SMBIOSMemoryType] } | Where-Object { $_ } | Sort-Object -Unique)
$speeds = @($memory | ForEach-Object { if ($_.ConfiguredClockSpeed -gt 0) { [string]$_.ConfiguredClockSpeed } elseif ($_.Speed -gt 0) { [string]$_.Speed } } | Sort-Object -Unique)
$memoryName = @($memoryTypes + @($speeds | ForEach-Object { "$_ MT/s" })) -join ' · '
[ordered]@{
  deviceModel = if ($manufacturer.Trim()) { $manufacturer.Trim() } else { $null }
  gpu = if ($gpu.Count) { $gpu -join ' / ' } else { $null }
  npu = if ($npu.Count) { $npu -join ' / ' } else { $null }
  memory = if ($memoryName) { $memoryName } else { $null }
} | ConvertTo-Json -Compress
"#;
    const COUNTER_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
function Get-EngineUsage([string] $setName, [bool] $gpu) {
  try {
    $paths = @(Get-Counter -ListSet $setName -ErrorAction Stop | Select-Object -ExpandProperty PathsWithInstances | Where-Object { $_ -match 'Utilization Percentage' })
  } catch { return $null }
  if ($gpu) {
    $paths = @($paths | Where-Object { $_ -match 'engtype_(3D|Compute|Copy|VideoDecode|VideoEncode)' })
  }
  if ($paths.Count -eq 0) { return $null }
  try {
    $samples = @(Get-Counter -Counter $paths -MaxSamples 1 -ErrorAction Stop).CounterSamples
  } catch { return $null }
  $engines = @{}
  foreach ($sample in $samples) {
    $match = [regex]::Match($sample.Path, '(?i)\((.+)\)\\Utilization Percentage$')
    if (!$match.Success) { continue }
    $instance = $match.Groups[1].Value
    if ($gpu) {
      $device = [regex]::Match($instance, '(?i)luid_[^_]+_[^_]+_phys_\d+').Value
      $engine = [regex]::Match($instance, '(?i)eng_\d+_engtype_[^_]+').Value
      if (!$device -or !$engine) { continue }
      $key = "$device|$engine"
    } else {
      $key = $instance -replace '(?i)^pid_\d+_', ''
      if (!$key) { continue }
    }
    $value = [Math]::Max(0, [double]$sample.CookedValue)
    $engines[$key] += $value
  }
  if ($engines.Count -eq 0) { return $null }
  return [Math]::Min(100, [double](($engines.Values | Measure-Object -Maximum).Maximum))
}
$result = [ordered]@{
  gpu = Get-EngineUsage 'GPU Engine' $true
  npu = Get-EngineUsage 'NPU Engine' $false
}
$result | ConvertTo-Json -Compress
"#;

    #[derive(Deserialize)]
    struct CounterUsage {
        gpu: Option<f32>,
        npu: Option<f32>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct HardwareNames {
        device_model: Option<String>,
        gpu: Option<String>,
        npu: Option<String>,
        memory: Option<String>,
    }

    pub fn hardware_info() -> (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) {
        let output = Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                HARDWARE_SCRIPT,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok();
        let names = output
            .filter(|output| output.status.success())
            .and_then(|output| serde_json::from_slice::<HardwareNames>(&output.stdout).ok());
        match names {
            Some(names) => (names.device_model, names.gpu, names.npu, names.memory),
            None => (None, None, None, None),
        }
    }

    pub fn usage() -> (Option<f32>, String, Option<f32>, String) {
        let (gpu, npu) = read_counters();
        let gpu_status = if gpu.is_some() {
            "Windows GPU Engine".into()
        } else {
            "Windows GPU Engine counters are not available.".into()
        };
        let npu_status = if npu.is_some() {
            "Windows NPU Engine".into()
        } else {
            "This device does not expose an NPU Engine performance counter.".into()
        };
        (
            gpu.map(|percent| percent.clamp(0.0, 100.0)),
            gpu_status,
            npu.map(|percent| percent.clamp(0.0, 100.0)),
            npu_status,
        )
    }

    fn read_counters() -> (Option<f32>, Option<f32>) {
        let output = Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                COUNTER_SCRIPT,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok();
        let Some(output) = output.filter(|output| output.status.success()) else {
            return (None, None);
        };
        let Ok(usage) = serde_json::from_slice::<CounterUsage>(&output.stdout) else {
            return (None, None);
        };
        (usage.gpu, usage.npu)
    }

    #[cfg(test)]
    mod tests {
        use super::HardwareNames;

        #[test]
        fn hardware_metadata_deserializes_camel_case_fields() {
            let names: HardwareNames = serde_json::from_str(
                r#"{"deviceModel":"Lenovo Slim 7","gpu":"Intel Arc","npu":null,"memory":"LPDDR5"}"#,
            )
            .expect("hardware metadata should match the PowerShell JSON");
            assert_eq!(names.device_model.as_deref(), Some("Lenovo Slim 7"));
        }
    }
}

#[cfg(target_os = "macos")]
mod accelerator {
    use std::process::Command;

    pub fn hardware_info() -> (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) {
        let output = Command::new("system_profiler")
            .args([
                "SPHardwareDataType",
                "SPDisplaysDataType",
                "-detailLevel",
                "mini",
            ])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok());
        let Some(output) = output else {
            return (None, None, None, None);
        };
        let model_name = output
            .lines()
            .filter_map(|line| line.trim().strip_prefix("Model Name:"))
            .map(str::trim)
            .find(|name| !name.is_empty());
        let model_identifier = output
            .lines()
            .filter_map(|line| line.trim().strip_prefix("Model Identifier:"))
            .map(str::trim)
            .find(|name| !name.is_empty());
        let device_model = match (model_name, model_identifier) {
            (Some(name), Some(identifier)) => Some(format!("{name} ({identifier})")),
            (Some(name), None) | (None, Some(name)) => Some(name.to_string()),
            (None, None) => None,
        };
        let gpu_name = output
            .lines()
            .filter_map(|line| line.trim().strip_prefix("Chipset Model:"))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>();
        let gpu_name = (!gpu_name.is_empty()).then(|| gpu_name.join(" / "));
        #[cfg(target_arch = "aarch64")]
        let npu_name = Some("Apple Neural Engine".into());
        #[cfg(not(target_arch = "aarch64"))]
        let npu_name = None;
        #[cfg(target_arch = "aarch64")]
        let memory_name = Some("Unified memory".into());
        #[cfg(not(target_arch = "aarch64"))]
        let memory_name = None;
        (device_model, gpu_name, npu_name, memory_name)
    }

    pub fn usage() -> (Option<f32>, String, Option<f32>, String) {
        (
            None,
            "GPU utilization is not available from macOS without elevated access.".into(),
            None,
            "NPU utilization is not exposed by macOS.".into(),
        )
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod accelerator {
    pub fn hardware_info() -> (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) {
        (None, None, None, None)
    }

    pub fn usage() -> (Option<f32>, String, Option<f32>, String) {
        (
            None,
            "GPU monitoring is not supported on this platform.".into(),
            None,
            "NPU monitoring is not supported on this platform.".into(),
        )
    }
}

pub fn run_system_monitor(app: tauri::AppHandle) {
    thread::spawn(move || {
        let mut monitor = SystemMonitor::new();
        loop {
            thread::sleep(Duration::from_secs(2));
            let usage = monitor.sample();
            if let Err(error) = tauri::Emitter::emit(&app, "system-usage", usage) {
                eprintln!("Could not publish system usage: {error}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{bounded_percent, percentage};

    #[test]
    fn memory_usage_is_unavailable_without_total_memory() {
        assert_eq!(percentage(0, 0), None);
    }

    #[test]
    fn percentages_are_bounded_to_the_display_range() {
        assert_eq!(percentage(3, 4), Some(75.0));
        assert_eq!(bounded_percent(-2.0), 0.0);
        assert_eq!(bounded_percent(120.0), 100.0);
    }
}
