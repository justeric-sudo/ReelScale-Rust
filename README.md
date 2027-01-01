# ReelScale 0.9.2 — Open-source restoration workspace

Native Rust portable video upscaler for Windows 10/11 x64, now with an
original retro GUI with Classic Retro and Platinum-inspired styles, selectable
light color palettes, native controls and segmented progress bars. This
independent application uses its own ReelScale branding and is not affiliated
with or endorsed by Microsoft or Apple. It targets Windows 10/11, not Windows 3.11. No setup, PowerShell, system Python, .NET, or Rust runtime is needed.
Optional advanced modes install their own portable Python and AI packages.

## What's new in 0.9.2

- Portable ZIPs extract directly into the chosen destination: both EXEs, documentation,
  checksums, `assets/` and `licenses/` are at the archive root. There is no redundant
  enclosing `ReelScale/` folder. Existing `tools/`, `Data/` and `Output/` are not bundled.
- Both unsigned preview publication paths verify the root layout; the shared
  packager also applies this layout to future signed archives. No processing or UI changes.

## What's new in 0.9.1

- Hidden session-only Developer menu: press **Ctrl+Shift+F12** to show or hide it.
- Run local diagnostics, an isolated two-second CPU FFmpeg video conversion and
  FFprobe verification, or encoder/AI compatibility tests. Missing tools are
  skipped, never downloaded. Reports appear in Activity; no actual videos,
  queue, output folder, or shutdown selection are changed.
- Terminal equivalents: `--developer-test` and `--developer-media-test`.
  Developer menu visibility resets when the program is closed.

## What's new in 0.9.0

- **Source information:** select a queued video and click Info... (or File >
  Source information) for dimensions, codec, average FPS, bitrate, duration,
  audio properties, display aspect and file size. Local FFprobe only.
- **Before/after comparisons:** run a test sample, then File > Compare last test.
  A silent 1280x360 MP4 display proxy puts the original sample on the left and
  the processed sample on the right, starting at the same source timestamp.
  Both panels are scaled for comparison; the full-resolution test remains
  unchanged. The successful test is remembered during the current session.
  Select the actual output path in the report; no embedded player or new download.
- **AI backend status:** the engine reports initialized ONNX Runtime providers
  or PyTorch device, separate from video encoding. NCNN shows its configured
  execution target. Providers can mix CPU/GPU operations; the label is not a
  measurement of GPU utilization or a guarantee of hardware acceleration.
- **Tools > Test compatibility:** probes all four encoder families for the
  selected codec, then attempts a tiny synthetic inference test using the
  selected AI mode/backend if the required local runtime is installed.
  It never downloads tools and does not certify full-length stability.
- **Disk protection:** estimates output and internal AI scratch requirements,
  warns in Activity before encoding when the estimate may exceed available
  space, rejects jobs when estimated scratch plus a 128 MiB reserve will not
  fit, and checks free space periodically during encoding on Windows.
  Estimates and polling are not a guarantee against concurrent disk writes.
- Rolling ETA based on recent progress, with unknown ETA during prolonged stalls.
- File > Pause / resume queue (terminal P) pauses **between videos**, not during
  an encoding process; no partial-file persistence or crash recovery. Cancel
  still stops active work and retains completed outputs. Shutdown only follows
  successful completion of the entire queue.
- File > Processing presets: seven editable starting points, including VHS,
  DVD, anime, general movie, temporal restoration and smooth motion. Existing
  output location, encoder and resource preferences remain intact.
- Completed output summaries list verified dimensions, size, duration, elapsed
  time, encoder and destination. Headless JSON Finished events include outputs.
- Original ReelScale code and artwork released under MIT; the adapted MMagic
  source remains Apache-2.0. See [LICENSE](LICENSE) and
  [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). This portable distribution
  intentionally contains no external tool binaries, AI weights or GPU SDKs.
- See [Code signing policy](CODE-SIGNING.md), [Privacy policy](PRIVACY.md),
  [Security policy](SECURITY.md), and the GitHub Actions release workflow.
  This release itself is unsigned; a maintainer can request signing only
  after service approval and configuration.

## From 0.8.3

- The File, Tools, View and Help menu strip is painted in the current application
  palette, rather than the Windows non-client menu-bar colors. Native tracked
  popups use palette-owned item backgrounds, text, accent selection and check
  indicators. Windows still draws the popup frame and submenu arrows.
- Existing menu commands, enabled/disabled states and theme selections are
  retained. Alt+F/T/V/H and F10 open the menus, and native popup keyboard
  navigation remains available. The window caption and system dialogs stay native.
- No new dependencies, system color changes or processing engine changes.

## From 0.8.2

- A two-line explanation below the AI Filters controls describes the selected
  processing mode, its purpose and practical tradeoffs, for all five modes.
  It updates immediately when the selection changes or options are reset.
- Mode guidance uses the active theme and palette. No settings, downloads,
  inference logic, window dimensions or other processing features changed.

## From 0.8.1

- The status/info line (theme and color palette changes, confirmations,
  errors and shutdown-selection notices) is now at the very bottom of
  the desktop window, beneath the Activity log, with a subtle separator.
- The test hint stays directly below the Test sample controls. The Activity
  log moves up and gains a little height. Window dimensions, theme names,
  palette options, encoder display and processing behavior are unchanged.

## From 0.8.0

- ReelFetch-inspired compact workspace with a tabbed settings panel, a
  prominent **Save in** location row, inset queue and progress fields,
  and a consolidated bottom action row. The desktop still uses native
  Rust/Win32 controls with no browser, web server or new runtime.
- **Video**, **Audio** and **AI Filters** tabs organize the existing
  processing settings; the active mode and encoder remain visible when
  switching tabs. Tab changes do not change processing settings.
- **Selected encoder** shows the requested encoder and codec (including
  Auto), while **Active encoder** identifies the FFmpeg encoder launched
  for the current video. Before launch it shows preparation or the
  resolved encoder; afterwards it shows the last used/attempted encoder
  or the idle state. This reports the FFmpeg implementation, not measured
  GPU utilization. The terminal edition also reports these states.
- Both existing theme names, all six palette choices, and saved appearance
  settings remain unchanged. Original ReelScale branding is retained.
  The Classic theme has solid progress fill; Platinum has striped fill.
- Test duration, random middle-section tests, local tool consent, weekly
  reminders and optional shutdown behavior are preserved.

## From 0.7.0

- One **Test sample** button and a duration selector from 5 to 60 seconds in
  5-second increments. The explanatory random-middle-section note is now
  immediately below the Test controls, not in the processing settings group.
  The selected duration is remembered locally (default: 10 seconds).
- The terminal edition has a Test duration setting, a Test sample action,
  and the T shortcut uses the selected duration. JSON jobs accept any
  whole-number sample_seconds from 1 to 60; legacy sample:true means 10.
  Short clips use at most 80% of the source so the opening and ending
  remain excluded. All previews are ineligible for automatic shutdown.
- **View > Theme** switches between Classic retro (square beveled controls)
  and Platinum-inspired (Mac OS 8 era; original rounded controls, soft inset
  highlights and group outlines, without Apple artwork, fonts or icons).
- **View > Color palette** selects Theme default, Ocean blue, Sage green,
  Warm sand, Dusty plum or Slate. Both styles support every palette. Header,
  group panels, buttons, dropdown items, queue selection, text fields,
  progress bars and menu background update together. The native Windows
  chrome, scrollbar and system dialogs remain OS-drawn.
- Appearance and preview duration are saved in Data/interface.json.
  No system theme changes, downloads, telemetry, registry changes or restart
  are needed to select an appearance. Theme choices are desktop-only.
- Renamed portable executables to ReelScale-gui.exe and ReelScale-terminal.exe,
  with matching embedded OriginalFilename metadata. Both use the same local
  tools, output and settings. No processing engine or tool-update policy change.

## From 0.6.0

- **Shutdown after queue** is off by default and never saved in preferences.
  Select it before starting a full queue. Only after every video has been
  successfully verified and saved, and the worker has exited, does a
  60-second in-app countdown begin. A failed/cancelled/partial queue, a
  preview test, or a tool install never triggers shutdown. Uncheck during
  processing to disarm without cancelling the queue. Use Keep PC on or
  Quit during the countdown to cancel. Windows shutdown is requested without
  forcing other applications to close; Windows may refuse if permissions or
  unsaved work prevent it. The application does not elevate. The terminal
  edition has a one-queue selection and D disarms during a run; Enter/Esc/C
  cancels the countdown. Headless jobs never shut down the system.
- File > Preferences stores Low (below-normal), Normal, or High
  (above-normal) Windows subprocess priority, CPU thread targets, and
  NCNN GPU device and concurrent jobs. Thread targets are not a global cap
  across processes. GPU device/job selection applies only to Real-ESRGAN
  and RIFE; other backends retain their provider-specific device selection.
  Defaults are Normal, automatic CPU threads, automatic GPU, two NCNN jobs.
- Optional weekly metadata checks default to off for new profiles; previous
  explicit/saved settings are preserved. Tools > Check for tool updates
  remains manual. No automatic installations/updates, telemetry, startup
  entries, service, or application-created registry configuration.
- Fully installed advanced AI processing loads local runtimes directly.
  Missing optional runtimes require affirmative setup consent in the GUI
  or explicit --allow-advanced-downloads on a headless job. The consent
  cannot be embedded in job JSON. The terminal UI does not install them.
- Help > Privacy policy and Tools > Tool information. Logs and window
  position are portable; no sounds or system notifications. The fixed-size
  retro layout scales to the work area; its window position is remembered.
- Approximate output and bounded AI temporary storage estimates appear in the
  activity log, together with available Windows output-drive space and a
  warning if it looks insufficient. Estimates are heuristic, not guarantees.
  Output names are collision-safe; originals are never overwritten.
- Previously saved output remains after cancellation. Work directories are
  removed on normal cancellation or failure; hard kills, crashes or file
  locks may leave temporary directories for manual cleanup.

## From 0.5.4

- Missing managed tools on desktop launch open a native confirmation dialog
  after the main window is visible. Nothing is downloaded before the user
  chooses Download now. The alternative is Install manually / later.
- The manual / later choice (also Esc or closing the dialog) is saved, so
  the prompt is not repeated automatically. Re-enable Ask to download missing
  tools to ask again on a future launch. This checkbox itself never downloads.
- Existing installations need no prompt when their core tools are installed.
  Old auto-download preferences no longer grant any download consent.
- Weekly background metadata checks are deferred while core tools are
  missing; manual Tools menu commands remain available.
- No change to the AI pipeline or random 10/20-second video tests.

## From 0.5.3

- Test 10 sec and Test 20 sec are available in the desktop and terminal
  interfaces. Both test the selected queue item using the selected processing
  options, at a newly randomized position.
- Each test's center is selected within the middle half of the source (25–75%),
  and the complete test is kept outside its first and last 10%.
  Very short videos use a shortened test (at most 80% of source duration).
  Unknown source duration produces a clear error rather than testing the opening.
- Fast input seeking and matching video/audio seek points; copied audio
  preroll is discarded. Media packet/frame boundaries may yield slightly
  different actual durations. The selected timestamp range appears in the
  log, and test length and source start time appear in the output filename.
- Legacy JSON jobs with sample:true still request a 10-second test. Set
  sample_seconds to 10 or 20 to choose a test duration explicitly; omit it
  with sample:false for a full encode.
- Weekly tool update reminders, seven days after the last check; manual
  tool checks/updates remain available through the Tools menu.
- Removed the redundant tools-only explanatory label from the main window.
  The external-tools menu, About and third-party licensing notices are retained.

## From 0.5.2

- Native File, Tools and Help menu bar, supporting mouse and keyboard navigation.
- File > Quit or the dedicated Quit button; while processing or installing
  tools, quitting requests confirmation and waits for safe cancellation.
- Tools > Check for tool updates and Install / update tools. These commands
  apply only to FFmpeg/FFprobe and Real-ESRGAN, not ReelScale itself.
  They are disabled while processing or another tool operation is underway.
- Help > About ReelScale displays the current version, icon, tool-only
  update scope and independent-product disclaimer.
- Help > Third-party notices opens the accompanying notices file.
- The existing app-wide Classic Retro theme and AI features are kept.
- Original project licensing was initially unspecified; 0.9.0 adds MIT for original components and preserves upstream license terms.

## From 0.5.1

- Unified silver-gray panels and group headings; paint notifications no
  longer depend on borrowing mutable processing state during control redraws.
- Classic beveled buttons and checkboxes with readable dark-gray disabled
  labels. Native keyboard navigation and button/check states are retained.
- Consistent disabled combo selection colors, white data fields, and navy
  headers/segmented progress. Theme changes are local to ReelScale.
- Reduced redundant control enable/disable calls during the progress timer.
- Original film-reel and teal upscaling-arrow icon embedded into both
  Windows executables, with seven sizes (16 through 256 pixels). The ICO and
  PNG are provided separately. The title bar/taskbar use the embedded icon.
- The 0.5.0 AI, tool management and video processing engine are unchanged.

Windows x64 executables are cross-compiled; actual Windows GUI and OS shutdown must be validated on a native Windows system. Automated tests do not invoke Windows shutdown.

## Install or update

1. Close any running ReelScale instance.
2. For a new installation, create or choose a dedicated ReelScale directory.
   For an update, choose your existing ReelScale directory and back up your data.
3. Extract the ZIP directly into that directory using **Extract All** (or your
   archive manager). Both executables and documentation are at the archive
   root; there is no additional enclosing ReelScale folder. Replace older
   program files when prompted.
4. Retain the existing **tools/**, **Data/** and **Output/** directories; these
   are not included in the archive. Remove obsolete legacy ReelScale.exe /
   ReelScale-Terminal.exe after backing them up. A fresh installation prompts
   before downloading missing tools.
5. Double-click **ReelScale-gui.exe** to launch, or use **ReelScale-terminal.exe**.
   Update old desktop shortcuts if needed.

## Tool installation and update reminders

- **Ask to download missing tools** is enabled by default. The desktop checks
  for FFmpeg, FFprobe, Real-ESRGAN and its required model files locally,
  and offers a dialog for missing managed tools. **Download now** installs
  only missing tools after consent. **Install manually / later** declines,
  remembers the choice, and leaves downloads available via Tools >
  Install / update tools. Esc or closing the dialog also declines.
  No admin privileges, PowerShell, system installation or PATH changes.
- Manual placement (using the upstream releases linked below):
  - tools/ffmpeg/ffmpeg.exe and tools/ffmpeg/ffprobe.exe
  - tools/realesrgan/realesrgan-ncnn-vulkan.exe and its models/ folder
  - Retain all required runtime DLLs and associated license notices.
  - Restart the app after manually installing tools or select Check for
    tool updates to refresh version information.
- First-time download is approximately 165 MB at the releases verified
  on 2026-12-25. Allow at least 500 MB of temporary/free space for fresh
  installation and more for old-version backups. Download sizes may change.
- **Weekly tool update reminders** (off by default on fresh profiles) checks upstream release metadata every seven days (at launch or while idle)
  when due, provided the core tools are installed. No automatic installer
  is invoked by an update reminder. The tool versions and
  available update notice appear in the External tools panel. Reminders
  never automatically replace working tools. Uncheck this option to
  disable periodic checks; the manual buttons remain available.
- **Tools > Check for tool updates** refreshes latest FFmpeg/FFprobe and Real-ESRGAN information. It does not check ReelScale releases.
- **Tools > Install / update tools** downloads missing components or updates outdated
  tools on confirmation. Unknown manual versions can be adopted by a
  confirmed update. Existing directories are backed up to tools/backups/
  under unique names. Environment-variable tool overrides are not replaced.
- Live download progress appears in the standard progress bars, plus an
  activity log. Cancel stops downloads/extraction safely; verified and
  completed installations remain. Updates are not started while a video
  is processing. If network access is unavailable, existing tools still
  work; retry the manual action later.
- Preferences/check results: Data/tool-manager.json. Existing processing
  settings stay in Data/settings-rust.json. Both live beside the executable.
- The installer uses WinHTTP with certificate validation and HTTPS-only
  redirects. FFmpeg Essentials is downloaded from the official Gyan build
  mirror with its published SHA-256 (Gyan release URL fallback):
  https://www.gyan.dev/ffmpeg/builds/
  https://github.com/GyanD/codexffmpeg/releases
- Real-ESRGAN portable NCNN Vulkan releases are checked in the upstream repo:
  https://github.com/xinntao/Real-ESRGAN/releases
  The official 20220424 Windows archive (v0.2.5.0) has a known archive hash
  pinned to the upstream bytes verified during development. A newer
  compatible Windows release is identified by its dated asset name; a
  publisher-provided SHA-256 digest is required before it can be installed.
  If a newer release has no digest, an update reminder is shown and it
  must be installed manually. Missing AI tools can still use the verified
  baseline. Only necessary executables, models, supporting runtime DLLs
  and notices are extracted; sample media and unrelated files are skipped.
- Archive paths, total sizes, expected Windows x64 executable headers and
  required models are checked before staging is promoted. Failed promotion
  attempts restore the previous directory. If interrupted by a process
  crash during promotion, backups remain in tools/backups/.
- The updater checks engine releases only. ReelScale itself has no public
  release feed configured, so it does not self-update.

## Desktop workflow

- Add videos with the Add videos button or by dragging files into the window.
  Select a queue item to remove it or run a random middle test.
- Use the Video tab for resolution, codec, encoder, quality, FPS and container.
  Select audio in the Audio tab, and processing mode, model, tile size,
  denoise and sharpen in AI Filters.
  Select Same as source for resolution and audio to keep both where supported.
- Choose the Save in folder and test duration (5–60 seconds), then Test sample or Start queue.
  Check the selected and active/resolved encoder below the settings tabs.
- Both video and queue progress, elapsed time, ETA, processing FPS, frame
  counts and logs are displayed during operation.
- Cancel safely, or close the window and confirm cancellation. Completed
  files are retained and incomplete files are removed by the existing engine.
- The processing engine runs on a background thread. The desktop UI updates
  individual controls only when their displayed values change, rather than
  clearing and repainting a terminal. The old terminal renderer is retained
  for optional keyboard use via --terminal.
- A visible tools indicator shows if FFmpeg/FFprobe and Real-ESRGAN are
  present. Settings remain portable in Data/settings-rust.json.

## Advanced AI engines (new in 0.5.0)

Choose a mode and AI backend independently of the video encoder. Start with
a short **Test sample**. All advanced engines are optional and installed on first use
after confirmation in the GUI, or explicit --allow-advanced-downloads with --job. Once installed they work offline. Results vary with source quality.

| Mode | Main use | AI backend |
| --- | --- | --- |
| AI Movie / Anime | Real-ESRGAN single-frame enhancement | NCNN Vulkan |
| AI BSRGAN | Old, blurred or compressed footage; x2/x4 tiled restoration | Auto, CPU, DirectML, CUDA, TensorRT |
| AI RealBasicVSR | Temporal restoration of neighboring movie frames; x4 | Auto/CPU, CUDA |
| Fast | Standard resizing and optional filtering | No AI unless RIFE selected |

RIFE 2x in FPS works with any mode. The upstream RIFE 4.6 NCNN engine
interpolates frames (Vulkan by default, CPU when selected). It doubles the
source average frame rate and keeps duration for constant-rate sources.
No automatic scene-cut detector or variable-rate preservation is implemented.
Interpolation can produce artifacts around fast movement and scene cuts.

RealBasicVSR uses the original pretrained OpenMMLab model architecture in
PyTorch. Bounded, overlapping groups of frames and optional spatial tiles
limit memory, but may introduce discontinuities. Auto selects CPU; select
CUDA on a compatible NVIDIA GPU. DirectML and TensorRT are not supported
by this mode.

BSRGAN uses x2/x4 ONNX models converted by the darktable AI project.
Auto requests DirectML on Windows, with CPU fallback. Explicit GPU modes
require the provider to initialize. CUDA and TensorRT require compatible
drivers, CUDA/cuDNN and (for TensorRT) TensorRT runtime libraries installed
separately. Windows GPU providers have not been runtime-qualified.
Neither AI backend nor encoder choice guarantees GPU operation.

Same as source resolution allows restoration without enlarging output;
the AI model still runs internally and scales back. Same as source audio
stream-copies original audio where supported.

### Optional downloads and storage

- RIFE: ~432 MB Windows release, extracts only necessary v4.6 files.
- BSRGAN: ~124 MB model archive.
- RealBasicVSR: ~149 MB weights.
- uv installs local Python 3.11 and packages into tools/advanced/.
  CPU and DirectML profiles can require hundreds of MB or more; CUDA
  profiles can require several GB. Allow extra space for downloads and caches.
- Optional models and engines are pinned to verified release hashes.
  Official Python wheel indexes are used, with transitive wheel versions
  resolved at install time. The weekly update reminder checks FFmpeg
  and Real-ESRGAN only; optional engines require a new ReelScale release.
- Upstream: https://github.com/nihui/rife-ncnn-vulkan ,
  https://github.com/darktable-org/darktable-ai ,
  https://github.com/ckkelvinchan/RealBasicVSR ,
  https://github.com/open-mmlab/mmagic ,
  https://onnxruntime.ai/ and https://github.com/astral-sh/uv .
- The embedded RealBasicVSR adaptation carries the Apache 2.0 license
  from MMagic (advanced/MMAGIC-LICENSE.txt). Other engines, weights and
  runtime packages are separately downloaded under their upstream licenses.
  Check their licenses before redistribution.

## Features

- Standard Lanczos resizing, optional Fast-mode denoising, optional sharpening.
- Real-ESRGAN AI Movie (general x4) and AI Anime (anime x2/x3/x4).
  AI runs in batches of up to eight PNG frames with bounded pipe storage.
  The whole movie is not extracted at once. Full-length AI processing can
  take many hours; test a sample first. Single-frame AI can flicker.
- Same as source resolution, 720p, 1080p, 1440p, 4K presets.
  Source resolution retains original raster and pixel aspect ratio in
  displayed orientation; portrait rotation may swap width and height.
  Other presets fit within their bounding dimensions, with no stretching.
  Odd-sided source dimensions cannot be exact with the 4:2:0 profile.
- H.264 / H.265, CPU, NVIDIA NVENC, AMD AMF, Intel QSV, Auto.
  Auto probes candidate encoders, choosing a usable one. Hardware choice
  is for video encoding, not AI model inference. If a later video fails on
  a GPU, change to CPU and retry.
- Original, 24/25/30/50/60 FPS, or RIFE 2x. Fast/Original preserves source timestamps;
  AI/Original uses source average FPS as CFR. Fixed FPS duplicates/drops
  frames, not interpolation, unless RIFE 2x is selected. For VFR and strict A/V timing,
  use Fast.
- Same as source audio stream-copies all original audio tracks (no
  re-encoding) and checks track count, codec, sample rate, channels.
  AAC 192 kbps is optional; MKV is recommended for maximum compatibility.
  Unsupported MP4 subtitle streams are skipped and logged; compatible
  text subtitle streams convert to mov_text. MKV copies audio/subtitles
  and attachments as supported. Advanced metadata is not guaranteed.
- Live individual video and queue progress, estimated remaining time,
  processed frames and processing FPS. Progress events are sent in memory,
  so there is no status.json reader/writer file-lock conflict. Queue
  progress weights each file equally; failed files are counted as processed.
  A file reaches 100% only after output verification and successful saving.
- Safe cancellation stops child processes; partial files are removed
  and completed files retained. Output filenames are not overwritten.
- Portable settings in Data/settings-rust.json; per-run logs under Data.
  Can import previous ReelScale PowerShell settings if present, without
  changing the older settings file. Default output is the adjacent Output
  folder. Put the app folder on a writable disk.

## Limitations

This executable is unsigned. Windows security/organization
policy may prevent launching unsigned executables; do not disable protection.
Windows 10/11 x64 is the supported target. The app uses SDR, 8-bit YUV 4:2:0;
PQ/HLG HDR is detected and rejected to avoid incorrect colors. It does not
support DRM bypass or download media. Real-ESRGAN requires compatible Vulkan
drivers/GPU. AI inference itself is not reimplemented in Rust.

## CLI

ReelScale-gui.exe --terminal
ReelScale-gui.exe --version
ReelScale-gui.exe --doctor
ReelScale-gui.exe --check-tools
ReelScale-gui.exe --install-tools
ReelScale-gui.exe --update-tools
ReelScale-gui.exe --job job.json

The GUI executable attaches to its parent console for CLI options. For
automated batch use, use the separate optional ReelScale-terminal.exe
console build, which also opens the previous terminal UI when run without
arguments. Both builds use the same settings and tools.

The tool CLI commands can also be run on ReelScale-terminal.exe for
check, missing-engine installation and confirmed-by-command updates.
The terminal UI itself does not auto-download on launch.

The last command runs headless and emits newline-delimited JSON events to
stdout. A Ctrl+C requests cancellation. Exit codes: 0 all succeeded,
1 one or more failures or fatal configuration error, 2 invalid arguments,
130 cancelled. Example job JSON in the source distribution. In headless
mode the env vars REELSCALE_FFMPEG, REELSCALE_FFPROBE, REELSCALE_AI can be
used to point at local alternative executables.

## Build and validation

Rust 1.101.0, Cargo, the Windows GNU target and MinGW-w64 GCC 14 were
used for this portable x64 cross-build. Dependencies are locked.
The build also requires the Windows resource compiler (MinGW windres,
or rc.exe for MSVC). Set WINDRES or RC to override its path.
The source ships with the generated assets; Pillow is only needed to
regenerate the ICO and PNG using assets/create_icon.py.

    cargo build --release --locked --target x86_64-pc-windows-gnu
    cargo build --release --locked --target x86_64-pc-windows-gnu --features console-subsystem
    cargo test --locked

Rename the first executable to ReelScale-gui.exe; the second builds the
optional console version (ReelScale-terminal.exe). The engine also builds
on Linux. The Linux terminal UI uses a textual path prompt.

0.8.0 adds encoder-family/codec mapping and selected, resolved, active, last-used and last-attempted status tests. All 24 Rust tests passed on Linux; synthetic source videos were successfully encoded with Auto H264 and explicit CPU H265, and encoder lifecycle reports were checked. The Windows executables were cross-compiled but the native GUI and hardware encoders were not runtime-tested on Windows.

0.7.0 tests all 1–60 second sample durations and bounds, all 12 style/palette combinations for readable text contrast, and interface preference defaults and serialization. 0.6.0 added tests for shutdown eligibility and cancellation, local-only job consent, resource settings and argument generation. Fifteen Rust tests were run on Linux in 0.5.4, including source geometry,
version comparison, release URL validation, ZIP path allowlisting, and
transactional rollback. The previous engine release also verified the real
FFmpeg Essentials 9.1 and Real-ESRGAN 20220424 Windows archives. The FFmpeg published checksum
and the pinned AI checksum matched the retrieved archives. Test extraction
skipped sample media and validated x64 PE headers and required AI models.
In 0.5.0 both pretrained restoration models were exercised on Linux CPU
and each saved a two-frame MP4 through the real engine. Fast and both
restoration outputs preserved the sample's 64x64 raster, two frames,
duration and SHA-256 hash of the stream-copied AAC packets. Actual upstream
RIFE 4.6 CPU inference doubled a six-frame 3 FPS video to twelve frames
at 6 FPS, retaining 2-second duration and identical audio stream hash.
These tiny synthetic samples establish basic integration, not full-length
quality or performance. In 0.5.3, real FFmpeg on Linux processed synthetic
video with 10- and 20-second random middle cuts, repeated tests, a short
source, legacy sample JSON, full-length export, and AAC re-encoding.
Source and output packet hashes matched at the selected seek points
for copied audio, and visual frame comparison matched the selected
positions rather than the opening. The AI frame pipeline was tested
with a test-only identity frame processor (not real GPU inference),
including 10- and 20-second cuts. New tests covered middle-selection
bounds, legacy/new job options, and the seven-day reminder boundary. 0.5.4 additionally tested the startup decision, persistence of the manual choice, and legacy auto-download settings migration.

Actual Windows GUI, OS shutdown execution, first-use optional runtime installation, WinHTTP runtime behavior and GPU inference/encoding
have not been runtime-tested on a native Windows machine in this Linux
build environment. Run a sample test before a full movie.
