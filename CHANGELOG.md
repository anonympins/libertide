# Changelog - Libertide

All notable changes to this project will be documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),

## [1.0.1] - 2026-12-20

### 🖼️ Image manipulation and Photos protocol integration (`app_ui.rs`, `fs_util.rs`)
- **Full in-memory image processing engine (`fs_util.rs`)**:
  - Added `adjust_image_properties_full`, `rotate_image_file`, and `flip_image_file` supporting brightness, contrast, unsharp mask sharpening (with configurable refinement threshold), grayscale conversion, rotation (90°, 180°, 270°), and horizontal/vertical flipping.
  - Native `ms-photos:` and `msphotos:` protocol execution via `explorer.exe` without spawning intrusive console windows, enabling instant display inside the Windows Photos viewer.
  - Cache management with persistent tracking of the active attached image path (`set_last_attached_image_path`, `get_last_attached_image_path`).
- **Interactive image preview and quick-action toolbar (`app_ui.rs`)**:
  - In-chat image thumbnail rendering with BGRA-to-RGBA conversion, alpha fixing, and dedicated texture caching (`CHAT_IMAGE_CACHE`, `invalidate_chat_image_cache`).
  - Embedded quick action buttons on previewed images: one-click launch in Photos (`ms-photos:viewer?fileName=...`), sharpen (`✨`), contrast (`🌓`), grayscale (`⬛`), rotate (`🔄`), and mirror flip (`🪞`).
  - Automatic minimization of the Libertide overlay upon opening external photos to ensure an unobstructed view.

### 🎯 ClickOrNavigate tag and screen navigation delegation (`local_llm.rs`)
- **Introduction of the `CommandTag::ClickOrNavigate` tag**:
  - Dedicated support to prioritize clicks and interface control actions over basic application launches or cleanup routines.
  - Automatic delegation to the screen navigation planner (`plan_screen_navigation`) whenever the user intent involves interacting with on-screen elements.


### ⚡ 100% CPU compatibility mode and in-memory pre-warming (`local_llm.rs`, `main.rs`, `rust-windows.yml`, `Cargo.toml`)
- **100% CPU execution without GPU/Vulkan calls**:
  - Introduction of the `compat` feature and proactive `is_compat_mode` detection, neutralizing VRAM layer allocations (`0` GPU layers requested) and bypassing graphics drivers (`DISABLE_GPU=1`, `CUDA_VISIBLE_DEVICES="-1"`, `GGML_VULKAN_DEVICE="-1"`).
  - Resolution of native access violations (`0xc0000005`, Windows event errors 1000 and 1005) on legacy or unsupported GPU hardware.
  - Setup of an unhandled exception handler (`install_gpu_crash_watchdog`) automatically recording `COMPAT=true` in the profile to fall back to CPU mode on reboot upon driver failure.
- **Early pre-warming of the CPU model (`warmup_cpu`)**:
  - Background execution of a pre-warming pass on boot to physically page GGUF model tensors into RAM and instantiate GGML computation graphs, eliminating page faults and latency during the first user request.
  - Dynamic CPU parallelism tuning on multi-core processors.

### 🖱️ Dynamic pointer size adjustment (`commands.rs`, `local_llm.rs`)
- **Mouse accessibility control**:
  - Added `set_cursor_size` action (`up`, `down`, `min`, `max`, `reset`) to instantly enlarge or shrink the Windows system cursor without relying on third-party scripts.
  - Added `cursor_settings` accessibility shortcut to directly open the system mouse pointer settings panel.

### 🎨 Default visual ergonomics and emerald theme (`main.rs`, `theme.rs`)
- **Initial visual comfort enhancement**:
  - Default zoom factor and font scale adjusted to 135% (`1.35`) to ensure optimal readability right out of the box.
  - Harmonized default contrast levels tailored around the emerald green theme.

### 💻 Semantic resolution of installed applications (`app_resolver.rs`, `local_llm.rs`)
- **Automated discovery and context injection**:
  - Integration of the `app_resolver` module, enumerating installed software (Windows registry, Start Menu shortcuts, UWP apps, and system PATH) alongside their functional keywords and descriptions.
  - Direct injection of the discovered application list into the LLM system prompt, allowing the agent to infer and launch the appropriate executable according to user needs (music, image editing, calculator, screenshot, note-taking, etc.) without relying on hardcoded paths.

## [1.0.0] - 2026-12-19

### 📦 Vulkan and DirectML dynamic libraries packaging (`rust-windows.yml`, `Cargo.toml`)
- **Full hardware dependencies distribution on Windows**:
  - Explicit activation of the `directml` feature for `ort` in `Cargo.toml` under Windows targets.
  - Automated CI packaging in `rust-windows.yml`: systematic inclusion of `DirectML.dll`, `onnxruntime*.dll`, `vulkan-1.dll` (from the Vulkan SDK), and Sherpa runtime binaries into the final release zip bundle.

### 🏛️ Hospital domotics with BACnet and Matter integration (`home_automation.rs`, `commands.rs`, `local_llm.rs`, `types.rs`)
- **Native building automation and healthcare protocols**:
  - Integrated native UDP BACnet/IP client (`NativeBacnetClient`) over standard port 47808 with binary and analog object controls, including priority 1 (Life Safety) for emergency nurse calls.
  - Standalone local Matter controller (`NativeMatterController`) operating over port 5540 for direct cluster management (lighting, window coverings, thermostats) without cloud bridges.
  - Added `AgentAction::HomeControl` multi-protocol routing (KNX, BACnet, Matter, Home Assistant) and the `home_scene` command with hospital emergency protocol execution (`execute_hospital_emergency_scene`).

### 🫁 Ventilator assist for tracheotomy and audio barge-in (`audio.rs`, `agent_backend.rs`)
- **Ventilator adaptation and double-talk detection**:
  - Added ventilatory assistance mode (`VENTILATOR_ASSIST_MODE`) extending VAD silence tolerance to 1,450 ms to accommodate inspiratory pauses for tracheotomized or mechanically ventilated individuals.
  - Enhanced Acoustic Echo Cancellation (AEC) with instant voice barge-in interrupting speech output as soon as user voice activity is detected during playback.

### ↩️ Undo and redo delegation to LLM (`action_history.rs`, `commands.rs`, `local_llm.rs`)
- **Intelligent history and draft management**:
  - Added `undo_time_window` (relative rollback across duration intervals or step counts) and `restore_draft` (automatic recovery of pre-modified text).
  - Integrated pre-emptive draft snapshots (`save_draft_snapshot`) before field replacement to ensure a safe conversational rollback boundary.

### 🧠 Direct question answering prioritization by LLM (`agent_backend.rs`, `local_llm.rs`)
- **Conversational intent prioritization**:
  - Isolated knowledge queries, general dialogue, and mic checks (`CommandTag::KnowledgeAndQuestions`, `CommandTag::GeneralChitChat`) from ambient screen summaries, ensuring background code editors or desktops are never described when a direct answer is expected.
  - Prioritized previously synthesized conversational history to finalize responses in a single turn (`nextPass: false`, `actions: []`).

### 🪟 Smooth floating windows close animation (`floating_window.rs`)
- **Smooth interface transitions**:
  - Implemented progressive close animations (`request_close`, `close_anim`) featuring upward vertical translation and opacity fade-out across Markdown cards, forms, and data tables.

### 🏥 Kiosk mode i18n and ergotherapy reports (`fs_util.rs`, `app_settings.rs`)
- **Healthcare facility security**:
  - Full localization support for caregiver PIN unlock prompts in kiosk mode (`kiosk.*`).
  - Local generation and standalone vector PDF export for occupational therapy and autonomy assessments (`export_ergonomy_report_pdf`).

### 🧹 Interface cleanup and automation reliability (`app_ui.rs`, `automation.rs`)
- **Visual clarity and stability**:
  - Removed redundant manual update button from the top navigation bar in favor of unobtrusive background check notifications.
  - Reverted tab selection automation regressions and reinforced window focus restoration.

## [0.9.9] - 2026-12-12

### 🔒 Fully secured profile encryption and secret vault (`fs_util.rs`, `app_settings.rs`)
- **Pure-Rust AES-256-GCM profile vault (`profile.vault`)**:
  - Enforced zero-plain-text storage by fully eliminating plain-text credentials from `.env` and disk files.
  - Upgraded cryptographic routines using `aes-gcm` and PBKDF2-HMAC-SHA256 with 10,000 key derivation rounds and authenticated encryption (AAD tag verification).
  - Seamless transparent credential migration into the secure vault with automatic `.env` sanitization and OS keyring synchronization.

### 🛡️ Secured system commands and richer analytical reporting (`commands.rs`, `local_llm.rs`)
- **Hardened vectorized command execution (`execute_vectorized_command`)**:
  - Enforced strict command tokenizer blocking shell chaining operators (`&`, `&&`, `|`, `||`, `;`), command substitutions, redirection characters (`<`, `>`), and unauthorized subshell escapes across Windows, macOS, and Linux.
  - Integrated direct error reporting and granular exit code inspections.
- **Richer analytical context and non-redundant passes**:
  - Enhanced deep screen and document analysis prompts requiring substantive, multi-sentence factual reports rather than truncated or telegraphic narration.
  - Strict single-pass terminal rules for complete document summaries and window descriptions, forbidding empty narration passes and premature loop terminations.
  - Direct re-injection of batch HTTP response payloads, latencies, and process outputs into subsequent reasoning steps.

### 🎨 Expanded visual themes and high-contrast palettes (`theme.rs`, `app_settings.rs`)
- **New accessible color themes**:
  - Added `ArcadeRetro` (vibrant neon and fuchsia arcade aesthetic), `GivrePolaire` (glacier arctic blue with soothing contrast), `SolaireCrepuscule` (warm sunset orange and coral), and `PhosphoreTerminal` (high-visibility cathode-ray phosphor green).
  - Full localization support for theme display names and accessibility descriptions across all 9 supported languages.

### 🗣️ Contextual voice labeling and speech prosody (`tts.rs`, `app_settings.rs`, `local_llm.rs`)
- **Accessibility focus narration (`narrate_focused_widget`)**:
  - Real-time auditory announcements upon widget focus events, enunciating control roles, interactive states (checked, unchecked, sliders), and button hints for screenless navigation.
  - Refined prosodic punctuation pauses for smoother local model streaming narration without clipped syllables or trailing character dropping.

### 📋 Embedded in-app changelog and issues viewer (`app_settings.rs`, `floating_window.rs`, `updater.rs`)
- **Interactive changelog and bug reporting modal**:
- Integrated asynchronous GitHub changelog retrieval displaying real-time release history directly within floating Markdown cards.
- Added direct GitHub repository and issue tracker navigation buttons in the Credits and Settings views.

### ⚡ Automated batch processing and load testing (`commands.rs`, `local_llm.rs`, `types.rs`)
- **Standardized CLI tooling and batch HTTP execution (`AgentAction::BatchHttpRequest`, `AgentAction::RunBatchCommands`)**:
  - Fixed Windows ping syntax enforcement (`-n` instead of `-c`) inside the LLM prompt rules to prevent administrative routing compartment errors.
  - Native latency and throughput benchmark summaries rendered in dedicated floating HUD tables with percentiles (min, avg, max).

## [0.9.8] - 2026-12-11

### 🗃️ Workspace layouts and unconstrained context windows (`fs_util.rs`, `commands.rs`, `local_llm.rs`, `app_settings.rs`, `types.rs`)
- **Workspace layout snapshots and restoration (`SavedWorkspace`, `SavedWindowEntry`)**:
  - Added multi-window workspace capture (`capture_current_workspace`), snapshotting window positions, normal rectangles (`WINDOWPLACEMENT`), minimized/maximized states, active document names, and process paths into `workspaces.json`.
  - Complete workspace restoration engine (`restore_workspace_layout_entry`) applying saved geometries, restoring window placements, and resuming active live subtitle loopbacks.
  - Autonomous actions `save_workspace_layout` and `restore_workspace_layout` integrated into the conversational LLM reasoning loop with dedicated `CommandTag::WorkspaceLayoutManagement` routing.
  - Workspace management interface in the Profiles settings tab allowing one-click saving, listing, restoring, and deleting of desktop workspaces.
- **Removal of artificial token limits and expanded context windows**:
  - Lifted input and generation token limitations across local GGUF models, expanding default context windows up to 8,192 tokens (configurable up to 16,384 via `LLAMA_CTX_SIZE`).
  - Adaptive context budgeting calculating available token limits dynamically from the active model capacity, ensuring full document and screen analysis without artificial truncation.

### 📝 Application logging and crash diagnostic system (`logger.rs`, `main.rs`)
- **Unified runtime logging to `libertide.log` (`init_file_logger`)**:
  - Implemented low-level process output redirection capturing standard output and standard error across both Rust (`println!`, `eprintln!`) and low-level C CRT runtime streams (`__acrt_iob_func`, `_open_osfhandle`, `_dup2`).
  - Cross-platform support using asynchronous worker threads: Win32 anonymous pipes on Windows and POSIX `pipe` / `dup2` on Unix/Linux/macOS.
  - Automatic console code page configuration to UTF-8 (`SetConsoleOutputCP(65001)`).
- **Dedicated panic hook and diagnostics**:
  - Installed panic hook intercepting fatal runtime crashes and logging detailed crash information directly into `libertide.log` prior to process exit.

### ℹ️ Credits tab and extended internationalization (`app_settings.rs`, `theme.rs`, `locales/`)
- **Dedicated credits and attribution tab (`SettingsTab::Credits`)**:
  - Added an interactive Credits tab in the settings modal showcasing the application version, developer attribution (`anonympins`), and direct links to the GitHub repository.
  - Technological stack breakdown recognizing Rust, ONNX Runtime, ARASAAC, Lab Streaming Layer, L2CS-Net, and Sherpa-ONNX.
  - Built-in log viewer launcher copying the active log file to a temporary viewer file and opening it in the default text editor.
- **Settings translations and accessibility enhancements**:
  - Added full translation coverage for credits, log inspection, and workspace management across all 9 supported languages.

### 🔄 Integrated GitHub release updater and hot-swap binary deployment (`updater.rs`, `app_ui.rs`, `main.rs`)
- **Automated GitHub release checks and asset download (`fetch_latest_release`, `download_update_asset`)**:
  - Integrated background release checker communicating with the GitHub Releases API (`https://api.github.com/repos/.../releases/latest`) using `ureq`.
  - Asynchronous asset download pipeline providing real-time download speed in MB/s, transferred size, and visual progress bar updates (`AgentEvent::DownloadProgress`).
- **Hot-swap binary installation (`apply_update_from_file`)**:
  - Atomic binary replacement handling Windows NTFS file execution locks via `.exe.old` renaming and restoring on error.
  - Sets proper executable permissions (`0o755`) on Unix platforms.
  - Manual update button available directly in the overlay header bar and interactive prompt dialogs proposing immediate installation.

## [0.9.7] - 2026-12-10

### 🎙️ Microphone barge-in and speech interruption (`main.rs`, `audio.rs`)
- **Instant speech preemption**:
  - Speaking into the microphone or manually engaging voice input now immediately interrupts ongoing text-to-speech narration, ensuring real-time conversational turnaround without audio overlap.
  - Synchronized AEC (Acoustic Echo Cancellation) double-talk detection (`barge_in_detected`) with audio playback flushing to enable natural voice interruption during agent speech.

### 🧠 Multiple responses and local LLM search optimization (`agent_backend.rs`, `local_llm.rs`)
- **Multi-pass execution and loop-free search**:
  - Enhanced multi-turn reasoning and response streaming across consecutive passes, improving stability when handling compound actions and follow-up prompts.
  - Refined web search query cleaning (`clean_search_query_intent`) to strip out conversational filler phrases and prevent redundant `navigate_to_url` loops when search results are already displayed.

### 🧭 Intent icons and real-time acknowledgment (`local_llm.rs`, `agent_backend.rs`)
- **Visual category badges and feedback**:
  - Assigned dedicated visual icons (`CommandTag::icon`) and human-readable feedback labels (`CommandTag::acknowledgment_label`) to each categorized interaction intent.
  - Dispatches an immediate silent status acknowledgment upon intent detection, informing the user of the ongoing task before full model inference completes.

### ⚡ Fast intent classification engine (`intent.rs`, `local_llm.rs`)
- **Zero-latency heuristic routing (`classify_fast_intent_tags`)**:
  - Integrated high-speed intent routing backed by localized keyword dictionaries, resolving common commands (media control, volume adjustments, system shortcuts, emergency stop) with zero inference latency.
  - Bypasses unnecessary model token generation when deterministic user patterns are matched.

### 🔊 Audio restoration on application exit (`main.rs`, `ui.rs`)
- **Clean ducking teardown on exit**:
  - Enforced immediate release of background audio attenuation (`release_audio_duck_immediate`) inside `OverlayApp::on_exit`.
  - Guarantees that third-party media players, browsers, and desktop audio streams are smoothly restored to 100% volume when Libertide terminates.

### 🪟 Window minimization on escape (`main.rs`)
- **Resilient window minimize handling**:
  - Pressing Escape while in emergency stop or dialog states now cleanly minimizes the overlay window (`egui::ViewportCommand::Minimized(true)`).
  - Prevents the overlay from trapping user focus or obstructing the desktop workspace when dismissing active operations.

## [0.9.6] - 2026-12-09

### 🎙️⚡ Subtitle latency and speaker diarization stability (`audio.rs`)
- **Sentence-aware speaker stability (`identify_speaker_conditioned`)**:
  - Enforced conditional profile creation: ongoing speculative audio segments cannot create spurious new speaker profiles mid-sentence, preventing speaker ID flickering during live continuous dialogue.
  - Profiles are only finalized and adapted upon detecting grammatical sentence terminators (`.`, `!`, `?`, `…`) or at final buffer commits.
- **Sub-80 ms speculative sliding window**:
  - Fine-tuned speculative window evaluation to 75 ms intervals with task coalescing, keeping system audio loopback captioning lag imperceptible while maintaining diarization fidelity.

### 🧠⚡ EEG and BCI signal settings with multi-channel routing (`keyboard_hook.rs`, `app_settings.rs`)
- **Per-channel BCI signal routing and calibration**:
  - Configurable support for up to 8 independent Lab Streaming Layer (LSL) channels with dedicated signal modes: voluntary muscle contraction (`BciSignalType::Emg`) and intentional blinks (`BciSignalType::EogBlink`).
  - Real-time biquad IIR filtering (20–450 Hz Butterworth bandpass + 50/60 Hz notch filters) paired with dynamic RMS threshold adjustment and refractory window settings to eliminate false positives from involuntary micro-twitches.
  - Dedicated temporal window filtering (`min_ms` to `max_ms`) isolating voluntary sustained blinks from natural corneal reflex closures.

### 👁️🎯 VLM visual navigation and subgoal decomposition (`local_llm.rs`, `agent_backend.rs`, `ocr.rs`)
- **Visual navigation planning on non-accessible interfaces (`query_vlm_visual_navigation_plan`)**:
  - Automatic decomposition of user goals into ordered subgoals with normalized screen coordinates (0..1000) for GUI targets lacking accessibility tree nodes (HTML5/WebGL canvas, Flutter views, games, remote desktop sessions).
  - Dedicated `click_coordinates` actions returning structured JSON with visual target labels and subgoal descriptions.

### 🏠🗣️ Home Assistant device discovery and LLM voice routing (`home_automation.rs`, `local_llm.rs`)
- **Dynamic entity harvesting and context injection (`get_installed_entities`, `get_installed_entities_prompt_context`)**:
  - Automatic discovery and cached enumeration of controllable Home Assistant entities (`light`, `cover`, `switch`, `climate`, `fan`, `button`, `scene`) via `/api/states`.
  - Direct injection of actual hardware entity IDs and localized friendly names into the LLM system prompt, enabling zero-shot voice commands for appliances without hardcoded string matching.
  - Multilingual domain and service normalization supporting natural phrasing across all 9 supported locales.

### 🧭🌐 Optimized webpage navigation and context pruning for local models (`local_llm.rs`, `screen_summary.rs`)
- **Loop-free webpage exploration and search deduplication**:
- Enhanced intent classification for `CommandTag::WebpageAnalysis` and `CommandTag::NavigateInWebpage` preventing redundant `navigate_to_url` loops when already on the search results or target domain.
- Prioritized active window DOM text extraction, filtering out background application trees and reserving up to 85% of the token context for web documents and attached source code.

### 🔀⌨️ Accessible tab navigation and subwindow keyboard focus (`app_ui.rs`, `app_switch.rs`, `commands.rs`)
- **Direct subwindow keyboard navigation in hover mode**:
  - Enabled clean, conflict-free keyboard navigation (`Tab` / `Shift+Tab`, arrows, `Enter`, `Escape`) inside Libertide floating cards and communication boards without losing hover mode state.
  - Added browser tab navigation enhancements and immediate focus isolation when switching between active viewports.

## [0.9.5] - 2026-12-07

### 🌐⚡ Direct URL Web Navigation & Fast Heuristic Intent Routing (`local_llm.rs`, `commands.rs`, `automation.rs`)
- **Priority URL & Web Intent Routing (`fast_classify_intent`, `clean_search_query_intent`)**:
  - Instant zero-latency heuristic detection of domain extensions (`.com`, `.fr`, `.org`, `www.`) and protocols (`http://`, `https://`) in user queries, bypassing the full LLM intent classifier.
  - **Loop-Free Direct URL Execution**: Explicit URLs or direct site navigation orders instantly trigger `navigate_to_url` opening a new tab (`target: "new_tab"`), strictly preventing redundant Google search loops or passive screen commentary passes.
  - Omission of superfluous screen captures and heavy UIA tree dumps during pure URL navigation commands (`is_pure_url_nav`).

### 🧠🌊 Pure Token Stream UTF-8 Decoding & Optimized File Analysis (`local_llm.rs`)
- **Multi-Byte UTF-8 Token Stream Buffering (`decode_utf8_buffer`, `flush_utf8_buffer`)**:
  - Integrated byte-accumulation stream buffering that resolves multi-byte UTF-8 split character boundaries across raw token pieces emitted by `llama-cpp-2`, eliminating encoding corruption and replacement characters (``).
  - Guaranteed clean pipeline flushing on generation completion via `flush_utf8_buffer`, ensuring zero dropped trailing characters.
- **Isolated Document & Source Code Analysis (`filter_document_analysis_query`, `strip_ocr_analysis_elements`)**:
  - Automatic scrubbing of ambient screen contexts, background UIA controls, and visual OCR elements whenever analyzing attached documents, codebases, or project folders (`CommandTag::DocumentAndFileAnalysis`).
  - Dedicates up to 85% of the local model's token context window strictly to extracted source content (PDFs, source code files, project trees).

### 📁💻 Recursive Directory & Codebase Ingestion (`fs_util.rs`, `app_ui.rs`, `local_llm.rs`)
- **Native Directory Picker & Structured Project Summarizer (`pick_folder_dialog`, `read_folder_summary_and_files`)**:
  - Added dedicated folder selection modal support (`📁`) in the main dock for ingesting complete code repositories and research directories.
  - Bounded recursive traversal (maximum depth 4) automatically pruning noisy build artifacts and cache folders (`.git`, `node_modules`, `target`, `build`, `.venv`, etc.) and oversized/minified files.
  - Hierarchical tree generation coupled with Markdown syntax blocks for programming files (`.rs`, `.py`, `.js`, `.ts`, `.json`, `.toml`, etc.) budgeted up to 35,000 characters.

### 📜🎯 Universal UI Automation Scroll & Hover Navigation (`ui.rs`, `commands.rs`, `app_switch.rs`)
- **Robust Scroll Container Resolution & Wheel Event Dispatch (`scroll_largest_content_in_window`)**:
  - Automatically identifies the largest scrollable viewport in the active window via `IUIAutomationScrollPattern` (with incremental view adjustments).
  - Dispatches targeted `WM_MOUSEWHEEL` messages via Win32 `PostMessageW` directly to the window control beneath the scroll area center, with physical `mouse_event` fallback.
  - **Keyboard Directional Scrolling in Hover Mode**: Universal handling of `Up`/`Down` and `PageUp`/`PageDown` keys to scroll the primary viewport (`scroll_main_content`) without stealing focus or disrupting assistive switch navigation.

### 🎨🎛️ Horizontally Scrollable Action Dock & Integrated Mini-Equalizer (`app_ui.rs`)
- **Adaptive Horizontal Action Dock (`egui::ScrollArea::horizontal`)**:
  - Integrated smooth horizontal scrolling for the bottom row of action controls (Analyze, Mic, Subtitles, Attach File, Attach Folder, Eye-Tracking, Virtual Keyboard, AAC, Rhythm, Hover Mode, Settings, Clear), preventing button clipping or overlapping on compact displays and scaled resolutions.
- **Integrated Compact Avatar & Spectral Voice Visualizer**:
  - Repositioned the circular pulse avatar and mini-spectrum equalizer directly inside the top-right corner of the prompt input area for cleaner layout ergonomics.

### ⏰🌐 Internationalized Reminders & Scheduled Tasks (`app_ui.rs`, `scheduler.rs`, `locales/`)
- **Full Localization of Scheduled Notifications (`draw_active_reminders_box`)**:
  - Replaced hardcoded notification strings with compiled translation keys (`reminders.reminder_label`, `reminders.thanks`, `reminders.remind_5m`, etc.) across all 9 supported locales.

## [0.9.4] - 2026-12-05

### 💬♿ Advanced AAC Board Accessibility & Ergonomics (`virtual_keyboard.rs`, `floating_window.rs`, `app_ui.rs`)
- **Optimized Hierarchical Navigation & Auditory Announcements (`AacBoardState`, `render_aac_board_view`)**:
  - Integrated speech synthesis narration for Fitzgerald category transitions and real-time announcement of scanned pictograms in both Auto-Scan and Two-Switch step modes.
  - **Ergonomic Direct Jump to Validation**: Selecting any pictogram now instantly advances scanning focus directly to the *"Validate and Speak"* action button, drastically cutting down repetitive switch activations.
  - **Universal Keyboard Navigation**: Full native handling of navigation keys (`Tab` / `Shift+Tab`, directional arrows, `Enter`, `Space`, `Backspace`, `Escape`) without conflicting with global low-level keyboard hooks.
  - Generative sentence expansion via local or remote LLMs (`expand_aac_symbols_with_llm`) synchronized with acoustic earcons (`Earcon::Success`).

### 🪟🎯 Hover Navigation for Floating Sub-Windows (`app_switch.rs`, `automation.rs`, `floating_window.rs`)
- **Floating HUD Integration into Hover Cycle (`populate_switch_windows`, `floating_card_pseudo_id`)**:
  - Assigned stable negative pseudo-IDs (`floating_card_pseudo_id`) to all active floating windows (`FloatingCard`: forms, live subtitles, Markdown notes, AAC communication board).
  - Automatically injected open floating sub-windows as high-priority target candidates directly following Libertide's main overlay window.
  - **Win32 Hierarchical Grouping (`GW_OWNER`)**: Automatically reorders child dialogs and tool windows immediately after their parent owner window.
  - **Semantic Sub-Window Partitioning (`setup_floating_card_navigation_zones`)**: Decomposed card layouts into two structured macro-zones (*Header & Controls* for reading, expanding, or closing; and *Content & Actions* for interactive fields and buttons).
  
### 🐧🍎 Linux & macOS Cross-Platform Build & Accessibility Parity 

### 🧠⚡ GPU Optimization & LLM VRAM Decoupling (`virtual_keyboard.rs`, `agent_backend.rs`, `local_llm.rs`)
- **VRAM Budget Regulation & CPU Offloading (`KEYBOARD_LLM_GPU_LAYERS`)**:
  - Configured the lightweight predictive virtual keyboard model (Qwen 2.5 0.5B GGUF) to run on CPU by default (`KEYBOARD_LLM_GPU_LAYERS = 0`), preserving all GPU VRAM for the primary reasoning model and vision-language grounding (VLM).
  - Hardened inference context instantiation under Vulkan/Metal, eliminating out-of-memory faults during concurrent multi-model initialization.

### 🗣️🧬 Cloned Male / Female ONNX Voices & Multilingual TTS (`tts.rs`)
- **Gender-Specific Cloned Voice Models (`ensure_voice_clone_model_for_gender`, `NativeVoiceCloneBackend`)**:
  - Added automated downloading and on-demand provisioning for Piper VITS neural synthesis models per gender:
    - **Female**: French `vits-piper-fr_FR-siwis-medium`.
    - **Male**: French `vits-piper-fr_FR-tom-medium`.
  - **Local Multilingual Synthesis**: Automated asset provisioning for Russian (`ru_RU-irina-medium`), Chinese (`zh_CN-huayan-medium`), and Japanese models.
  - **Dual-Engine Cross-Fallback**: Automatically switches to the alternate opposite-gender model (`alt_tts_engine`) upon synthesis errors before dropping back to OS system speech dispatchers.

## [0.9.3] - 2026-12-01

### 👁️🖥️ Multi-Screen Gaze Tracking & Posture Drift Compensation (`eyetracking.rs`)
- **Virtual Desktop Multi-Monitor Bounds (`get_desktop_monitors`, `MonitorRect`)**:
  - Expanded eye-tracking projection and boundary clamping across multi-monitor topologies using Windows Virtual Screen metrics (`SM_XVIRTUALSCREEN`, `SM_YVIRTUALSCREEN`, `SM_CXVIRTUALSCREEN`, `SM_CYVIRTUALSCREEN`).
  - Cursor and gaze coordinates now navigate seamlessly across multi-display setups without getting trapped at primary monitor edges.
- **Continuous Posture Drift Compensation (`track_and_compensate_posture_drift`, `posture_drift_pitch`, `posture_drift_yaw`)**:
  - Added long-time-constant low-pass IIR filtering tracking slow, involuntary head and body shifts (postural slouching, muscle fatigue over extended sessions).
  - Automatically recalculates camera pitch offsets and neutral rest points in real time without triggering recalibration dialogs.

### 🔀🎯 Adaptive Predictive Switch Scanning & AAC Ergonomics (`app_switch.rs`, `virtual_keyboard.rs`)
- **Adaptive Predictive Scanning (`reorder_targets_predictively`, `PREDICTIVE_SCANNING_ENABLED`)**:
  - Dynamically reorders interactive targets during single-switch and two-switch navigation: high-priority controls (cookie consent, primary buttons, search/submit inputs, media playback) are scanned first.
  - Cuts down required switch presses by up to 60%, drastically minimizing motor fatigue.
- **Optimized AAC Step Navigation**:
  - Selecting a pictogram on the ARASAAC board now automatically advances focus directly to the validation and speech button ("Validate and Speak"), eliminating redundant step cycles.

### ⚡🎙️ Low-Latency Live Subtitles & Task Coalescing (`audio.rs`)
- **Sub-80ms Real-Time Speculative Subtitles (`run_live_subtitles_loop`, `LiveSubtitleTask`)**:
  - Shortened speculative sliding-window buffers down to 1.4 seconds (22,400 samples at 16 kHz) evaluated every 75 ms, reducing live system audio captioning latency by more than half.
  - Introduced task coalescing in the inference worker queue: stale intermediate audio slices are discarded automatically in favor of the freshest buffer, preventing queue backlog.

### 🎧🔇 Decoupled Audio & SAPI Contention Guard in Hover Mode (`app_switch.rs`, `tts.rs`)
- **Thread-Decoupled Spatial Earcons**:
  - Dispatched 3D binaural navigation earcons onto dedicated asynchronous threads during hover mode and badge traversal, preventing audio thread contention from stalling UI interactions.
- **SAPI Speech Device Lock Recovery**:
  - Implemented exponential micro-retry loops in `SapiBackend::speak_sentence` to handle transient sound card resource locks gracefully without aborting spoken dialogue.

### 🎙️🔍 Resilient Microphone Enumeration & Device Resolution (`devices.rs`, `audio.rs`)
- **Hardened Input Device Discovery (`get_audio_input_device`, `list_microphones`)**:
  - Improved system-default microphone detection and matching against active audio driver endpoints.
  - Added robust format fallback for atypical sample rates and channel layouts, eliminating device initialization failures on startup.

### ⏰🛡️ Deprecated Background Screen Surveillance in Favor of Scheduled Timers (`scheduler.rs`, `agent_backend.rs`)
- **Elimination of Passive Background Surveillance Overhead**:
  - Fully deprecated continuous ambient screen surveillance polling loops in favor of deterministic scheduling (`schedule_prompt`, `schedule_cron`) and the ethical proactive companion loop.
  - Prevents unintended GPU/CPU wakeups, lowers idle power consumption, and protects user API credits from autonomous background token drain.

## [0.9.2] - 2026-11-30

### 🎯 Direct Hover & Switch Activation on Libertide (`main.rs`, `app_switch.rs`)
- **Immediate In-App Targeting on Switch/Hover Launch (`toggle_switch_access_mode`, `switch_to_libertide_window`)**:
  - Upon activating switch access or hover mode, Libertide now automatically prioritizes its own overlay window as Target #1 (`SwitchWindowTarget`), launching directly into Libertide's interactive macro-zones (*Commands & Dock Actions*, *Chat & Assistance*).
  - Eliminates the need to cycle through external desktop applications before reaching the assistant's controls, drastically speeding up hands-free operations.

### 👁️⚡ Multimodal Vision Grounding & Qwen2-VL Follow-Up Memory (`agent_backend.rs`, `local_llm.rs`, `ocr.rs`)
- **Conversational Multi-Turn Image Memory (`LAST_VLM_IMAGE_URIS`)**:
  - Added conversational image caching allowing users to ask follow-up questions about recently inspected screenshots or files without needing to re-attach or re-capture them.
- **Clean VLM Extraction & Input Normalization (`clean_vlm_description`, `ensure_image_bitmap_data_uri`)**:
  - Scrubbed boilerplate AI prefixes (*"La description de l'image est..."*, *"Sur cette image, on peut voir :"*) and robotic metadata from visual outputs to produce natural voice responses.
  - Implemented automatic deduplication of image inputs (`unique_uris`) and in-memory downscaling (capped at 960 px) to prevent VRAM saturation during vision processing.

### 🔒📁 Zero-Cloud Encrypted Portable Vault & CLI Association (`fs_util.rs`, `main.rs`, `app_settings.rs`, `autostart.rs`)
- **AES-256-GCM + PBKDF2-HMAC-SHA256 Profile Vaults (`UserProfilePackage`, `export_profile_to_vault_file`, `import_profile_from_vault_file`)**:
  - Full export and import of user profiles (environment settings, voice reference samples, eye calibration matrices, macros, key remappings, KNX aliases) encrypted with AES-256-GCM and PBKDF2 key derivation (10,000 iterations).
- **OS File Association & CLI Ingestion (`INITIAL_CLI_VAULT`, `register_vault_file_association`)**:
  - Double-clicking or passing a `.vault` or `.libertide` file via command line directly launches Libertide into the secure PIN prompt modal with automatic drive scanning.

### 🧠 Tiny LLM Context Budgeting & System Prompt Preservation (`local_llm.rs`)
- **Context Pruning Prioritizing Active Windows (`prune_screen_context_prioritizing_active`, `lighten_screen_context_for_small_model`)**:
  - Balanced context truncation for compact models (0.5B to 1.5B): preserves system instructions and active window text while trimming noisy background window trees and non-essential DOM containers.
  - Hardened streaming JSON parser (`StreamingJsonNarration`) and unquoted key auto-repair to prevent formatting failures on quantized models.

### 🎧 3D Binaural Audio Map & Spatial Radar UX (`audio_player.rs`, `ui.rs`, `window_util.rs`)
- **Spatial Audio Radar Sweep (`generate_auditory_beacon_map`, `AUDITORY_BEACON_MAP_ENABLED`)**:
  - Panoramic 1.0-second binaural audio radar sweep translating interactive screen elements into 3D spatial beacons.
  - Pentatonic scale mapping (C3 to C7) for vertical coordinate $Y$ paired with Woodworth Interaural Time Difference (ITD) and constant-power Interaural Level Difference (ILD) for horizontal azimuth $X$.
  - Accessible UI toggle with Dwell support in the Accessibility settings tab.

### 🌈 Multi-Gradient Spectral Equalizer (`floating_window.rs`)
- **16-Band Dual-Gradient Visualizer (`FloatingContentType::Subtitles`)**:
  - Enhanced the live subtitles audio equalizer with horizontal frequency gradient transitions (cyan $\to$ emerald $\to$ amber $\to$ magenta) and vertical amplitude luminance scaling.
  - High-visibility peak caps and subtle background ghost bars for seamless tracking on high-contrast backgrounds.

### 🛡️ Crisis Support, Privacy Shield & Ergonomic Break Tags (`local_llm.rs`, `types.rs`, `commands.rs`)
- **New Specialized Command Tags (`CommandTag`) & Autonomous Actions**:
  - **Crisis Support & Safety (`CrisisSupportAndSafety`)**: Immediate ethical crisis routing providing 24/7 emergency helplines (3114, 114 SMS, 15/112, 988 US/CA) and compassionate listening while preventing unsafe system commands.
  - **Privacy & Data Shield (`PrivacyAndDataShield`)**: Quick-action clipboard purging (`AgentAction::ClearClipboard`) and instant OS session locking (`AgentAction::LockSession`).
  - **Ergonomic Break & Fatigue (`ErgonomicBreakAndFatigue`)**: 20-20-20 eye-strain relief prompts, motor rest suggestions, and background audio muting.

## [0.9.1] - 2026-11-29

### 🔐 Native OS Keyring & Encrypted Secrets Management (`fs_util.rs`, `app_settings.rs`, `overlay.rs`, `home_automation.rs`, `local_llm.rs`, `ocr.rs`)
- **OS Credential Vault Delegation (`store_in_keyring`, `read_from_keyring`, `get_secret`, `set_secret`)**:
  - Replaced plain-text secret storage in `.env` with native OS encrypted keyrings using the `keyring` crate across Windows (Windows Credential Manager), macOS (Keychain), and Linux (Secret Service / KWallet via D-Bus).
  - **Automatic Migration & Plain-Text Scrubbing**: Secrets existing in `.env` (API keys for DeepSeek, OpenAI, Anthropic, Mistral, GLM, Groq, Qwen2-VL, Hugging Face, and Home Assistant Long-Lived Access Tokens) are automatically migrated to the encrypted OS keyring on first access, and their plain-text counterparts are securely scrubbed from `.env`.
  - **Resilient Fallback**: Memory-mapped environment lookup (`std::env::var`) and graceful degradation in headless or containerized environments lacking D-Bus Secret Service.

### 🧠⚡ IIR Bandpass & Dual-Notch Filtering for BCI / EMG / EEG (`keyboard_hook.rs`)
- **Biomechanical Signal Conditioning (`EmgBandpassNotchFilter`, `BiquadSection`)**:
  - Implemented cascaded 2nd-order Direct Form II Transposed IIR biquad filtering for Lab Streaming Layer (LSL) packets and raw EMG muscle contraction streams.
  - **Butterworth Bandpass (20–450 Hz)**: Isolates voluntary muscle activity while rejecting DC baseline drift and low-frequency motion artifacts.
  - **Dual Notch Filters (50 Hz & 60 Hz, Q = 15.0)**: Attenuates European (50 Hz) and North American (60 Hz) electrical mains hum and wiring interference, preventing false triggers in high-sensitivity assistive switch setups.

### 🔋 Adaptive Refresh Rate & Energy Saver (`main.rs`)
- **Intelligent Repaint Throttling (`OverlayApp::ui`)**:
- Dynamically switches between high-responsiveness 60 FPS (16 ms) during animations (avatar pulsing, equalizer, window drag, eye calibration, switch auto-scanning, active media recording/playback) and an energy-saving ~4 FPS (250 ms) during idle state (`AgentStatus::Idle`).
  - Drastically lowers CPU and GPU power consumption on battery-powered laptops, tablets, and motorized wheelchair mounts.

### 🏠🔒 Secure Home Assistant WebSocket TLS (`wss://`) & Event Bus (`home_automation.rs`)
- **Encrypted WebSocket Protocol Support (`WsStream`, `parse_ha_connection_info`)**:
  - Added transparent TLS encryption support (`native-tls`) for secure remote connections (`wss://` and `https://`), enabling secure communication with off-site or Cloudflare-tunneled Home Assistant instances.
  - **Real-Time Event Subscription (`subscribe_events`, `run_event_listener_loop`)**: Background listener thread monitoring Home Assistant `state_changed` event buses with automatic reconnection, enabling Libertide to react proactively to critical health and safety alerts (fall detection, smoke/fire alarms, CO alerts, doorbells, caregiver call buttons).

### 🛠️ Local LLM Pipeline Fixes & GGUF Inference Hardening (`local_llm.rs`, `agent_backend.rs`)
- **Inference Stability & Prompt Context Budgeting**:
  - Hardened local LLM text generation against token overflow and invalid unicode slice boundaries.
  - Improved JSON sanitization and fallback parsing for quantized models, ensuring uninterrupted multi-turn tool planning and execution.

## [0.9.0] - 2026-11-29

### 🔊 Dynamic Audio Ducking & Smooth Fading (`ui.rs`, `audio_player.rs`, `action_history.rs`)
- **Gradual Media Fading instead of Hard Muting (`duck_other_audio_sessions`, `unduck_other_audio_sessions`)**:
  - Replaced abrupt hard muting with smooth, continuous audio ducking: background third-party multimedia streams (Spotify, YouTube, VLC, browser tabs) are gently attenuated down to ~18% volume via a 5-step fade-out curve whenever the agent is speaking or listening.
  - Automatic smooth fade-in back to 100% original volume upon speech or narration completion, ensuring users never lose track of active media playback or video dialogues.
  - Cross-platform implementation: Windows Core Audio session volume automation (`ISimpleAudioVolume`) and Linux PulseAudio/PipeWire sink attenuation via `pactl set-sink-volume @DEFAULT_SINK@ 18%`.

### 🚀 Native WinRT In-Memory OCR Engine (`ocr.rs`)
- **Zero-Disk Sub-25ms In-Memory Windows OCR (`recognize_texts_winrt`, `extract_text_windows_media_ocr`)**:
  - Completely eliminated slow temporary BMP disk I/O and external `powershell.exe` subprocess execution for Windows text recognition.
  - Integrated direct in-memory COM / WinRT bindings using `windows::Media::Ocr::OcrEngine`, `windows::Graphics::Imaging::SoftwareBitmap`, and `windows::Storage::Streams::DataWriter`.
  - Reduced Windows OCR latency by ~90% (< 25 ms, down from ~800–1,500 ms) while completely eliminating disk wear and thread contention.

### 🔀 Two-Switch Step Scanning & Accessibility Redesign (`app_switch.rs`, `virtual_keyboard.rs`, `instrument.rs`, `app_settings.rs`)
- **Two-Switch Step Scanning Mode (`two_switch_mode`, `TWO_SWITCH_MODE`)**:
  - Introduced dedicated Two-Switch Scanning eliminating time-based stress for motor-impaired and fatigable users:
    - **Switch 1 (Step / Tab / Space)**: Manually advances focus through rows, categories, or interactive controls at the user's natural pace.
    - **Switch 2 (Select / Enter)**: Confirms and triggers the focused action.
  - Seamless support across the AAC pictogram board, alphabetical virtual keyboard, procedural drum machine, and system switch access.

### 👂 Auditory Scanning & Whispering (`app_switch.rs`, `app_settings.rs`, `main.rs`)
- **Discrete Acoustic Navigation for Blind & Motor-Impaired Users (`AUDITORY_SCANNING_ENABLED`, `build_auditory_scan_announcement`)**:
  - Integrated an auditory scanning mode whispering control names and semantic roles ("button", "link", "input field", "tab", "text reader") through speech synthesis into earphones during auto-scanning or step navigation.
  - Enables blind or low-vision single-switch users to navigate interfaces completely hands-free and screen-free.

### 💬🧩 Enhanced AAC Communication Board & Fitzgerald Syntax (`virtual_keyboard.rs`, `app_ui.rs`)
- **ARASAAC Pictograms with Fitzgerald Color Syntax (`FitzgeraldCategory`, `ARASAAC_PICTOGRAMS`)**:
  - Revamped communication board utilizing international Fitzgerald Key categories (Social/Orange, Subject/Yellow, Verb/Green, Object/Blue, Feeling/Pink) with high-contrast accessibility styling.
  - Two-stage hierarchical auto-scanning (Categories ➔ Pictograms) with direct jump-to-validate ergonomics.
- **Generative SLM / LLM Sentence Expansion (`expand_aac_symbols_with_llm`)**:
  - Translates selected pictographic symbol sequences into fluent, polite, grammatically structured natural sentences in the active language using local Qwen 2.5 0.5B / remote models.
  - Strictly enforces Subject-Verb-Object (SVO) rules and preserves conversational complements (e.g. distinguishing *"I want to see friends"* from *"Friends want to see me"*).

### 🏠⚡ KNX Group Addressing & Multilingual Domotics (`home_automation.rs`, `app_settings.rs`, `commands.rs`)
- **Native Group Address Resolution & Live State Sync (`resolve_knx_alias`, `parse_knx_group_address`, `send_knx_direct_udp`)**:
  - Support for 2-level and 3-level KNX ETS group addresses ("1/2/3", "1/200") and user-defined aliases ("lumiere_salon", "volet_chambre", "lit_plat") mapped through `.env` and `KNX_ALIASES`.
  - Direct UDP KNXnet/IP Routing Indication (port 3671) coupled with Home Assistant `knx.send` integration.
  - Interactive real-time toggle badges in Settings with live state polling and feedback.
  - Comprehensive multilingual localization of domotic domains, services, and medical bed scenes across all 9 supported locales.

### 📱🧠 Wireless Companion Switch & BCI / LSL Stream Ingestion (`keyboard_hook.rs`, `app_settings.rs`)
- **Standalone WebApp & WebSocket Switch Server (`start_companion_switch_server`, port 8765 / UDP 8766)**:
  - Mobile web app companion turning smartphones, tablets, or microcontrollers (ESP32, Pico) into wireless assistive switches with haptic vibration feedback.
- **Lab Streaming Layer (LSL) BCI / EEG / EMG Ingestion (`start_bci_lsl_receiver`, port 16572)**:
  - Real-time ingestion of P300 markers and muscle contraction EMG signals with dynamic RMS baseline thresholding (`BCI_EMG_THRESHOLD`).

### ⚙️🖥️ System Autostart Management (`autostart.rs`, `types.rs`, `commands.rs`, `local_llm.rs`)
- **Cross-Platform Autostart Integration (`AgentAction::SetAutostart`, `EnableAutostart`, `DisableAutostart`)**:
  - Native autostart registration supporting Windows Registry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), macOS LaunchAgents (`com.libertide.overlay.plist`), and Linux XDG Autostart (`~/.config/autostart/libertide.desktop`).
  - Conversational voice commands and LLM routing via `CommandTag::AutostartManagement`.

### 🎨♿ WCAG 2.2 AAA Harmonization & Unified Controls (`theme.rs`, `overlay.rs`, `app_ui.rs`, `types.rs`)
- **Standardized High-Contrast Action Controls**:
  - Harmonized bottom action bar buttons with accessible sizes (50x50px), dedicated accent fills, high-luminance icons, and dwell progress indicators.
  - Fully localized descriptions and presets for Speech/Non-verbal (Mute / AAC) and Deaf / Hard of hearing profiles across all 9 languages.

## [0.8.12] - 2026-11-28

### 🗣️🎨 Real-Time Acoustic Speaker Diarization & Chromatic Profiles (`audio.rs`, `floating_window.rs`)
- **Pure-Rust Native Acoustic Diarization (`SpeakerDiarizer`, `SpeakerProfile`, `AcousticFeatures`)**:
  - Implemented a 100% native Rust speaker identification engine requiring no external neural models: joint extraction of 12 liftered MFCCs with per-frame Cepstral Mean Subtraction (CMS), continuous fundamental frequency $F_0$ tracking via sub-sample parabolic interpolation on autocorrelation, glottal slope $H_1 - H_2$, formant sub-band energies ($F_1$ through $F_4$), and spectral moments (centroid, spread, roll-off, spectral flatness).
  - Volume-invariant acoustic fingerprinting: zero-mean centering (Pearson correlation equivalent) combined with unit $L_2$ Euclidean normalization and deterministic 64-bit FNV-1a timbre hashing.
  - Online incremental clustering with anchor retention and differential margin thresholding (requires a minimum confidence margin of $0.07$ over the second-best candidate before adapting centroids, preventing gradual identity drift).
  - Fundamental pitch range guardrail forbidding speaker assimilation when median $F_0$ differs by more than 4 semitones.
  - In-session persistence supporting up to 32 active speaker profiles with a 1-hour time-to-live (TTL).
- **Visual Representation & Chromatic Speech Synthesis (`TIMBER_PALETTE`, `render_subtitle_line`, `sanitize_subtitles_for_tts`)**:
  - High-luminance palette of 12 distinct neon tints (`TIMBER_PALETTE`, `get_timber_color`) guaranteeing maximum visual contrast against dark backgrounds (WCAG 2.2 AAA).
  - Styled speaker badge pills (`👤 Locuteur X`) and per-speaker color-coded speech transcription in the live floating subtitle HUD.
  - Natural vocal narration in TTS (`sanitize_subtitles_for_tts`), naturally announcing spoken dialogue changes (*"Locuteur X : ..."*).

### 🛡️🖐️ Motor Stabilization, Tremor, Spasticity & Dystonia Filters (`keyboard_hook.rs`, `app_settings.rs`)
- **Biomechanical Involuntary Motion & Contraction Dampening**:
  - **Steady-Click Pointer Stabilization (`STEADY_CLICK_ENABLED`, `is_steady_click_enabled`)**: Locks cursor position to the initial anchor point the moment a mouse button is pressed down, eliminating slips and unintentional drifts caused by physical finger pressure.
  - **Accidental Drag Protection (`PREVENT_ACCIDENTAL_DRAG`, `is_prevent_accidental_drag`)**: Suppresses accidental click-and-drag operations during mouse clicks, allowing drags only when modifier keys (Ctrl / Shift) are deliberately held.
  - **Adaptive Keyboard BounceKeys (`BOUNCE_KEYS_ENABLED`, `BOUNCE_KEYS_MS`)**: Configurable rejection window (50 to 1,000 ms, 180 ms default) filtering out double-strikes and mechanical key bounces caused by spasms or athetosis.
  - **Mouse Tremor Deadzone Filter (`TREMOR_FILTER_ENABLED`, `is_tremor_filter_enabled`)**: Radial deadzone absorbing high-frequency physiological hand tremors (7 px radius over a 250 ms window).
  - **Spasm Shock Guard (`SPASM_SHOCK_GUARD`, `is_spasm_shock_guard`)**: Detects abrupt muscular jerks and myoclonic twitches (> 300 px displacement in under 35 ms) and immediately restores the cursor to its prior stable coordinate.
  - Full integration into cumulative accessibility presets and persistent `.env` configuration.

### 🧠⚡ Cumulative Semantic Continuity & VRAM Optimizations (`local_llm.rs`, `agent_backend.rs`)
- **Cumulative Intent Routing (`active_tags`, `classify_intent`)**:
  - Preserves active tool modules and reasoning context across multi-step execution plans (e.g., maintaining web navigation, element click, and text input tags simultaneously) without degrading intermediate agent capabilities.
- **VRAM Budgeting & Context Pruning**:
  - Tuned context ceilings to 4,096 tokens on GPU and 2,048 tokens on CPU with 512-token micro-batching, eliminating $O(N^2)$ quadratic latency bottlenecks during prompt prefill.
  - Safe GPU layer allocation (`VLM_GPU_LAYERS=0` default for vision models) preventing out-of-memory crashes and VRAM contention when running text LLMs and multimodal vision grounding simultaneously.
  - Zero-heap-allocation per-token sampling in local inference (repetition penalty computed directly over raw logits), eliminating C CRT memory fragmentation.

### 🪟🔄 Reliable Un-Minimize Restoration & Window State Recovery (`main.rs`, `overlay.rs`, `scheduler.rs`)
- **Robust Exit from Minimized State (`restore_window_if_minimized`, `trigger_scheduled_task`)**:
  - Resolved freeze conditions where Libertide remained trapped in minimized state (`IsIconic`) following external focus shifts.
  - Immediate physical window restoration (`SW_RESTORE`, `SetForegroundWindow`, `Minimized(false)`) upon timer/cron expirations, proactive wake-up thoughts, or spoken commands.
  - Viewport boundary correction during minimize/restore cycles preventing off-screen positioning traps.

### 🌐⚙️ Complete Internationalization of Advanced Settings (`app_settings.rs`, `locales/`)
- **Comprehensive i18n Coverage Across All Settings Tabs**:
  - Full translations across all 9 supported languages (French, English, German, Spanish, Italian, Portuguese, Russian, Japanese, Chinese) for all tabs: LLM Providers, Motor Accessibility, Voice & Cloning, Themes, Language, Macros, Devices, Keybindings & Remapping, and Home Automation.
  - Localized descriptions for biomechanical filters, EMG/BCI sensitivity thresholds, and WCAG AAA accessibility tooltips.

## [0.8.11] - 2026-11-27

### 🎯👁️ Continuous Auto-Calibration & Automatic Gaze Tuning (`eyetracking.rs`, `app_settings.rs`)
- **Zero-Click Transparent Online Calibration (`EYE_AUTO_CALIBRATION_ENABLED`, `adapt_online`)**:
  - Implemented an online Bayesian adaptation algorithm (Ridge Regression with L2 shrinkage and exponential moving average smoothing) dynamically updating the 2D biquadratic polynomial model in the background upon confirmed clicks and sustained fixations, eliminating the need for periodic manual 9-point recalibrations.
  - Dynamic consumption of ground-truth click coordinates (`LAST_GROUND_TRUTH_CLICK`) recorded during physical mouse clicks and system switch selections (`perform_system_gaze_click`, `click_numbered_target_by_index`).
- **Automated Camera Pitch Compensation & Covariance Detection (`finalize_calibration`, `tare_camera_pitch_to_current_gaze`)**:
  - Automatic vertical tilt inference from median screen fixations during calibration completion, automatically setting `EYE_CAMERA_PITCH_OFFSET`.
  - Covariance-driven automatic axis inversion detection (`EYE_INVERT_X`, `EYE_INVERT_Y`) and neutral resting offset calculation (`EYE_OFFSET_X`, `EYE_OFFSET_Y`).
  - Added a dedicated *"🎯 Tare"* button in Settings to instantly align neutral camera pitch and joystick resting deadzones with the user's relaxed posture.

### 🎧🌐 3D Binaural Sound Map & Acoustic Spatialization (`audio_player.rs`, `overlay.rs`, `window_util.rs`, `app_settings.rs`)
- **Panoramic Screen Sound Map ("Auditory Beacon Map", `generate_auditory_beacon_map`)**:
  - Synthesized a non-visual 3D binaural screen sweep representing interactive layout and window distribution (stereo air sweep `synth_breeze_sweep` combined with a harmonic pentatonic scale `PENTATONIC_SCALE` spanning G3 to G6).
  - Semantic acoustic timbres tailored by control role (`BeaconRole`: windows, buttons, links, input fields, headings, media controls).
  - Musical note pitch mapped to vertical elevation $Y$ (higher pitch towards top) and acoustic panning / interaural time delay mapped to horizontal azimuth $X$ (left ear to left, right ear to right).
- **Real-Time 3D Spatialization (`spatialize_mono_to_stereo`, `play_earcon_spatial`)**:
  - Comprehensive physical simulation: Woodworth Interaural Time Difference (ITD up to $0.65\text{ ms}$), constant-power Interaural Level Difference (ILD) panning law, and anatomical pinna elevation filtering.
  - Dedicated accessibility toggle with `.env` persistence (`AUDITORY_BEACON_MAP`).

### 🔀⌨️ In-Memory Egui Key Remapping & Hook Pipeline (`keyboard_hook.rs`, `app_settings.rs`)
- **In-Memory Egui Event Rewriting (`apply_egui_key_remaps`)**:
  - Physical keystrokes are rerouted directly at `egui::Event::Key` and `egui::Event::Text` level, bypassing OS-level `SendInput` simulation conflicts on Libertide's internal UI widgets.
  - Dynamic virtual key code and character translation across keyboard layouts (`char_to_vk`, `vk_to_char_layout`, `azerty_char_to_vk`).
  - Automatic synthetic text event generation when non-printable function keys (F1..F12) are remapped to printable characters or symbols.
- **Low-Level Win32 & Rdev Hook Hardening (`switch_keyboard_hook_proc`)**:
  - Precise state tracking of depressed keys (`REMAPPED_KEYS_DOWN`) and hardware auto-repeat handling without event leakage to background applications.

### 🪟🎯 Libertide In-App Switch Access & Hover Mode Integration (`app_switch.rs`, `automation.rs`, `main.rs`)
- **Hands-Free In-App Navigation for Libertide (`switch_to_libertide_window`)**:
  - Automatically registered Libertide's own window among candidate windows during hover and single-switch scanning (`collect_switch_candidate_windows`).
  - Semantic decomposition of Libertide's overlay into 2 interactive macro-zones:
    - *Zone 1: Commands & Dock Actions* (Full dock: Analyze, Mic, Subtitles, Attach file, Hover mode, Settings, Clear context, text prompt field).
    - *Zone 2: Chat & Responses* (Assistance tabs, Twitch Live Chat, text-to-speech voicing of current response).
- **Direct In-App Action Dispatching (`handle_libertide_target_action`)**:
  - Mouse-free selection and triggering of internal Libertide features via eye gaze, single switch, or dwell pointer.
  - Focus recovery preservation maintaining active hover navigation across focus transitions (`hover_had_lost_focus`, `is_libertide_window_id`).

## [0.8.10] - 2026-11-25

### 👁️📄 Universal Multimodal Vision & Document Attachment Engine (`ocr.rs`, `local_llm.rs`, `fs_util.rs`, `app_ui.rs`, `agent_backend.rs`)
- **Direct In-App File & Image Attachment (`pick_file_dialog`, `attached_file_path`)**:
  - Integrated dedicated attachment triggers (`📎`) within the primary control dock allowing users to pair photos, screenshots, PDFs, and code documents with queries.
  - Dynamic chip indicator with quick-detach controls and localized filetype badges (`🖼️`, `📕`, `💻`, `📄`).
- **Full Cross-Platform File Selection & Capture Parity (Windows, macOS, Linux)**:
  - **Windows**: Fast Win32 `GetOpenFileNameW` with background STA PowerShell fallback; in-memory 32-bit RGBA GDI screen & window grabber.
  - **macOS**: Native CoreGraphics frame capture and Apple Vision (`VNRecognizeTextRequest`) hardware-accelerated on Apple Silicon Neural Engine (ANE); native `osascript` choose file dialogs.
  - **Linux (Wayland & X11)**: Zero-copy `grim` binary PPM P6 stream decoder (< 2 ms) for Wayland compositors and `XGetImage` for X11; native `zenity` picker integration.
- **Multimodal Vision-Language Model Grounding (`query_vlm_multimodal`, `Qwen2-VL`)**:
  - Seamless visual GUI grounding capable of identifying unlabelled icons (e.g. `☰`, `⚙️`, `🔍`), HTML5 canvas widgets, and graphical controls lacking accessibility tree nodes.
  - Hardware GPU offload via `VLM_GPU_LAYERS` (Vulkan / Metal) with transparent CPU fallback and embedded `llama-server` lifecycle management.
  - Dual-pipeline multimodal routing automatically dispatching visual queries, captchas, handwritten notes, and image descriptions to local Qwen2-VL or remote vision providers.
- **Autonomous Document & PDF Parsing (`read_pdf_text`)**:
  - Pure-Rust `/FlateDecode` stream decompression with memory streams, alongside system PDFKit (macOS) and `pdftotext` discovery for administrative documents, invoices, and source code.

---

## [0.8.9] - 2026-11-24

### 💬🧩 AAC Pictogram Communication Board & Generative LLM Expansion (`virtual_keyboard.rs`, `floating_window.rs`, `main.rs`, `app_ui.rs`)
- **ARASAAC Pictograms with Fitzgerald Color Coding (`FitzgeraldCategory`, `ARASAAC_PICTOGRAMS`)**:
  - Integrated an Augmentative and Alternative Communication (AAC) board based on international ARASAAC pictograms organized by Fitzgerald Key syntax categories (Subjects/Pronouns: Yellow, Verbs/Actions: Green, Objects/Needs: Blue, Feelings/Sensations: Pink, Social/Responses: Orange).
  - Color-coded high-contrast cards with intuitive iconography and accessible text labels.
- **Generative LLM Sentence Expansion (`expand_aac_symbols_with_llm`)**:
  - Generative syntax reconstitution engine transforming selected sequences of pictographic symbols into fluent, polite, full natural sentences in the user's active locale.
  - Dual pipeline: instant deterministic rule lookup for high-frequency daily care needs ("thirsty", "cold", "caregiver help", "medicine") coupled with generative projection powered by local Qwen 2.5 0.5B / remote models.
- **Motor Accessibility & Single-Switch Auto-Scanning (`AacBoardState`, `render_aac_board_view`)**:
  - Two-stage hierarchical auto-scanning (Category tabs ➔ Pictogram cells) optimized for single-switch users and eye-gaze navigators with customizable dwell durations.
  - Quick-switch button enabling seamless transition between the AAC pictogram board and the alphabetical predictive virtual keyboard.

### 🎙️👁️ Spoken Validation & Accessible Voice Dictation for Visually Impaired Users (`agent_backend.rs`, `main.rs`)
- **Real-Time Auditory Dictation Feedback (`DICTATION_SYSTEM_INSTRUCTIONS`)**:
  - Enforced mandatory voice verification in dictation system prompts: every speech segment recognized and injected into target applications is confirmed aloud by the TTS narrator (*"Écrit : <retranscribed text>"*), giving blind and low-vision users acoustic confirmation of what was typed.
  - Context-aware target naming announcing the active input field upon dictation start.

### 🛡️💰 Spontaneous Awakening & Token Budget Protection (`scheduler.rs`, `app_settings.rs`)
- **Remote Cloud LLM Awakening Guard (`PROACTIVE_ALLOW_REMOTE`)**:
  - Added a dedicated setting and `.env` flag (`PROACTIVE_ALLOW_REMOTE`) preventing background autonomous proactive check-ins and periodic screen surveillance passes from consuming paid cloud tokens.
  - Background autonomous thoughts are reserved for 100% offline local SLM engines (Qwen / Llama) by default, protecting user API credits unless explicitly toggled in Settings.

### 🐧🍎 Linux & macOS Automation Parity (`automation.rs`, `ui.rs`, `screen_summary.rs`)
- **Cross-Platform Accessibility Bridge Consolidation**:
  - Enhanced native element extraction and window hierarchy inspection across macOS (`AXUIElement`, `CGEvent`) and Linux (`zbus` D-Bus AT-SPI2, `wmctrl`, `xdotool`/`ydotool`).
  - Unified active window bounding rectangle calculations and reliable foreground window isolation.

### ⌨️ Virtual Keyboard Refinements (`virtual_keyboard.rs`)
- **Scanning & Buffer Merging Fixes (`apply_prediction_to_buffer`)**:
- Fixed prediction buffer overlap resolution and capitalization handling during continuous auto-scanning.
- Improved switch navigation responsiveness across virtual keyboard row transitions and action buttons.

### 🔍 Readability & Clean Screen Summaries (`screen_summary.rs`, `agent_backend.rs`)
- **Compact Feature Formatting (`format_compact_window_elements`, `compute_screen_diff`)**:
  - Optimized UI element serialization for local and remote models, eliminating redundant DOM containers and noisy structural noise.
  - Cleaner screen diffs emphasizing interactive features, input forms, and dynamic page changes.

---

## [0.8.8] - 2026-11-21

### ⌨️🧠 Semantic Word Prediction & 0.5B SLM Auto-Completion (`virtual_keyboard.rs`, `floating_window.rs`, `main.rs`)
- **Intelligent Text Completion via Qwen 2.5 0.5B (`init_llm_predictor_engine`, `spawn_llm_prediction_worker`)**:
  - Integrated an asynchronous background inference worker running off the UI thread powered by the lightweight quantized **Qwen 2.5 0.5B Instruct** GGUF model (`qwen2.5-0.5b-instruct-q4_k_m.gguf`, ~398 MB) with automatic background provisioning and caching.
  - Dynamic generative word and natural phrase completion tailored for aphasic individuals, locked-in users, and single-switch navigators.
  - Smart token concatenation and buffer merging (`apply_prediction_to_buffer`) handling contextual casing, spacing, and word overlap resolution.
  - Hybrid dual-engine prediction pipeline coupling zero-latency frequency n-grams (`FRENCH_BIGRAMS`, `ENGLISH_BIGRAMS`) with speculative Small Language Model projection.

### 🏠🏥 Smart Home & Combined Medical Independence Scenarios (`home_automation.rs`, `commands.rs`, `app_settings.rs`)
- **One-Touch Combined Medical Scenes (`execute_medical_scene`)**:
  - **Sleep Scene (`execute_sleep_scene`)**: Reclines medical bed flat (`switch.lit_medicalise_plat` / KNX alias `lit_plat`), closes window shutters (`cover.chambre`), switches off lights, mutes all system audio (`mute_all_audio_os`), and securely locks workstation OS session (`lock_workstation_os`).
  - **Meal / Work Scene (`execute_meal_work_scene`)**: Motorized elevation of bed headrest (`switch.lit_medicalise_tete`), brings ambient lighting to 85%, opens window blinds, and auto-centers the active writing/editor window (`center_writing_window_os`).
  - **Relax Scene (`execute_relax_scene`)**: Adjusts resting posture and dims lights to 30%.
  - Hands-free execution triggered via natural multilingual voice prompts (*"sleep mode"*, *"good night"*, *"meal mode"*, *"work mode"*) or accessible dashboard triggers in the Home Automation tab.

### 🎮🔀 Universal Key Remapper & Advanced Hardware Rebinding (`keyboard_hook.rs`, `app_settings.rs`)
- **Global Hardware Key Redirection Engine (`CustomKeyRemap`, `apply_egui_key_remaps`)**:
  - Introduced a low-level key remapping engine to reroute any physical keyboard key to arbitrary keys or modifier combinations (`MOD_CTRL`, `MOD_ALT`, `MOD_SHIFT`, `MOD_WIN`).
  - Bidirectional pipeline: low-level OS injection (`inject_remapped_key`) for third-party desktop software and direct in-memory `egui` event rewrite (`apply_egui_key_remaps`) for internal text inputs and virtual keyboard components.
  - Automatic JSON configuration persistence in `key_remaps.json`.
- **Interactive Real-Time Key Rebinding (Parts 1 & 2)**:
  - Interactive keypress listener with live modifier combination detection and ergonomic escape cancellation (`Esc`).
  - Dropdown key selector with standalone checkboxes for each modifier in the Settings UI.

### 📺🗣️ Non-Preemptive Twitch Voice Queue (`app_ui.rs`, `main.rs`, `twitch.rs`)
- **Audio Conflict Resolution (`pending_twitch_speech`)**:
  - Fixed audio preemption collisions between incoming Twitch chat messages and agent spoken responses: incoming Twitch messages no longer cut off active speech.
  - Incoming live chat announcements are buffered in a FIFO queue (`VecDeque<String>`) and spoken sequentially as soon as preceding utterances finish via `AgentEvent::TtsFinished`.

### 🧠⚡ `nextPass` Reasoning Simplification & Local Model Resilience (`local_llm.rs`, `agent_backend.rs`)
- **Streamlined Pass Control (`nextPass`)**:
  - Replaced ambiguous numeric loop counts with an explicit boolean flag `nextPass` (`true` to continue multi-step execution, `false` to conclude).
  - Loop-breaking heuristics that halt execution immediately once the primary goal or informative answer is presented.
  - Reinforced trailing comma, brace repair, and unescaped quote sanitization in the local JSON response parser.

### 🎨♿ Accessible Button Ergonomics & WCAG 2.2 AAA Harmonization (`overlay.rs`, `app_ui.rs`, `theme.rs`)
- **Refined Control Aesthetics & Visual Contrasts**:
  - Upgraded button shapes, hover states, active halos, and keyboard focus indicators to WCAG 2.2 AAA standards.
  - Locale parity and tooltip synchronization across all 9 supported languages (`locales/*.json`).

---

## [0.8.7] - 2026-11-20

### 📱 Remote Wireless Switch WebApp & Companion Gateway (`keyboard_hook.rs`, `app_settings.rs`)
- **Embedded Standalone Web & WebSocket Companion Server (`start_companion_switch_server`)**:
  - Integrated lightweight zero-dependency HTTP and WebSocket server running on port `8765` alongside an incoming UDP listener on port `8766`.
  - Hosts a touch-optimized mobile web app (`COMPANION_HTML_PAGE`) transforming any smartphone, tablet, or secondary device on the local network into an accessible wireless single-switch button with haptic vibration feedback.
  - Supports bidirectional real-time commands: switch selection, step navigation (Next / Prev / Back), emergency Escape, TTS voice profile rotation, dictation toggle, and an expandable interactive badge numpad.
  - Direct UDP packet ingestion allowing low-cost microcontrollers (ESP32, Arduino, Raspberry Pi Pico) and wireless foot pedals to trigger switch events with sub-millisecond latency.
- **Interactive Hardware Key Rebinding**:
  - Added dedicated Settings UI for on-the-fly hardware key rebinding with real-time keystroke capture listening for any physical keyboard key or AZERTY symbol.

### 🏠 Local Smart Home & Matter / Home Assistant Integration (`home_automation.rs`, `types.rs`, `commands.rs`, `app_settings.rs`)
- **Zero-Cloud Local Home Automation (`AgentAction::HomeControl`)**:
  - Integrated direct local automation control targeting Home Assistant (`HASS_URL`, `HASS_TOKEN`) via RFC 6455 WebSockets with transparent fallback to the local REST service API.
  - Dedicated control over everyday physical independence appliances: lighting (`light`), electric shutters and blinds (`cover`), climate/thermostat (`climate`), motorized medical beds (`switch`), fans, and smart plugs.
  - Comprehensive multilingual semantic normalization of home automation domains and services across all 9 supported languages (French, English, German, Spanish, Italian, Portuguese, Russian, Japanese, Chinese).
- **KNX Group Address Alias Resolution & `.env` Default Macros (`home_automation.rs`, `fs_util.rs`)**:
  - Added transparent KNX alias resolution (`resolve_knx_alias`) mapping human-friendly names (e.g. `lumiere_salon`, `volet_chambre`, `lit_tete`) to technical ETS group addresses (`1/2/3`, `1/200`) via `KNX_ALIASES` JSON or individual `KNX_ADDR_*` / `KNX_ALIAS_*` variables in `.env`.
  - Native direct UDP KNXnet/IP routing indication and Home Assistant `knx.send` integration allowing users to control appliances without pronouncing technical group addresses.
  - Configurable default voice macros via `DEFAULT_MACROS` (or `MACROS`) in `.env`, automatically merged with `macros.json` on startup.

### 🎧 3D Binaural Spatial Audio & Acoustic Localization (`audio_player.rs`, `overlay.rs`, `app_switch.rs`)
- **Screen-Positioned Spatial Earcons (`play_earcon_spatial`, `spatialize_mono_to_stereo`)**:
  - Real-time acoustic spatialization rendering earcons and navigation feedback in true binaural 3D based on the physical screen coordinates $(X, Y)$ of active targets and controls.
  - Woodworth Interaural Time Difference (ITD) simulation generating up to $0.65\text{ ms}$ interaural delay between ears.
  - Equal-power Interaural Level Difference (ILD) panning law coupled with continuous head-shadow IIR filtering for the contralateral ear.
  - Anatomical pinna elevation filtering: boosts treble frequencies for upper-screen elements and softens lower-screen targets.

### 🧠 Small Language Model (SLM) & Low-Resource Inference (`local_llm.rs`, `agent_backend.rs`)
- **Cognitive Anti-Saturation & Context Pruning (`lighten_screen_context_for_small_model`)**:
  - Added specialized context budgeting and filtering for 1B and 1.5B parameters local models (`Qwen 2.5 1.5B`, `Llama 3.2 1B`), capping interactive elements to 25 priority controls.
  - Adjusted prompt token limits ($2\,500$ tokens for small models vs $6\,000$ tokens for high-capacity models) to prevent KV-cache overflows and runaway generation loops.
  - Bypasses floating card generation on small models in favor of direct, concise answers in `"narration"`, eliminating empty or truncated card payloads.

### ⚡ Asynchronous Caching & Resource Decoupling (`audio.rs`, `window_util.rs`)
- **Decoupled Whisper Loading & Non-Blocking Initialization**:
  - Ensured UI presentation and switch navigation remain operational even when Whisper neural models are downloading or initializing in the background.
  - Stabilized scan result caching to avoid redundant UI Automation and OCR round-trips.

---

## [0.8.6] - 2026-11-19

### 🎙️⚡ 500 ms Voice Responsiveness & Early Intent Detection (`audio.rs`)
- **Ultra-Fast Voice Turnaround (`detect_action_intent_prefix`)**:
  - Implemented early prefix and action-verb detection (*"open"*, *"search"*, *"close"*, *"click"*, *"write"*, *"mute"*, etc.) directly during Whisper speculative streaming inference.
  - Reduced end-of-speech VAD silence timeout to **500 ms** as soon as an action verb is recognized (down from 1,200 ms previously), ensuring near-instantaneous execution with zero perceived latency.

### 🗣️🐧 Default Piper VITS Neural TTS on Linux (`tts.rs`)
- **Native Neural Synthesis by Default on Linux**:
  - Configured local speech synthesis backends to prefer Sherpa-ONNX / Piper VITS (`prefer_native = !force_system`) over legacy system text-to-speech tools (`spd-say` / `espeak-ng`).
  - Delivers natural, high-fidelity neural voices out of the box across Linux distributions without manual setup.

### 🪟 Event-Driven Window Discovery via WinEventHook (`window_util.rs`, `automation.rs`)
- **OS-Level Win32 Event Notifications (`SetWinEventHook`)**:
  - Replaced busy-wait polling loops with a dedicated Win32 WinEventHook listener thread tracking `EVENT_SYSTEM_FOREGROUND`, `EVENT_OBJECT_CREATE`, and `EVENT_OBJECT_SHOW`.
  - Instant synchronization via condition variable (`WINDOW_EVENT_NOTIFIER`): `wait_for_new_window` wakes up immediately when target windows appear without burning CPU cycles.

### 🛡️ C CRT Assertion Dialog Suppression & Stability (`main.rs`, `local_llm.rs`)
- **Suppression of Blocking CRT Dialog Popups (`disable_crt_assertion_dialogs`)**:
  - Installed a custom silent `_set_invalid_parameter_handler` on Windows to suppress modal assertion crash dialogs from third-party C/C++ runtimes (notably `_osfile` handle checks and `fopen` calls in external audio/LLM engines).
  - Reinforced crash boundaries around local model loading and COM interactions within `std::panic::catch_unwind`.

### 🧩 Overlay UI Modularization & Decoupling (`app_ui.rs`, `main.rs`)
- **Extracted `OverlayApp` Presentation Logic into `app_ui.rs`**:
  - Substantially refactored and slimmed down `main.rs` by modularizing core interface methods (`process_gaze_tick`, `process_agent_events`, `process_input_events`, `render_header_bar`, `render_control_dock`, `render_chat_stream`, `render_hidden_state`, `render_calibration_screen`, `render_switch_overlays`, `process_floating_cards`).
  - Improved maintainability, cleaner compilation units, and better testability.

### 🐧🍎 D-Bus AT-SPI2 Parity & Cross-Platform Fixes (`ui.rs`, `automation.rs`)
- **Cross-Platform Accessibility Input Consolidation**:
  - Implemented native mouse click simulation under Linux via D-Bus AT-SPI2 `org.a11y.atspi.DeviceEventController` (`GenerateMouseEvent`), guaranteeing Wayland and X11 parity without mandatory shell tool dependencies.
  - Resolved multi-platform compiler warnings and errors on macOS and Linux (type-safe `AsWindowTarget`, dummy `HWND` traits, and `VIRTUAL_KEY` handling).

---
N
## [0.8.5] - 2026-11-18

### 🐧🍎 Pure-Rust Cross-Platform Parity & Zero-Python Architecture (`automation.rs`, `ui.rs`, `ocr.rs`)
- **Native Linux D-Bus & AT-SPI2 Integration (`zbus`)**:
  - Completely eliminated external Python helper scripts and introspector dependencies for UI discovery and accessibility inspection on Linux.
  - Integrated direct D-Bus communication via `zbus::blocking`:
    - Automated discovery of the accessibility bus address (`org.a11y.Bus` -> `GetAddress`) with seamless fallback to `AT_SPI_BUS_ADDRESS`.
    - Pure-Rust tree traversal querying `org.a11y.atspi.Accessible` (roles, names), `org.a11y.atspi.Component` (`GetExtents` screen coordinates), and `org.a11y.atspi.Text` (`GetText`), achieving sub-millisecond element harvesting.
    - Native MPRIS D-Bus media session discovery and pause control (`org.mpris.MediaPlayer2.*`) for background audio isolation without shell commands.
- **Native macOS CoreGraphics & Accessibility Parity (`AXUIElement`, `CGEvent`)**:
  - Replaced external Python automation wrappers with direct Cocoa and CoreGraphics FFI bindings (`ApplicationServices`, `CoreGraphics`, `CoreFoundation`).
  - Real-time focused element tracking and bounding box inspection via `AXUIElementCreateSystemWide`, `AXUIElementCopyAttributeValue`, and `AXValueGetValue` (`kAXValueCGPointType`, `kAXValueCGSizeType`).
  - Zero-latency native input simulation for mouse events (`CGEventCreateMouseEvent`) and keyboard interactions (`CGEventCreateKeyboardEvent`) with full Unicode character string injection (`CGEventKeyboardSetUnicodeString`).
  - In-memory screen capture via `CGWindowListCreateImage` and Apple Vision (`VNRecognizeTextRequest`) hardware-accelerated on Apple Silicon M1-M4 Neural Engine (ANE).

### 🧠 Vulkan Memory Allocation Fix & CPU VLM Safety Defaults (`local_llm.rs`, `main.rs`)
- **Vulkan Memory Allocation & Initial Loading Crash Guard**:
  - Fixed startup race conditions and heap/VRAM allocation faults when loading local GGUF models on Vulkan-enabled graphics cards.
  - Protected `LlamaModel::load_from_file` inside `std::panic::catch_unwind`: automatically falls back to multi-threaded CPU inference if Vulkan layer allocation fails or device VRAM is exhausted.
  - Deferred initial local LLM preloading until after `eframe`/`egui` completes its first frame presentation, preventing thread contention on early message pump initialization.
- **Vision-Language Models (VLM) on CPU by Default**:
  - Configured `VLM_GPU_LAYERS` to default to `0` (CPU execution) for multimodal vision grounding models (`Qwen2-VL-2B`, `Qwen2.5-VL-7B`).
  - Prevents VRAM collisions and out-of-memory crashes when running both local text LLMs and multimodal vision grounding simultaneously on consumer GPUs.

---

## [0.8.4] - 2026-11-17

### 🖱️ Contextual Menu & Egui Widget ID Clash Fix (`overlay.rs`, `main.rs`)
- **Resolution of Duplicate Context Menus & Debug ID Collision (`c8c290c`)**:
  - Fixed red debug alert box (*"First use of WidgetID / Second use ID clashes"*) occurring on right-clicking the chat input.
  - Disabled native `egui::TextEdit` context menu via `.show_context_menu(false)` inside `render_accessible_input`.
  - Removed redundant `.context_menu()` invocation on the input response in `main.rs`, centralizing accessible clipboard actions (Copy, Cut, Paste, Clear) within `overlay.rs`.

### 🧠 LLM Response Repair & Prompt Processing (`local_llm.rs`, `agent_backend.rs`)
- **Inference Robustness & Parsing Guards (`f75a944`)**:
  - Fixed JSON extraction issues on local model generations: reinforced streaming parser (`StreamingJsonNarration`) and unclosed field handling (`repair_narration_field`).
  - Prevented infinite loops and runaway passes by strictly resetting `next_passes = 0` whenever an action array is empty or when providing complete descriptive analyses.
  - Sanitized escaped single quotes and raw line breaks to ensure valid JSON payload reconstruction.

### ♿ Motor Disability Ergonomics & Adaptive Keyboard Visibility (`main.rs`, `virtual_keyboard.rs`, `tts.rs`)
- **Context-Aware Keyboard Action Bar Icon (`f7cebef`)**:
  - Conditionally displays the virtual keyboard launcher button (`⌨`) in the main action bar only when motor disability presets (`MotorSwitch`, `Tremor`) or switch access navigation are enabled, or when the keyboard floating card is open.
  - Refined prosodic punctuation pauses between speech synthesis segments to prevent cutting off words during assistive navigation.

### 👁️ VLM Presets & Vision Grounding (`local_llm.rs`, `ocr.rs`, `app_settings.rs`)
- **Dedicated Multimodal Model Presets (`bff5fd6`)**:
  - Isolated Vision-Language Models (`VLM_PRESETS`) from text-only LLMs with independent preset selection in the LLM Settings tab:
    - **Qwen 2 VL 2B Instruct** (`Qwen2-VL-2B-Instruct-Q4_K_M.gguf`, ~1.5 GB).
    - **Qwen 2.5 VL 7B Instruct** (`Qwen_Qwen2.5-VL-7B-Instruct-Q4_K_M.gguf`, ~4.7 GB).
  - Visual GUI grounding support: automatic detection and bounding-box discovery of unlabelled icons, hamburger menus, and HTML5 canvas controls without text labels.

### ⌨️ Adapted Virtual Keyboard & Word Prediction (`virtual_keyboard.rs`, `floating_window.rs`)
- **Single-Switch & Dwell Accessible Keyboard**:
  - Floating card viewport (`FloatingContentType::VirtualKeyboard`) featuring two-stage hierarchical auto-scanning (Row ➔ Key) with customizable dwell and keypress intervals.
  - Dynamic word prediction bar proposing contextual vocabulary and high-frequency communication words.
  - Action bar shortcuts: instant TTS text voicing (`Speak`), direct prompt submission to agent chat (`Chat`), clipboard pasting into foreground external applications (`Insert`), and clearing.

### 🌐 Full Internationalization & Complete Locale Coverage (`locales/*.json`, `virtual_keyboard.rs`, `instrument.rs`)
- **Exhaustive Multi-Language Dictionary & Layout Parity (`9892441`)**:
  - Localized letter frequency arrangements and prediction dictionaries across all 9 supported languages: French, English, German, Spanish, Italian, Portuguese, Russian, Japanese, and Chinese.
  - Full translation coverage for keyboard action labels, musical instrument sound banks, settings modals, and accessibility presets.

---

## [0.8.3] - 2026-11-16

### 🛑 Deadlock Elimination, UIA Timeouts & Performance Guards (`automation.rs`, `ui.rs`, `commands.rs`, `window_util.rs`)
- **Win32 Cross-Thread Input Deadlock Prevention (`force_foreground_window`)**:
  - Fixed critical thread hang (`STATUS_APPLICATION_HANG` / `0xcfffffff`) caused by incorrect cross-thread message queue attachment in `force_foreground_window`.
  - The calling thread now cleanly attaches its input queue to the foreground window thread (`AttachThreadInput(current_thread_id, fg_thread_id, 1)`), avoiding circular wait deadlocks between Libertide's GUI message pump and external targets (e.g., Google Chrome).
- **UIA Transaction Timeouts (`IUIAutomation2`)**:
  - Configured strict connection and transaction timeouts (`SetTransactionTimeout(150)`, `SetConnectionTimeout(150)`) via `IUIAutomation2` on polling focus checkers (`has_focused_text_input`, `has_focused_textarea`), ensuring uncooperative background windows cannot stall the main UI loop.
  - Bounded viewport traversal timeouts (`800 ms`) in `extract_scrollable_viewports_content`.
- **Combinatorial Subtree Explosion Fix (`extract_inner_text`)**:
  - Replaced $O(N^2)$ recursive deep DOM exploration (`TreeScope_Descendants`) with shallow element child iteration (`TreeScope_Children`), resolving severe hangs on complex web renderers (e.g., YouTube video comment sections).
- **Elimination of Redundant Scroll Summaries (`AgentAction::Scroll`)**:
  - Removed duplicate synchronous `summarize_screen_state` execution within `execute_system_actions` during scroll events, eliminating double RPC round-trips before agent backend re-evaluation.
- **GDI Redraw Thrashing Guard (`clear_screen_numbered_badges`)**:
  - Added early-exit state validation to avoid clearing and blitting the transparent layered GDI overlay on every frame when no overlays or badges are active.

### 🧠 Local LLM Reloading, GPU Diagnostics & Inference (`local_llm.rs`)
- **Runtime Engine Invalidation & Dynamic Reload**:
  - Added engine cache invalidation upon preset selection changes, forcing `LOCAL_ENGINE` to cleanly re-instantiate when switching local GGUF models.
- **GPU Acceleration Diagnostics & Prefill Tuning**:
  - Reinforced Vulkan offload state tracking (`gpu_enabled`) and layer allocation telemetry during startup.
  - Optimized micro-batching (`n_batch = 512`) and thread allocation logic for balanced GPU/CPU chunked prefill execution.

### 📻 Autonomous Media Routing & Web Navigation (`local_llm.rs`, `intent.rs`, `commands.rs`)
- **Streamlined Radio & Music Playback (`RadioAndMusicStream`)**:
  - Fixed autonomous stream discovery and playback execution, preventing passive stalling or search engine dead-ends when querying radio stations or music streams.
  - Automated cookie banner acceptance and short-title element targeting for web-based stream players.
- **Browser Tab Focus & Web Search Optimizations**:
  - Prioritized foreground window focus before dispatching tab selections and omnibox address bar hotkeys.
  - Cleaned intent extraction (`clean_search_query_intent`) ensuring queries avoid conversational filler phrases when triggering navigation actions.

### 👁️ Eye Tracking Ergonomics, Illumination & Pitch Compensation (`eyetracking.rs`, `main.rs`)
- **Physical Switch Click Integration (`Enter` Gaze Click)**:
  - Implemented physical switch/keyboard `Enter` key binding (`request_gaze_click`, `perform_system_gaze_click`) to trigger instant system clicks at the current gaze coordinates.
  - Integrated post-click ocular freeze (`freeze_gaze`) to stabilize gaze position and prevent drift during selection confirmation.
- **Ambient Illumination Compensation ("Anti-Sun" Glare Filter)**:
  - Added Retinex and Self-Quotient filtering (`direct_preprocess_l2cs_with_illumination`) with corneal specular reflection (glint) suppression.
  - Vectorial horizontal and vertical lighting gradient bias calculation, counteracting artificial gaze traction caused by uneven lateral sunlight or room spots.
- **Automated Camera Pitch & Tilt Calibration**:
  - Added configurable camera pitch offset (`EYE_CAMERA_PITCH_OFFSET`, `get_camera_pitch_offset`, `set_camera_pitch_offset`) to calibrate mounting tilt above or below desktop monitors.
  - One-click instant tare (`tare_camera_pitch_to_current_gaze`) aligning the neutral pitch coordinate to the user's relaxed forward gaze.
- **Model Distribution Mirrors**:
  - Expanded neural eye tracking weights download mirrors for `L2CSNet_gaze.onnx` across official Hugging Face and GitHub release endpoints.

### 🛑 Camera & Microphone Resource Cleanliness (`audio.rs`, `eyetracking.rs`)
- **Graceful Hardware Worker Termination**:
  - Ensured video capture streams (`nokhwa`) and audio input devices reliably terminate and release camera/microphone OS handles on escape or mode toggle.

### 🌐 Internationalization & Locales (`locales/`)
- **Updated Locale Strings**:
  - Enriched localized dictionaries for new eye tracking settings, tare calibration buttons, and audio status indicators.

---

## [0.8.2] - 2026-11-14

### 🎯 Hardware Eye Tracker Interoperability & OpenGaze / OpenTrack (`eyetracking.rs`, `app_settings.rs`)
- **Seamless Hardware Eye Tracker Support (Tobii, GazePoint GP3, Pupil Labs, The Eye Tribe, OpenTrack)**:
  - Added native multi-backend ingestion (`EyeTrackerSource`): users can now toggle between standard webcam AI inference (`WebcamNeural`) and dedicated high-frequency hardware trackers (`OpenGazeTcp` on port 4242, `OpenTrackUdp` on port 4242).
  - Direct OpenGaze XML protocol parser (`run_opengaze_client_loop`) streaming sub-millisecond gaze points at 60Hz-250Hz with 0% CPU/GPU overhead when hardware eye tracking is active.

### 👁️ Universal Webcam Eye-Tracking & Neural Gaze Control (`eyetracking.rs`, `main.rs`, `app_settings.rs`, `window_util.rs`)
- **Zero-Hardware Neural Gaze Inference (L2CS-Net ONNX Engine)**:
  - Implemented real-time 3D gaze estimation (`run_l2cs_inference`, `direct_preprocess_l2cs`) powered by L2CS-Net in ONNX Runtime (`L2CSNet_gaze.onnx`), predicting 3D head pose and eye orientation (pitch/yaw) from any standard RGB webcam without requiring specialized infrared or Tobii hardware.
  - Dynamic facial region detection (`detect_face_region`) leveraging normalized skin chrominance clustering with temporal damping, positioning eye orbits precisely at ~38% of crop height.
  - Bilinear anti-aliasing preprocessor directly converting raw camera frames (YUY2, RGB24, RGB32, NV12) into ImageNet-normalized NCHW tensors `[1, 3, 224, 224]`.
  - Dual-output Softmax expectation decoder (`decode_l2cs_binned_softmax`) converting binned logits across 90 angular bins into continuous pitch and yaw degrees.

- **One Euro 2D Jitter Filtering & Kinetic Ballistic Inertia (`OneEuroFilter2D`, `EyeTrackingController`)**:
  - Dual-speed One Euro adaptive filtering ($f_{min} = 0.70$ Hz, $\beta = 0.035$) dampening physiological micro-tremors and ocular jitter during fixations while maintaining zero perceptible lag on rapid saccades.
  - Order-2 symplectic ballistic inertia model (2 ms sub-step integration, $\omega = 20.0$ rad/s, $\zeta = 0.88$) generating natural momentum and soft deceleration towards gaze points.

- **Semantic Gaze Snapping & Target Gravity Wells (`snap_gaze_to_target_sticky`)**:
  - Sticky magnetic gravity well pulling the gaze point towards interactive buttons, hyperlinks, form inputs, and numbered badges within a configurable radius (`snap_radius`, default 95 px).
  - Temporal hysteresis margin (220 ms) preventing ocular ping-pong oscillations when gazing across dense clusters of interactive controls.

- **Multi-Mode Calibration & Instant 1-Point Dynamic Recenter (`CalibrationSession`, `GazePolynomialModel`)**:
  - 9-point screen calibration matrix mapping raw eye measurements to display pixel coordinates via biquadratic 2D polynomial regression (6 parameters) with Ridge regularization ($\lambda = 0.5$) and RMS outlier rejection (< 260 px).
  - Smooth pursuit harmonic Lissajous curve calibration (`SmoothPursuitCurve`) and instant 1-point center calibration (`recenter_center_gaze`, `recenter_to_cursor`).
  - Persistent calibration configuration saved to `models/eyetracking/calibration.json`.

- **Continuous Gaze Joystick Mode & Ergonomic Fine-Tuning (`is_eye_continuous_mode`)**:
  - Added continuous joystick vector force mode translating eye/head angle deltas into smooth proportional cursor velocity with deadzone rejection (`get_eye_joystick_threshold_a`), enabling effortless navigation on large multi-monitor setups without ocular fatigue.
  - Dual-axis inversion toggles (`EYE_INVERT_X`, `EYE_INVERT_Y`) and automated pitch camera tare calibration (`tare_camera_pitch_to_current_gaze`).
  - Physical mouse priority takeover with configurable debounce cooldown (`mouse_override_debounce`).

- **Cross-Platform Camera Driver & Live HUD Overlay (Windows / macOS / Linux)**:
  - Multiplatform video acquisition via `nokhwa` (MediaFoundation on Windows, AVFoundation on macOS, V4L2 on Linux).
  - Standalone HUD camera preview window (`show_eye_debug_floating_window`) displaying real-time eye tracking bounding boxes, pupil reticles, and 3D directional gaze rays.
  - Native cross-platform emergency stop: pressing physical `Escape` immediately disengages eye tracking and cancels calibration across all operating systems.

---

## [0.8.1] - 2026-11-12

### 🎯 Rewritten Hover Mode & Cross-Platform Parity (`main.rs`, `automation.rs`, `window_util.rs`, `ocr.rs`)
- **Complete Hover Mode Engine Rewrite & Fluid Cursor Traversal**:
  - Re-architected pointer motion tracking with responsive physical mouse delta detection and anti-jitter stabilization (`hover_cursor_still_since`, `hover_physical_mouse_moved`).
  - Real-time cross-window hover transitions: pointer movement smoothly discovers top-level root windows (`GA_ROOT`) on the fly, auto-focusing target windows and refreshing their interactive elements without requiring manual Alt+Tab or taskbar clicks.
  - Dynamic hierarchy climbing and descent (Window ➔ Zone ➔ Control) with contextual preemption and speech cancellation on rapid cursor sweeps (`hover_speech_deadline`).
- **Cross-Platform Overlay & Drawing Parity (macOS / Linux / Windows)**:
  - Native GDI drawing on Windows coupled with transparent fullscreen viewport rendering on macOS and Linux compositors via `egui::Painter`.
  - Unified high-contrast visual styling across all operating systems: vibrant 3.5 px orange active window borders, color-coded visual zone bounding boxes (`visual_zone_color`), and crisp control outlines with rounded corners.

### 🏷️ Exhaustive Window & Control Badge Narration (`main.rs`, `automation.rs`, `ui.rs`)
- **Omni-Target Voice Guidance (`build_targeted_hover_speech`)**:
  - Spoken narration across all interactive elements, reading zones, and visual OCR boxes with structural contextual awareness (e.g. *"Window 1: Notepad"*, zone headers, and relative item offsets).
  - Deduplicated announcements: automatically suppresses redundant parent zone speech when sweeping between sibling controls within the same macro-zone.
  - Direct single-press or numeric buffer targeting via numpad and top-row digits (`NUMBER_KEY_QUEUE`), backed by auto-commit timeouts (900 ms) and backspace error-correction.
  - Enhanced chunked badge navigation (`AgentEvent::NextNumberedChunk`, `AgentEvent::PreviousNumberedChunk`) with vocal range updates for dense application interfaces.

### 🪟 Advanced Window Title & System Tray Filtering (`main.rs`, `window_util.rs`)
- **System Tray & Desktop Occlusion Guards (`is_system_tray_or_desktop`)**:
  - Added filtering for shell trays, taskbar notification overflow areas, and desktop wallpaper surfaces to prevent accidental background locking or lost focus traps.
  - Automated title sanitization and fallback labelling (`"Fenêtre"` / `"Window"`) when querying untitled Win32 or Chromium top-level frames.
  - Resilient foreground management chaining `force_foreground_window`, `restore_if_iconic`, and responsive `is_window_hung` checks before dispatching UIA or click inputs.

### 👁️ Asynchronous Vision-Language Model (VLM) Grounding (`main.rs`, `local_llm.rs`)
- **Background VLM Initialization Pipeline (`init_vlm_async`, `is_vlm_grounding_enabled`)**:
  - Added non-blocking asynchronous preloading for local multimodal Vision-Language Models (VLM) during application bootstrap.
  - Offloaded heavy weight allocation and vision encoder preparation to dedicated worker threads, ensuring the UI thread remains completely responsive at 60 FPS on first boot.

### 🛠️ Stability & Audio/Dictation Enhancements (`main.rs`, `commands.rs`)
- **Trackball & Hardware Switch Input Debouncing**:
  - Refined multi-button hardware trackball ergonomics (`XButton1` dictation toggle, `XButton2` switch mode, `MButton` immediate speech cutoff) with strict timing debouncing.
- **Subtitles & Card Narration Cleanup**:
  - Synchronized card audio state transitions with live subtitles loopback capture to eliminate audio channel conflicts.

---

## [0.8.0] - 2026-11-27

### 🎵 Adapted Drum Machine & Musical Instrument (`instrument.rs`, `floating_window.rs`, `main.rs`, `types.rs`, `overlay.rs`, `local_llm.rs`)
- **Pure Procedural Synthesis & Real-Time Audio Engine (`synth_*`, `ActiveVoice`, `play_samples`)**:
  - 100% software procedural sound synthesis in real-time (zero external audio sample files required) driven by CPAL in stereo / multichannel with dynamic voice mixing (`ACTIVE_VOICES`).
  - 3 built-in sound banks:
    - `ElectroBeat`: Punchy kick with exponential pitch drop, snare combining resonance and white noise, open/closed hi-hat, clap with pre-echoes, analog sub-bass, harmonic synth leads, and cosmic laser FX.
    - `ZenMeditation`: Pentatonic chimes and bells, Tibetan singing bowl with deep harmonic modulation, and celestial resonance.
    - `RetroArcade`: 8-bit chiptune sounds (square wave leads, arpeggiated power-ups, impact noise, and victory fanfares).
  - Spatialized echo / delay effect (`echo_enabled`) and resonance filtering.
- **Motor Accessibility & Dedicated Single Switch Access (`InstrumentState`)**:
  - Giant single-switch activation bar with sequential automatic scanning (`single_switch_mode`, `auto_scan`).
  - Anti-tremor debounce filter and 4/4 rhythmic quantization (`quantize_4_4`): eliminates accidental double triggers and bounce effects caused by tremors or spasticity.
  - Automatic rhythmic backing track (`auto_beat`) locked to user-defined tempo (60 to 160 BPM).
  - Expressive sustained hold (> 1.2 s) triggering continuous Wah-Wah filter sweeps (`wah_cutoff`) and dynamic Pitch Bend (`pitch_bend`).
  - Synchronized eighth-note rhythm repeat when a key or switch remains held down.
- **Multimodal Ergonomics & Floating Viewport (`FloatingContentType::Instrument`)**:
  - 8 oversized ergonomic pads with dynamic impact halos (`pad_glow`), supporting touchscreens, mouse, Dwell pointer (`apply_dwell_to_response`), and keyboard bindings auto-adapting to keyboard layouts (AZERTY `[1..8]` / `[A..I]`, QWERTY `[1..8]` / `[Q..I]`).
  - Direct *"🎵 Rhythm"* action button in the bottom overlay action bar and quick-launch shortcut in the Accessibility settings tab.
  - Deterministic voice trigger and LLM intent routing (*"drum machine"*, *"music box"*, *"instrument"*, *"music mode"*, *"play music"*).

### 📥 Background Download & Initialization Progress Panel (`overlay.rs`, `types.rs`, `main.rs`, `audio.rs`, `local_llm.rs`)
- **Dynamic Download Progress Card (`draw_active_download_box`, `ActiveDownloadState`)**:
  - Integrated visual status card anchored at the top of the Assistance tab whenever large models or assets are downloaded in the background (Whisper GGML models, local GGUF LLMs).
  - Real-time transfer metrics: live throughput in MB/s (`speed_mb_s`), downloaded vs. total size (`downloaded_mb` / `total_mb`), and animated progress bar (`egui::ProgressBar`).
  - Automated completion notification in chat history paired with confirmation auditory earcon (`Earcon::Success`).
- **Asynchronous Event Streaming (`AgentEvent::DownloadProgress`)**:
  - Full decoupling between network download loops and background worker threads, preventing any `egui` UI thread stutters or freezes during first-launch asset provisioning.

---

## [0.7.4] - 2026-11-20

### 🧬 Voice Cloning Engine & "Click & Record" Trainer (`tts.rs`, `app_settings.rs`, `main.rs`, `audio_player.rs`)
- **Native Voice Cloning & HTTP Server Backends (`NativeVoiceCloneBackend`, `HttpVoiceCloneBackend`)**:
  - Integrated a standalone local neural voice cloning backend powered by Sherpa-ONNX and VITS Piper (`vits-piper-fr_FR-siwis-medium` for female voice and `vits-piper-fr_FR-tom-medium` for male voice).
  - Automated background downloading and extraction of ONNX models, tokens, and complete `espeak-ng-data.zip` phonetic dictionaries with C CRT assertion suppression.
  - Cloned voice gender selection and calibration (`VOICE_CLONE_GENDER`: female / male) with hot reloading.
  - Resilient composite synthesis pipeline: priority given to HTTP cloning servers (XTTS-v2 / F5-TTS / Kokoro), seamless fallback to local native Sherpa VITS engine, and transparent OS system fallback (SAPI / Desktop OneCore / Unix say).
  - Automatic peak gain normalization (`normalize_audio_samples`) and 16-bit mono PCM WAV encoding.
- **"Click & Record" Voice Trainer & Sample Stacking (`record_voice_sample`, `append_wav_file`)**:
  - Direct recording of a reference voice sample (3 to 15 seconds) persisted to `models/voice_reference.wav` without manual file handling.
  - Multi-sample stacking capability (`append_wav_file`) with prosodic separation silences (350 ms) to enrich the target voice profile.
  - Integrated audio preview player (`voice_sample_player`) to listen to the calibrated reference sample.
  - Instant automated transcription: Whisper transcribes recorded voice samples to automatically populate the reference text (`VOICE_REFERENCE_TEXT`).

### ⌨️ Hardware Switch Stabilization & Function Keys F7 / F8 / F9 / F4 (`automation.rs`, `main.rs`)
- **Reliable Global Interception via Win32 Low-Level Hook (`switch_keyboard_hook_proc`)**:
  - Fixed and prioritized accessibility function keys and physical switches:
    - `F7`: instant toggle for hover mode and switch access navigation (`ToggleSwitch`).
    - `F8` & `Pause/Break`: instant toggle for voice dictation mode (`ToggleDictation`).
    - `F9`: cyclic rotation across available voice profiles (`ToggleVoice`).
    - `F4`: instant chat history wipe, TTS speech cutoff, and context memory reset (`Clear`).
    - `Escape` / `Backspace`: action cancellation, hierarchical step-up (Element ➔ Zone ➔ Window), or emergency stop.
  - Direct event dispatching through `SWITCH_KEY_QUEUE` without event leakage to background applications, even when an external text input field is focused.
  - Accurate short-press (selection / click) and long-press (`SWITCH_LONG_PRESS_MS`, > 1,100 ms) differentiation for full navigation using a single physical switch.

### 🗣️ Dedicated Voice Settings Tab & AI Training Phrase Generator (`app_settings.rs`, `theme.rs`, `main.rs`)
- **Modularized into a Dedicated `SettingsTab::Voice` View**:
  - Streamlined voice profile selection (Denise, Henri, Hortense, Paul, Sylvie, Jean, Cloned) and voice cloning tools into a focused tab.
  - Live audio test field allowing arbitrary phrase input to audition narrator synthesis in real time.
- **AI-Powered Training Phrase Generator (`generate_new_voice_guide_phrase`)**:
  - *"✨ New phrase (AI)"* button prompting local or remote LLMs to dynamically generate phonetically balanced, natural, and diverse training sentences for voice calibration.

---

## [0.7.3] - 2026-11-14

### 📺 Twitch Channel State & Stream Metadata (`twitch.rs`, `types.rs`, `overlay.rs`, `main.rs`)
- **Advanced Stream Audience & Title Inspection (`check_channels_live_details`)**:
  - Enriched Twitch GraphQL queries (`gql.twitch.tv`) to simultaneously query live broadcast status (`is_live`), exact viewer count (`viewers_count`), stream title (`stream_title`), and broadcast settings.
  - Added `stream_title` support to `TwitchChannelItem` with dual-line rendering in channel search cards.
  - **Logarithmic Activity Color Gradient (`twitch_live_activity_colors`)**:
    - Normalized color scale across audience size (from 1 to 50,000+ viewers): soft mint green, vivid neon green, electric cyan, golden amber, coral orange, up to magenta/violet for high-traffic broadcasts.
    - Dynamic pulsing glow halo (`halo_radius`, `halo_color`) around the live status indicator dot.
  - **Seamless Stream Navigation**:
    - Added direct *"🌐 Join on Twitch"* action button in the active chat header to launch the live stream in the default browser.
    - Added optional `open_stream: bool` parameter to `AgentAction::OpenTwitchChat`.

### 🪟 Window Detection, Refocus & Resilience (`commands.rs`, `agent_backend.rs`, `local_llm.rs`)
- **Native `focus_window` Action by PID and Title**:
  - Extended `AgentAction::FocusWindow` to target windows by title (`title`) or process ID (`pid`).
  - Native Win32 foreground handling chaining `AttachThreadInput`, `BringWindowToTop`, `SetForegroundWindow`, and foreground unlocking (`LockSetForegroundWindow` / `AllowSetForegroundWindow`) without altering cursor location or text selection.
- **Semantic Intent Routing & Occlusion Resilience (`CommandTag::FocusWindow`)**:
  - Introduced `FocusWindow` command tag in the LLM intent taxonomy (detecting window switching requests like *"bring to front"*, *"focus window"*, *"switch to"*).
  - **Blind Click Guardrail**: If the agent detects that target controls reside on an occluded or background window, blind clicking is prevented and an explicit `focus_window` action is issued first with `next_passes > 0`.
  - Automated rollback triggering (`undo_last_system_action`) when an action execution report flags an unreachable target or hung window.

### ⏰ Advanced Scheduler & Ethical Proactive Companion (`scheduler.rs`, `types.rs`, `overlay.rs`, `main.rs`)
- **Recurring Scheduling with Cron Expressions (`schedule_cron`, `next_cron_delay`)**:
  - Added support for periodic and cron expressions (`@hourly`, `@daily`, `@weekly`, `every 30m`, `every 2h`, `*/15 * * * *`).
  - Dynamic deadline recalculation following each trigger without timing drift.
  - Granular task removal by ID (`CancelScheduledTask { id }` / `cancel_scheduled_task_by_id`).
- **Heuristic Reminder Labeling (`generate_task_label`)**:
  - Automatic syntactic cleanup of prompt formulas (*"Remind me to..."*, *"Timer for..."*) to generate concise labels for UI displays and voice announcements.
- **Active Timers & Reminders Dashboard (`draw_active_reminders_box`)**:
  - Interactive card in the Assistance tab displaying running timers and cronjobs, task labels, real-time progress bars, dynamic countdowns, and quick-cancel buttons with Click & Dwell support.
- **Proactive Companion Loop (`spawn_proactive_companion_loop`)**:
  - Background thread delivering periodic wellness check-ins (~22 minutes with natural ±3 min jitter) cycling through 5 focus themes:
    - `CareAndComfort`: hydration, posture, and eye rest suggestions.
    - `KnowledgeAndQuestions`: science, history, and technology curiosities.
    - `EmotionalSupportAndEmpathy`: empathetic daily check-ins.
    - `RadioAndMusicStream`: ambient audio suggestions and calm breaks.
    - `ChattyAndEthicalCompanion`: lighthearted and positive reflections.
  - Strict user activity awareness: automatic loop suspension if the user is typing, in dictation mode, under emergency stop, or if the agent is already busy.

### 🧠 Expanded LLM Taxonomy & Web Synthesis (`local_llm.rs`, `types.rs`)
- **Expanded to 42 Specialized CommandTags**:
  - Added semantic tags: `WebpageAnalysis`, `KnowledgeAndQuestions`, `ClarificationRequired`, `UnintelligibleOrNoise`, `CorrectionOrDisagreement`, `AgentIdentityAndCapabilities`, `EmotionalSupportAndEmpathy`, and `ChattyAndEthicalCompanion`.
- **Dedicated Webpage Content Analysis (`WebpageAnalysis`)**:
  - Instant heuristic classification of page reading and summarization requests (*"analyze the page"*, *"what is this site about"*, *"summarize this article"*).
  - Automatic extraction of DOM text content projected directly into floating Markdown cards (`show_floating_card`).

---

## [0.7.2] - 2026-11-07

### ♿ Cumulative Accessibility Profiles & Voice Selector Migration (`app_settings.rs`, `main.rs`, `locales/`)
- **Cumulative Disability Presets (`57a31a9`)**:
  - Added multi-selection and cumulative adaptation presets (`DisabilityPreset::Visual`, `MotorSwitch`, `Tremor`, `Cognitive`) combining high-contrast themes, dynamic font scaling, switch debounce, and dwell timings.
  - Added a "Solo" profile activator (`a11y_preset_solo`) and global reset (`a11y_reset_presets_btn`) with persistence in `DISABILITY_PRESETS`.
  - **Voice Selection Moved to Settings**: Removed the voice toggle button from the main bottom action bar (reducing clutter to 6 WCAG AAA buttons) and integrated a narrator voice selector in the Accessibility tab with full Dwell, Click, and Tab/Space keyboard support.
  - Comprehensive translation across all 9 locales (`fr`, `en`, `de`, `es`, `it`, `pt`, `ru`, `ja`, `zh`).

### 🔔 Asynchronous Wake & Focus Watcher (`main.rs`)
- **Event Wake Watcher Worker (`c5e05bc`)**:
  - Implemented background event listener thread (`spawn_event_wake_watcher`) monitoring agent events (`NarrationStart`, `ReplaceNarration`, `TwitchChatReceived`, `VoicePromptReady`).
  - Automatically restores, un-minimizes (`SW_RESTORE`), and brings the Libertide overlay window to foreground when agent answers, Twitch messages, or voice prompts are triggered.

### ⚙️ Modular Architecture & Settings Refactoring (`app_settings.rs`, `main.rs`, `locales/`)
- **Codebase Modularization (`c5d8272`)**:
  - Extracted settings view and configuration management into `app_settings.rs`.
  - Modularized switch access handling, locale detection, and intent taxonomies across localized intent files.
  - Improved Tab navigation order and accessible focus indicators for modals and dropdowns.

### 🌐 Enhanced Webpage & Document Context Extraction (`overlay.rs`, `ui.rs`)
- **Deep Webpage & Context Analysis (`d6f79ca`)**:
  - Integrated `extract_window_context_meta` leveraging UI Automation `UIA_DocumentControlTypeId` and `extract_web_document_text` to sample DOM page text (up to 1,500 chars) for browser windows.
  - Integrated terminal buffer extraction and document title metadata injection directly into LLM navigation zone reasoning (`analyze_navigation_zones_with_llm`).

### 🎨 UI Contrast & Increased Generation Quotas (`theme.rs`, `overlay.rs`, `local_llm.rs`)
- **Opaque Selectboxes & Dropdowns (`d138ad5`)**:
  - Fixed transparency bleed-through on `egui::ComboBox` popups and dropdown menus by enforcing opaque theme fills (`window_fill`, `control_bg`).
- **Expanded LLM Output Token Limits (`d138ad5`)**:
  - Increased token generation ceilings for richer webpage analyses, summaries, and complex multi-step accessibility DOM reasoning.

---

## [0.7.1] - 2026-11-06

### 🎙️🖱️ Devices & Hardware Detection (`devices.rs`, `main.rs`)
- **Input Device & Microphone Management**:
  - Enumeration and selection of audio input microphones with automatic detection of the system default microphone (`list_microphones`, `get_default_microphone`, `set_active_microphone`).
  - Cross-platform detection of hardware pointing devices (optical mice, ergonomic trackballs, touchpads, digitizers/styluses, and touchscreens).
  - Added a dedicated **🎙️ Devices** tab in settings with a live refresh button (`refresh_devices`).
  - Built-in guide for trackball and ergonomic mouse hardware shortcuts (Button 4: voice dictation, Button 5: hover/numbered badges, Middle click: immediate TTS cutoff).

### 🌐 Exhaustive Internationalization & i18n Keys (`locales/*.json`, `main.rs`)
- **Full Translation of Advanced Settings**:
  - Complete localization of the **LLM Providers** tab: enable toggles, primary active badge, API endpoint, local GGUF model management (download, status, deletion).
  - Localization of **Single Switch (Switch Access)** settings: long-press threshold (Back / Exit), debounce filtering (spasticity).
  - Localization of hover dwell gauge timing (**Dwell**): progress bar appearance delay, immediate mode.
  - Localization of the **Macros** tab: creation, labels, tooltips, error messages, and active list management.
  - Harmonized translations across all 9 languages (`fr`, `en`, `de`, `es`, `it`, `pt`, `ru`, `ja`, `zh`) and fixed JSON syntax (`es.json`).

### 🎯 Hover Mode, Colored Markers & Window Rendering (`window_util.rs`, `ocr.rs`, `main.rs`)
- **Colored Visual Markers & Hover Ergonomics**:
  - Assignment of a palette of bright, high-contrast colors (`visual_zone_color`) to differentiate each visual zone and its target elements on screen.
  - Automatic hiding of the main overlay when hover mode is activated (`is_hidden = true`) with mouse passthrough toggling so as not to obstruct the work view.
  - Fixed rendering of OCR bounding boxes within the active window marker (`enrich_targets_with_ocr`).

### 🧠 Local Model Resilience & UI Thread Smoothness (`local_llm.rs`, `agent_backend.rs`, `main.rs`)
- **Asynchronous Decoupling of LLM Configuration**:
  - Offloading of local model loading/initialization (`init_local_llm`, `set_active_preset`) off the `egui` rendering thread, eliminating UI freezes and stutters when changing settings.
- **Context and Max Tokens Safeguarding**:
  - Adjusted generation quotas and input token budgets to prevent context overflows on local GGUF models.
  - Improved resilience of the streaming JSON parser against truncated or atypical responses.
  
---
## [0.7.0] - 2026-11-12

### 🐧 Wayland Screen Capture & Native Linux OCR (`ocr.rs`)
- **Native Wayland Capture Pipeline (`grim`)**:
  - Implemented `capture_window_wayland` utilizing `grim` to capture window and desktop geometries directly into memory as binary PPM streams (`-t ppm -`).
  - Developed high-performance pure-Rust binary PPM P6 stream parser (`parse_ppm_p6`) converting RGB payloads directly into 32-bit BGRA buffers in < 2 ms, complete with comment skipping, arbitrary whitespace handling, and 16-bit to 8-bit dynamic channel normalization.
  - Dynamic runtime display server detection: seamless automatic switching between Wayland (`WAYLAND_DISPLAY` / `XDG_SESSION_TYPE`) and X11 (`XGetImage`), ensuring visual OCR availability across all modern Linux compositors (GNOME, KDE Wayland, Sway, Hyprland).

### 🧠 Local LLM Performance & Inference Optimizations (`local_llm.rs`)
- **Context & Micro-Batching Tuning**:
  - Optimized KV-cache memory footprint and prompt evaluation speed: standard context capacity adjusted to 2048 tokens and micro-batch size locked to 512 tokens, eliminating quadratic $O(N^2)$ prefill latency bottlenecks on both GPU (Vulkan) and multi-threaded CPU.
  - **Deprecation of 32-bit Legacy Targets**:
    - Streamlined internal pointer offsets, allocations, and data alignments exclusively for 64-bit architectures (`x86_64`, `aarch64`), removing legacy 32-bit overheads.

### 🗣️ Transparent Navigation & Polite Ethical Companion (`local_llm.rs`, `agent_backend.rs`)
- **Transparent Screen Narration (Zero UI Clutter)**:
  - Implemented strict non-recitation prompt constraints: the agent is explicitly prohibited from describing technical interface components, reciting button names, listing dropdowns, or enumerating `#N` badge numbers in `"narration"`.
  - Screen controls are now used strictly for mechanical execution in `"actions"`, keeping spoken dialogue natural, fluid, and focused exclusively on the user's intent.
- **Polite, Ethical & Empathetic Companion Persona (`ChattyAndEthicalCompanion`)**:
  - Integrated warmth, lucidity, and conversational politeness into system prompts: the assistant acknowledges greetings cheerfully, converses naturally without dissecting the screen unprompted, and maintains ethical companionship while prioritizing actionable system tasks.
  - Expanded universal intent taxonomy to **38 CommandTags** (`resolve_query_tags`), standardizing prompt structures between local SLMs and remote cloud providers.

### 💻 Console Flags & Process Management Consolidation (`commands.rs`, `autostart.rs`, `fs_util.rs`)
- **Unified Process Creation Flags (`CREATE_NO_WINDOW` vs `CREATE_NEW_CONSOLE`)**:
  - Standardized Win32 process creation flags across command execution modules, preventing transient terminal windows and console flicker when executing background automation tasks, queries, or registry calls.
  - Cleaned up parameter header bounds and argument formatting when launching interactive shells (`cmd.exe`, `powershell`, `wt.exe`).

### 🧪 Audio Pipeline Unit Testing & Regression Guards (`audio.rs`)
- **Unit Test Suite Integration (`#[cfg(test)]`)**:
  - Added tests for `ContinuousResampler` verification (`test_continuous_resampler_downsample`), validating anti-aliasing lowpass filtering and cubic Catmull-Rom interpolation down to mono 16 kHz.
  - Added tests for Whisper silence hallucination and background noise suppression heuristics (`test_is_hallucination_or_noise`).

---
## [0.6.8] - 2026-11-08

### 🧠 Local LLM Lineup Overhaul & 1B Specificities Deprecation (`local_llm.rs`, `types.rs`, `main.rs`)
- **Deprecation & Clean-up of Sub-1B & 1B Constraints**:
  - Completely removed ultra-lightweight sub-1B models (Qwen 0.5B) and stripped-down prompt workarounds (`Tier1B` heuristic forks) that restricted reasoning complexity.
  - Unified local model tiers (`ModelTier::Local` vs `ModelTier::Remote`) to guarantee deterministic JSON formatting and prevent truncated reasoning passes.
  - Standardized default local model to **Qwen 2.5 1.5B Instruct** (`qwen2.5-1.5b-instruct-q4_k_m.gguf`, ~986 MB).
  - Expanded high-capacity local model lineup up to 7B/8B in `Q4_K_M` quantization:
    - **Qwen 2.5 7B Instruct** (~4.7 GB, advanced autonomous reasoning and complex DOM planning).
    - **Meta-Llama 3.1 8B Instruct** (~4.9 GB, high-precision instruction following).
  - **Asynchronous Preloading & Disk Space Management**:
    - Added `init_local_llm`: preloads the active GGUF model into VRAM/RAM during application boot.
    - Added `delete_preset_model`: one-click deletion of unused local GGUF models directly within the Settings dialog to reclaim disk space.

### 🧭 Universal Modular LLM Router & 32 Semantic Domains (`local_llm.rs`, `main.rs`)
- **Dynamic Intent Classification & Modular Prompt Injection**:
  - Replaced monolithic, token-heavy system prompts with a targeted modular router (`CommandTag`) covering **32 specialized accessibility & interaction domains**:
    - Core navigation & web: `WebNavigateOrSearch`, `NavigateInWebpage`, `BrowserTabNavigation`, `RadioAndMusicStream`, `VideoAndEntertainment`, `TravelAndFlightBooking`, `EcommerceAndShopping`.
    - Accessibility & specialized care: `MotorAndSwitchAccess`, `VisualAccessibility`, `LockedInAndEyeTracking`, `TremorAndSpasticityFilter`, `NeurodivergentAndSensoryCalm`, `AacSymbolCommunication`, `VitalCareAndCaregiverAlert`, `CareAndComfort`, `CognitiveAndClarity`.
    - Productivity & dev: `CodeAndDevelopment`, `CommunicationAndMessaging`, `FileManagementAndExplorer`, `ScheduleTask`, `TextInputOrDictation`.
  - **Fast Deterministic Intent Classifier (`fast_classify_intent`)**:
    - Zero-latency heuristic pre-classification catching domain-specific keywords and regular patterns prior to LLM evaluation.
    - Automatic synergistic domain expansion (e.g., `RadioAndMusicStream` automatically mounts `NavigateInWebpage`, `ClickElementOrButton`, and `SetVolumeOrMuteUnMute`).
  - **Strict Multi-Lingual Enforcement (`lang_name`)**:
    - System prompts dynamically enforce the user's active locale across all outputs, preventing English leaks when parsing foreign web pages.

### 🛠️ Robust JSON Repair Pipeline & Guardrails for Local Models (`local_llm.rs`)
- **Automated Output Sanitization Engine**:
  - Implemented `repair_actions_field`, `repair_single_action_item`, and `clean_action_target_str`:
    - Automatically repairs malformed JSON syntax produced by small language models (unquoted attributes, missing object wrappers, unescaped single quotes `\'`, or invalid colon separators inside arrays).
    - Strips UI element type indicators (e.g. `[bouton]`, `[lien]`, `[onglet]`) and `#ID` prefixes from action targets so that native automation handlers receive clean text labels.
  - **Programmatic Loop Breaker & Auto-Stop**:
    - If the model emits an empty `actions` array (`[]`), `next_passes` is automatically forced to `0` to prevent indefinite exploratory loops.
    - Consecutive repeat-action detector halting execution when identical actions are cycled across reasoning passes.

### ⚙️ Inference Prompt Customization (`LocalLlmOptions`, `theme.rs`, `main.rs`)
- **Fine-Grained Context Controls**:
  - Added user-configurable inference flags persisted in `.env`:
    - `LOCAL_LLM_MINIMAL_MODE`: switches between concise and full prompt instructions.
    - `LOCAL_LLM_ACTIVE_WIN_ONLY`: isolates foreground window context to reduce prompt token footprint.
    - `LOCAL_LLM_FEEDBACK`: toggles injection of execution reports from previous steps.
    - `LOCAL_LLM_HISTORY`: toggles multi-turn conversation memory vs single-query isolation.

---
## [0.6.7] - 2026-10-30

### 🧠 Embedded Local LLM Engine & Offline Inference (`local_llm.rs`, `main.rs`, `types.rs`)
- **Native integration of llama.cpp (`llama-cpp-2`)**:
  - Local and 100% offline execution of language models in GGUF format, guaranteeing absolute data confidentiality, zero third-party API costs, and no network dependency.
  - Manager of quantized model presets in `Q4_K_M` with automatic system prompt selection (ChatML vs Llama 3):
    - **Qwen 2.5 0.5B Instruct** (~398 MB, sub-1B ultra-responsive for modest configurations).
    - **Llama 3.2 1B Instruct** (~770 MB).
    - **Qwen 2.5 1.5B Instruct** (~986 MB).
    - **Llama 3.2 3B Instruct** (~2.0 GB).
    - **Qwen 2.5 3B Instruct** (~1.9 GB).
  - Automated background downloading from Hugging Face with resume support (`.tmp`), interactive progress bar (`AgentEvent::DownloadProgress`), and real-time throughput metrics.
- **JSON Streaming & Zero-Latency TTS Pipelining (`StreamingJsonNarration`)**:
  - Incremental JSON stream parser extracting the `"narration"` key token by token during inference.
  - Real-time transmission of completed sentences to the speech synthesis engine (`TtsCommand::Enqueue`), eliminating the waiting delay before speech begins.
  - Repetition penalty handling (`repeat_penalty = 1.15`) over a sliding window of 64 tokens and early stopping as soon as the root JSON structure closes.

### ⚡ Windows GPU Hardware Acceleration & CI/CD Pipeline (`local_llm.rs`, `rust-windows.yml`, `Cargo.toml`)
- **Native Vulkan acceleration support**:
  - Full offloading of model layers to the graphics processor under Windows (`LLAMA_GPU_LAYERS`, 99 layers offloaded to VRAM by default).
  - Graceful fallback mechanism to multi-threaded CPU inference in the absence of a dedicated GPU or incompatible driver.
  - Optimized prompt ingestion in chunks (*chunked prefill*: batch of 2048 tokens on GPU / 1024 on CPU).
- **GitHub Actions CI/CD automation (`rust-windows.yml`)**:
  - Integration of the Vulkan SDK and Ninja via Chocolatey on the `windows-latest` build environment.
  - Compilation of tests and distribution binaries with the `--features vulkan` flag.

### ⚙️ Local Model Management in Settings (`main.rs`, `theme.rs`)
- **Dedicated user interface (`SettingsTab::LlmProvider`)**:
  - Interactive radio selector listing each local model, its disk footprint, and its installation status (`✅ Ready` / `⚠️ Not downloaded`).
  - One-click download with display of percentage, megabytes transferred, and download speed.
  - Persistence in `.env` (`LOCAL_LLAMA_MODEL`, `LOCAL_LLAMA_PRESET`, `LLM_PROVIDER=Local`).


---
## [0.6.6] - 2026-11-06

### 🧠 100% Offline Local LLM Engine: Qwen 2.5 0.5B Instruct
- **Zero-API Key On-Device Reasoning**:
  - Integrated the ultra-lightweight **Qwen 2.5 0.5B Instruct** GGUF model (`qwen2.5-0.5b-instruct-q4_k_m.gguf`, ~398 MB) for private, zero-latency local agent execution.
  - Enables full autonomous multi-pass planning, UI navigation, and query processing completely offline without internet access or third-party cloud API fees.
  - Integrated one-click background download and local cache management directly inside the Settings dialog (`SettingsTab::LlmProvider`).
  - Native GPU acceleration support with automatic graceful fallback to multi-threaded CPU inference.

### ⏱️ First-Launch Ergonomics & Opt-In Dwell
- **Disabled Dwell Time by Default (`dwell_millis = 0`)**:
  - Set default dwell duration fallback to `0 ms` on fresh installs when no environment variable or `.env` setting exists.
  - Completely disables dwell auto-clicking out of the box, preventing accidental activations and visual gauge popups during initial exploration.
  - Users can enable and customize dwell timing anytime via the Settings slider (from 0 to 2,500 ms).

### 📖 Documentation & Setup Guides (`README.md`)
- **Comprehensive Offline & Subtitle Coverage**:
  - Documented setup instructions for the local Qwen 2.5 0.5B model in the configuration steps.
  - Added complete voice command references and workflow guides for live system audio subtitles (`Live Subtitles`) with loopback equalization.

---
## [0.6.5] - 2026-11-05

### ⚡ UI Automation Caching & High-Performance Scanning (`ui.rs`)
- **Batch COM Property Prefetching (`IUIAutomationCacheRequest`)**:
  - Implemented `IUIAutomationCacheRequest` paired with `FindAllBuildCache` in `list_interactive_elements`.
  - Pre-fetches the 11 most frequently queried UIA properties in a single cross-process round-trip (`UIA_ControlTypePropertyId`, `UIA_NamePropertyId`, `UIA_BoundingRectanglePropertyId`, `UIA_ClassNamePropertyId`, `UIA_IsOffscreenPropertyId`, `UIA_LocalizedControlTypePropertyId`, `UIA_AutomationIdPropertyId`, `UIA_HelpTextPropertyId`, `UIA_ItemTypePropertyId`, `UIA_ItemStatusPropertyId`, `UIA_IsKeyboardFocusablePropertyId`).
  - Reduces UI element tree scanning time by up to ~80% on complex DOM layouts, web renderers, and heavy desktop applications.

### 🔊 Safe Core Audio Session Management (`ui.rs`)
- **Typed Windows Media COM Interfaces**:
  - Completely replaced fragile manual vtable pointer arithmetic and unsafe `transmute` calls in `mute_other_audio_sessions`.
  - Adopted strongly-typed COM interfaces from `windows::Win32::Media::Audio` (`IMMDeviceEnumerator`, `IAudioSessionManager2`, `IAudioSessionControl2`, `ISimpleAudioVolume`), guaranteeing ABI safety and cross-runtime stability.

### ✍️ Zero-Latency Dictation & Fast Clipboard Injection (`commands.rs`)
- **Instant Text Insertion (`set_clipboard_text` + `send_paste`)**:
  - Replaced the character-by-character keypress loop in `AgentAction::Dictate` with high-speed clipboard injection followed by paste simulation.
  - Eliminates multi-second delays when inserting large text passages, dropping execution time to under 40 ms while strictly preserving Unicode formatting.
  - Kept character-by-character fallback typing exclusively for terminal and console windows.

### 🧹 Native Windows FFI Consolidation (`ocr.rs`, `sensors.rs`, `window_util.rs`)
- **Removal of Manual `extern "system"` Blocks**:
  - Replaced ad-hoc `extern "system"` definitions with official typed bindings from the `windows` crate.
  - Migrated `GetDIBits` (`ocr.rs`), `GetLocalTime`, `GetSystemPowerStatus`, `GlobalMemoryStatusEx` (`sensors.rs`), and `SystemParametersInfoW` (`window_util.rs`), ensuring uniform error handling (`Result`/`BOOL`) and struct alignment.

### 🌐 Subtitles & Floating Window Internationalization (`locales/`, `floating_window.rs`, `audio.rs`, `main.rs`)
- **Translated Subtitles & Real-Time Audio Localization**:
  - Added multi-language subtitle translation support for system audio loopback capture.
  - Dynamic localization of floating analytical cards, modals, and narrator buttons.

### ⏱️ Dwell Delay Refinement & Ergonomics (`main.rs`, `theme.rs`)
- **Configurable Dwell Timing & Activation Cooldown**:
  - Refined dwell delay progression and visual timing curves across floating cards and overlay controls.
  - Smoothed target acquisition to prevent accidental triggers during rapid cursor transit.

### 🔒 Network & TLS Security (`Cargo.toml`)
- **Rustls Integration**:
  - Transitioned HTTPS/networking backend to pure-Rust `rustls` for improved TLS connection security, reduced binary footprint, and cross-platform compilation reproducibility.

---
## [0.6.4] - 2026-11-04

### 🎙️ Live System Audio Subtitles & Spectral Equalizer (`audio.rs`, `floating_window.rs`, `main.rs`, `commands.rs`)
- **Real-Time Loopback Audio Captioning**:
  - Continuous real-time audio captioning of system output sound (media players, browser streams, YouTube, Twitch, Netflix, video conferences).
  - Dynamic standalone floating viewport (`FloatingCard`, `FloatingContentType::Subtitles`) designed for high contrast and readibility with dark background and enlarged typography.
  - **16-Band Spectral Equalizer (`compute_spectrum_16`)**:
    - Animated real-time frequency visualizer across 16 frequency bands (80 Hz to 9.5 kHz) with adaptive smoothing.
    - Chromatic frequency color grading: deep bass cyan, midrange mint emerald, and high treble warm gold.
  - Subtitle rolling history keeping recent speech blocks with one-click full transcript clipboard export.
  - Deterministic voice commands (*"sous-titres en direct"*, *"active les sous-titres"*, *"transcris le son"*, *"stop sous-titres"* and their internationalized counterparts) and agent action `AgentAction::LiveSubtitles`.

### 🐧🍎 Cross-Platform Audio Capture for Linux & macOS (`audio.rs`)
- **Multi-Platform Loopback Ingestion Pipeline**:
  - **Linux**: Automatic discovery and attachment to PulseAudio and PipeWire monitor sources (`.monitor`), with seamless fallback to CPAL default input stream.
  - **macOS**: Direct capture configuration supporting virtual audio sinks (BlackHole, Soundflower) and system loopback routes.
  - **Windows**: WASAPI loopback capture on default endpoint audio render devices.
- **Decoupled Inference Architecture**:
  - Dedicated worker thread (`live_subtitles_inference`) isolating local Whisper neural inference from the audio capture stream and UI event loop, completely eliminating stuttering, audio overruns, and interface latency.
  - Continuous lockless linear resampler (`ContinuousResampler`) converting disparate host sample rates down to mono 16 kHz without external runtime dependencies.

### ⚡ Custom Accessibility Macros & Expansion Engine (`fs_util.rs`, `theme.rs`, `main.rs`)
- **Custom Shortcut Expansion (`'raccourci' => texte complet`)**:
  - Configurable abbreviation-to-prompt substitution engine designed to reduce physical strain and vocal fatigue for motor-impaired and switch-access users.
  - Persistent JSON storage in `macros.json` (`load_macros`, `save_macros`).
  - **Smart Expansion Matching (`expand_macro_text`)**:
    - Case-insensitive exact matches and symbol prefix compatibility (`!macro`, `/macro`, `#macro`).
    - Dynamic suffix forwarding: passing additional arguments or target names (e.g., *"colis Amazon"* expands to *"[Texte macro colis] Amazon"*).
  - **Dedicated Settings Tab (`SettingsTab::Macros`)**:
    - Integrated `⚡ Macros` tab in the main settings modal.
    - Visual management interface: add new shortcut/expansion pairs with error feedback, active macro list with text truncation previews, one-click delete, and dwell-click support.
    - Acoustic earcon confirmation (`Earcon::Success`) on addition or removal.
- **Default Accessibility-Focused Macros**:
  - Replaced generic code-oriented defaults with 6 high-value daily independence macros:
    - `actu`: Daily news and major headlines concise summary.
    - `colis`: Screen order tracking and delivery status verification.
    - `aide`: Contextual explanation of on-screen elements with guided action assistance.
    - `resume`: Clear and accessible Markdown summary of the active document or web page.
    - `meteo`: Current weather conditions and day forecast.
    - `panier`: Shopping cart inspection and item breakdown before checkout.
- **Omni-Channel Voice & Text Interception**:
  - Seamless substitution both at speech recognition time (`AgentEvent::VoicePromptReady`) and upon keyboard/virtual input field submission in `OverlayApp`.
  - Compatible with local actions, system shortcuts, and multi-step LLM reasoning passes.

---
## [0.6.3] - 2026-11-02

### 🌐 Full Multilingual Localization & Internationalization (`main.rs`, `locales/`)
- **Native `rust_i18n` Engine Integration**:
  - Embedded compile-time internationalization engine (`i18n!("locales", fallback = "en")`) supporting key-based translations (`t!(...)`).
  - Comprehensive UI text externalization across tabs, action buttons, tooltips, dialogs, status badges, contextual menus, and floating card narrator actions.
  - **System & Automation Commands Internationalization (`commands.*`, `roles.*`)**:
    - Externalized all element role descriptions (*button, link, input field, textarea, tab, text reader, checkbox, dropdown, slider, media*).
    - Localized spoken target narration, badge feedback, and search failure alerts.
    - Fully localized quick action suggestions (*"Disable dictation"*, *"Clear text"*, *"Close badges"*, *"Scroll down"*).
    - Localized execution feedbacks for undo actions, context memory clearing, scheduled task cancellations, and screen analysis prompts.
    - Replaced hardcoded multilingual helper routines (`localized_speech`) with direct compiled `t!(...)` calls.
    - **Theme Profiles Internationalization (`themes.*`)**: Fully translated theme display names and accessibility descriptions across the settings combo-box and live preview cards for all 9 supported languages.
  - Dynamic system language detection (`get_system_locale_language`) with precedence resolution: `.env` / `APP_LANG` variable ➔ Win32 `GetUserDefaultLocaleName` ➔ POSIX `LC_ALL` / `LC_MESSAGES` / `LANG`.
  - Real-time voice-driven language switching: speak commands like *"passer en anglais"*, *"switch to english"*, *"passer en français"*, *"auf deutsch"*, *"en español"*, *"in italiano"*, *"em português"*, *"по-русски"*, *"日本語"*, or *"中文"*.

### ⚙️ Dedicated Language Settings Tab (`main.rs`, `theme.rs`)
- **Interactive Language Configuration Modal (`SettingsTab::Language`)**:
  - Added a dedicated **Language** tab in the main settings modal alongside *LLM Provider* and *Theme*.
  - Visual language selector supporting 10 options:
    - `auto`: System Default (Auto-detect)
    - `fr`: 🇫🇷 Français
    - `en`: 🇬🇧 English
    - `de`: 🇩🇪 Deutsch
    - `es`: 🇪🇸 Español
    - `it`: 🇮🇹 Italiano
    - `pt`: 🇵🇹 Português
    - `ru`: 🇷🇺 Русский
    - `ja`: 🇯🇵 日本語
    - `zh`: 🇨🇳 中文
  - Accessibility-compliant: compatible with direct mouse clicks and dwell-pointer triggers (`apply_dwell_to_response`).
  - Instant locale re-indexing and persistence into `.env` (`APP_LANG=<locale>`).

### 🔔 Locales & Acoustic Feedback / Earcons (`audio.rs`, `main.rs`)
- **Refined Auditory Cues (Earcons)**:
  - Added and refined acoustic notifications for language changes, microphone state transitions, and setting commits.
  - Non-visual auditory feedback confirming language adjustments in real-time without visual focus interruption.

### 📖 Documentation & Localization Guides (`README.md`)
- **Updated README & Accessibility Guides**:
  - Documented multilingual voice controls and automatic locale detection.
  - Updated setup steps and feature descriptions to reflect cross-language voice accessibility and WCAG AAA compliance.

---
## [0.6.2] - 2026-10-31

### 🔍 Dynamic Adaptive Zoom & Multi-Viewport Synchronization (`main.rs`, `floating_window.rs`, `overlay.rs`)
- **Global Scale Propagation (`zoom_factor`)**:
  - Instant scale factor synchronization between the primary container and all secondary floating OS viewports (`vp_ctx.set_zoom_factor(ctx.zoom_factor())`).
  - Real-time scale integration in native GDI accessibility badge rendering (`draw_screen_numbered_badges`): proportional sizing of badges, fonts (`Segoe UI`), border strokes, and relative offsets.
  - Interactive font size controls in the *Themes & Accessibility* settings tab (`A -`, `A +`, `100 %`) fully compatible with physical click and dwell pointer, persisted into `.env` (`FONT_SIZE` / `ZOOM_FACTOR`).
  - Maintained voice-driven adaptive zoom commands (*"zoom in"*, *"zoom out"*, *"larger text"*, *"reset zoom"*).

### 🔢 Numbered Target Navigation & AABB Anti-Overlap Engine (`automation.rs`, `main.rs`)
- **Spatial Deduplication & Element Importance Scoring (`score_element_importance`)**:
  - Introduced Axis-Aligned Bounding Box (AABB `38 × 30 px`) collision detection to eliminate overlapping badges in dense UI layouts.
  - Weighted importance ranking: text input fields and textareas take precedence over buttons, hyperlinks, tabs, and static labels.
- **Direct Numpad & Digit Queue Ingestion (`NUMBER_KEY_QUEUE`)**:
  - Low-level system-wide hook interception of numpad digits (`0x60..=0x69`) and top row numeric keys (`0x30..=0x39`) via `switch_keyboard_hook_proc`.
  - Numeric composition buffer (`numbered_input_buffer`) allowing single or multi-digit target selection, confirmed via Enter/Space or auto-committed after a 900 ms inactivity delay.
  - Backspace support (`Backspace`) to erase the last entered digit without canceling or resetting the current switch navigation step.
  - Conservative target reconciliation (`reconcile_numbered_targets`) to preserve stable badge indices across background scans, scrolls, and UI updates.

### 🪟 Window Selection Stability & Navigation Fixes (`main.rs`, `automation.rs`, `window_util.rs`)
- **First Window Selection Fix (*Go to first window fix*)**:
  - Resolved index offsetting when entering switch access mode or stepping backward to window selection (`SwitchAccessStep::Windows`).
  - The first candidate window is now reliably selected, brought into the foreground (`force_foreground_window`, `restore_if_iconic`), and outlined with the high-visibility orange frame without skipping.
  - Stabilized Escape key and single-switch long-press traversal when stepping upward through the hierarchy (Element ➔ Zone ➔ Window) while maintaining target focus.

### 🌐 Cross-Platform Parity & Robustness (`automation.rs`, `commands.rs`)
- Aligned numbered element target structures and collision avoidance mechanisms across Windows (UI Automation), macOS (JXA/Accessibility), and Linux (X11 / Wayland / AT-SPI2).
- Streamlined background target scanner pipeline (`spawn_targets_worker`) to eliminate blank frames and visual flicker during window transitions.

---
## [0.6.1] - 2026-10-29

### 🚀 First-Launch Onboarding & Hover Navigation Detection (`main.rs`)
- **First-Run Interactive Setup (`HOVER_NAV_ASKED`)**:
  - Detects the first launch of the application and persists `HOVER_NAV_ASKED=true` in `.env`.
  - Welcomes the user with a prompt translated into their system language (*"Voulez-vous activer la navigation au survol ?"*, *"Do you want to enable hover navigation?"*, etc.) spoken aloud via TTS and displayed in chat.
  - Includes quick-action suggestion chips (*"Mode survol"* / *"Non merci"*) responsive to both click/dwell and localized voice commands (*"non merci"*, *"pas maintenant"*, etc.).

### ⏱️ Dwell Timer Disabling at 0 ms (`main.rs`)
- **Complete Dwell Deactivation (`DwellState::is_enabled`)**:
  - Added `is_enabled()` to `DwellState` to verify non-zero dwell durations.
  - When `dwell_duration == 0`, `update` and `get_progress` return immediately without triggering actions or drawing progress bars.
  - `apply_dwell_to_response` falls back directly to standard physical click interactions (`response.clicked()`).
  - The settings slider now ranges down to 0 ms with explicit formatting (*"Désactivé (0 ms)"*).

### 👁️ Fixed-Eye ("Sticky Gaze") Protection & TTS Lockout (`main.rs`, `floating_window.rs`)
- **Anti-Sticky Gaze Engine (`DwellState`)**:
  - Memorizes `last_triggered_id` to prevent looping triggers while the user's eye or cursor remains stationary on an element.
  - Requires pointer departure for at least 600 ms and a 1,500 ms minimum refractory interval before re-arming the same control.
- **Extended Lockout for Text Reading (`lock_id`)**:
  - Added `lock_id(&mut self, id, duration)` to `DwellState`.
  - Applies an immediate 6-second lock when reading chat entries, Twitch messages, or floating card *"🔊 Lire"* narrator buttons, eliminating speech repetition caused by ocular jitter or prolonged gaze.

### ✍️ Fixes for Direct Input & Dictation Mode (`commands.rs`, `automation.rs`, `main.rs`)
- **Resolved Truncation of Initial Characters in Dictation Mode (`Dictate`)**:
- **Stabilized Focus and Message Queues**: Increased the delay to 120 ms when restoring external focus (`restore_external_focus_target`), ensuring that target windows (Win32, Chromium, Electron, Java Swing, Notepad) have fully processed `WM_ACTIVATE` and `WM_SETFOCUS` before the first keystroke is sent.
- **Adjusted Character Injection Cadence**: Set the keystroke interval to 10 ms per Unicode character (`send_char_unicode`) and 25 ms for line breaks, preventing dropped keystrokes during high CPU load or when message queues are slow.
- **Automatic Deactivation of Windows Menu Mode (`VK_MENU`)**:
- Removed redundant Alt key trigger when the target window is already in the foreground (`GetForegroundWindow() == hwnd`).
- Immediately sends a `VK_ESCAPE` after bringing the window to the foreground to prevent the Windows menu bar from being inadvertently activated by the Alt key.
- **Comprehensive, Bidirectional Dictation Mode Announcements**:
- Added `enter_dictation_mode`: notifications are now displayed in the chat and spoken aloud via the narrator (TTS). Includes context-aware quick suggestions (e.g., *"Disable dictation"*, *"Clear text"*), restores focus to the host application, and resumes continuous listening once the announcement concludes. - Instantaneous deterministic voice-based detection via `is_start_dictation_command` (e.g., *"active la dictée"*, *"lance la dictée"*, *"mode dictée"*, *"start dictation"*, etc.).
- Synchronized triggering via the interface button ("click & dwell"), the trackball's auxiliary button (`XButton1`), and hardware switches (`SwitchKeyEvent::ToggleDictation`).

### ⌨️ Keyboard Interoperability & Remapping Tools (`automation.rs`)
- **Handling of Injected Events (PowerToys Keyboard Manager, AutoHotkey)**:
- Added filtering for the low-level flag `LLKHF_INJECTED` (`0x00000010`) within the global keyboard hook `switch_keyboard_hook_proc`.
- Keys and shortcuts remapped by third-party software are no longer intercepted or consumed by Libertide, allowing them to be passed directly to the active application and input fields.

### 🎨 Thematic Harmonization of Floating Windows (`floating_window.rs`, `main.rs`)
- **Dynamic Adoption of the Application's Active Theme**:
- `FloatingCard::show` and `render_markdown` now dynamically inherit the application's `ThemeColors` instead of relying on a fixed, dark neon palette.
- Comprehensive harmonization of modal backgrounds, borders, Markdown headers (H1, H2, H3), blockquotes, code blocks, list bullets, statistics badges, table grids, and form controls across all 7 accessibility themes (*Cyber ​​Cyan, Emerald, Amethyst, High-Contrast Yellow, High-Contrast White, Soft Amber, Colorblind-Friendly*). - Touch/mouse scrolling (`handle_drag_to_scroll`) and copy buttons are preserved, featuring the accent and contrast color schemes of the selected profile.

### 🔌 Hardware Event Queue & Switch Controls (`main.rs`)
- **Processing of Asynchronous Keyboard & Switch Events**:
- Immediate handling of signals from the `SWITCH_KEY_QUEUE` within the main loop:
- `ToggleDictation`: Toggles dictation on/off, with voice feedback.
- `ToggleSwitch`: Toggles hover mode and hierarchical switch control on/off.
- `ToggleVoice`: Cycles through available text-to-speech profiles.
- `Clear`: Performs a full reset of the chat history, clears the contextual analysis cache, and interrupts speech output with an audible notification.Leai
---
## [0.6.0] - 2026-10-28

### 🕹️ Hardware Ergonomics & Trackball Navigation (`main.rs`, `floating_window.rs`, `ui.rs`)
- **Native Support for Trackballs & Ergonomic Mice**:
- Direct interception and dedicated assignment of Windows/OS auxiliary buttons (`VK_XBUTTON1`, `VK_XBUTTON2`, `VK_MBUTTON`).
- **Scroll Wheel Button / Middle Click (`VK_MBUTTON`)**: Instantly interrupts ongoing speech synthesis without disrupting the focus of the host application.
- **Side Button 4 (`VK_XBUTTON1`)**: Toggles Dictation mode instantly, with automatic restoration of the previous external focus.
- **Side Button 5 (`VK_XBUTTON2`)**: Immediately enables/disables Hover mode and switch access (`switch_access_mode`).
- **Drag-to-Scroll (Touch/Gesture-based Scrolling)**:
- Fluid navigation via click-and-drag (`handle_drag_to_scroll`) integrated into all floating windows, data tables, code blocks, and Markdown views—eliminating the need to precisely target scroll bars.
- **Window Cycling Stability (`cycle_user_window`)**:
- Implements a fixed geometric sorting order for windows, preventing erratic jumping caused by Z-order reordering in Windows.

### 🔌 Plug-and-Play Switches & Switch Access (`automation.rs`, `main.rs`)
- **Dedicated Low-Level Keyboard Hook (`WH_KEYBOARD_LL`)**:
- Secure interception and consumption of switch-input keys, ensuring no events "leak" through to background applications. - Ready-to-use universal mapping:
- **Validation / Selection**: `Space`, `Enter`, Numpad `1` / `5`.
- **Next / Previous Navigation**: `Tab` / `Shift+Tab`, Arrow keys, Numpad `2` / `3` / `4` / `6`.
- **Back / Escape**: `Esc`, `Backspace`, Numpad `0`.
- **Dedicated hardware shortcuts**: `F7` (Hover toggle), `F8` / `Pause` (Dictation toggle), `F9` (Voice change), `F4` (Reset).
- **Single-Switch Hold Algorithm**:
- Automatic detection of short presses (selection/click) versus long presses (> 1,100 ms for backspace/exiting a level), enabling full control via a single physical switch.

### ⏱️ Advanced Dwell Pointer & Analyze/Send Button (`main.rs`, `floating_window.rs`)
- **Responsive Dwell Engine with progressive visual feedback (`DwellState`)**:
- Dwell time configurable via a slider in the settings, persisted in `.env` (`DWELL_TIME_MS`, ranging from 600 ms to 2,500 ms).
- Integrated visual progress indicator displayed beneath each button and tab (high-visibility, WCAG-compliant neon green).
- 500 ms anti-bounce cooldown period to prevent unintentional double-triggers.
- **Dual-Function Analyze/Send Button**:
- If the text field contains input: sends the command directly to the agent, then resets the interface and clears suggestions. - If the field is empty: automatically triggers a full semantic analysis of the active window.

### 🎨 Interface Redesign to WCAG 2.2 AAA Standards (`main.rs`, `theme.rs`)
- **WCAG 2.2 AAA-compliant touch targets (50 × 50 px)**:
- Standardized bottom action bar (`ACCESSIBILITY_BTN_SIZE = 50x50`): *Analyze*, *Microphone*, *Dictation*, *Hover*, *Voice*, *Settings*, and *Clear* buttons.
- High-contrast typography (22 pt icons, 9 pt sub-labels) featuring bold outlines and accent halos.
- **Enhanced Visual Accessibility Themes**:
- Interactive preview and seamless voice-controlled switching (e.g., *"Next theme"*, *"High contrast"*).
- High-visibility accent borders across the screen: a 5 px gold frame for the active window, a 3 px cyan halo for specific zones, and a 3 px orange border for the currently focused control.

### 📖 Enhanced Voice Narration for Floating Windows & Captures (`floating_window.rs`, `main.rs`)
- **Semantic speech generator for floating windows (`build_narrator_speech`)**:
- Comprehensive, structured oral transcription for all types of floating windows (Markdown, comparison tables, data sheets, forms).
- Automatic inventory of available interactions and actions, presented verbally.
- Instant voice-triggered commands (e.g., *"Read window"*, *"Read card"*, *"Read summary"*) with systematic quick-action suggestions (e.g., `🔊 Read: <Title>`). - **Synchronization and Clickable Multimedia Links**:
- Rendering of and direct clicking on `[link="action:..."]` macros embedded within text and table cells.
- Universal keyboard shortcuts (`Ctrl+A` / `Ctrl+C`) and context menus for copying cells, entire rows, or complete tables with a single click.

### 🧹 Architecture Standardization (`src/`)
- Standardization of automation and text-input interfaces across Windows, macOS (`AXUIElement`), and Linux (`AT-SPI2`).
- Robust action history management (`ActionHistoryManager`) with bidirectional Undo and Redo functionality.

---


## [0.5.6] - 2026-10-26

### 👁️ Multi-Platform Vision & OCR Engine (`ocr.rs`)
- **High-Performance Visual Capture & Recognition**:
  - **Windows**: Ultra-fast (< 3 ms) in-memory 32-bit RGBA frame capture via GDI (`BitBlt`, `GetDIBits`), paired with a cellular luminance gradient transition analysis algorithm (`detect_visual_boxes_from_pixels`) and semantic Win32 / UIA resolution (`resolve_visual_zone_content`).
  - **macOS**: Native **Apple Vision** integration (`VNRecognizeTextRequest`) paired with CoreGraphics capture (`CGWindowListCreateImage`), hardware-accelerated by the Apple Neural Engine (ANE) on Apple Silicon M1 to M4 chips (< 5 ms).
  - **Linux**: Pure-Rust lightweight OCR engine powered by `ocrs` and `rten` (`text-detection` and `text-recognition`), direct X11 capture (`XGetImage`), with seamless background downloading and local model caching in `~/.cache/libertide/models`.
  - **Orphan Text & Button Detection (`enrich_targets_with_ocr`)**:
    - Connected-component bounding box analysis with horizontal bridging for adjacent words on the same line.
    - Strict spatial deduplication: visual OCR targets never overlap controls already backed by a valid native accessibility node.

### 🎯 Hover Mode & Accessibility Ergonomics Integration (`automation.rs`, `ui.rs`)
- **Universal Interaction on Non-Accessible Interfaces**:
  - Automatic discovery and hover vocalization for controls in applications lacking native accessibility trees (HTML5/WebGL Canvas, Java Swing apps, custom ImGui/Qt interfaces, PDF viewers, or remote desktop sessions).
  - Automatic numbered badge assignment and activation shortcuts (`NumberedElementTarget`) for every visually recognized text element (*"visuel (OCR)"*, *"texte (Apple Vision)"*, *"texte (ocrs)"*).
- **Macro-Zone Text Reading Enrichment (`extract_text_from_zone`)**:
  - Integration of OCR-detected text blocks into the zone-reading command, ensuring full speech synthesis even when native UIA, AXUIElement, or AT-SPI2 text nodes are missing.
- **Switch Navigation & Rendering Robustness**:
  - Seamless integration into the switch/hover hierarchy (Window ➔ Zone ➔ Control/Visual Text).
  - Immediate incorporation of enriched visual targets into hover bounding box calculations and simulated click coordinates.

---

## [0.5.5] - 2026-10-24

### 🎯 Hover Mode & Accessibility Ergonomics
- **Physical Pointer Detection & Anti-Jitter Debounce (200 ms)**:
  - Continuous tracking of absolute cursor coordinates (`get_global_cursor_pos`) across Windows (Win32), macOS (CoreGraphics / `CGEventCreate`), and Linux (X11 / Wayland via `xdotool` / `ydotool`).
  - Anti-jitter algorithm: speech narration waits for 200 ms of verified cursor stillness (`hover_cursor_still_since`) after physical movement before speaking, eliminating auditory clutter during rapid mouse travel.
  - 180 ms speech preemption deadline (`hover_speech_deadline`) enabling instantaneous cancellation and replacement of speech when rapidly traversing across zones or controls.
  - **Adaptive Speech Hierarchy (`build_targeted_hover_speech`)**:
    - Detailed contextual voice announcements: enriched element label, semantic role (*button, link, input field, tab, media player, checkbox*), bound keyboard shortcuts, and relative index within parent macro-zone (*e.g., "1 of 5"*).
    - Automatic context deduplication: suppresses redundant parent macro-zone announcements when hovering consecutive controls within the same zone (`is_same_zone_as_last`).
    - Immediate vocalization of interactive states (*checked/unchecked, expanded/collapsed, typed values, slider levels*).
  - **Semantic Window Partitioning & Macro-Zones (`NavigationZone`)**:
    - Automatic window decomposition into 2 to 4 logical semantic blocks (*Top bar, Content body, Side panel*) analyzed by LLM (`analyze_navigation_zones_with_llm`) with instant geometric fallback (`build_fallback_navigation_zones`).
    - Contextual rewriting of cryptic or symbolic glyphs (*"✕"* ➔ *"Close window"*, *"⚙"* ➔ *"Sound settings"*, *"..."* ➔ *"More options"*).
    - Universal text extraction target (`inject_text_reader_target`) prepended to every zone: single click or Enter press copies the block's text to clipboard and speaks it aloud without manual precision pointing.
  - **High-Visibility Visual Feedback (WCAG AAA)**:
    - Direct on-screen drawing of high-contrast borders: vivid 5px orange boundary around the target window (`draw_screen_orange_border`), 3px cyan halo around active macro-zones, and 3px crisp highlight around the control under cursor (`draw_screen_control_border`).
    - Synchronized physical mouse cursor repositioning (`set_global_cursor_pos`) during switch/keyboard assisted navigation.
  - **Multimodal & Single-Switch Interaction**:
    - Natural multilingual voice activation/deactivation (*"mode survol"*, *"hover mode"*, *"switch mode"*, *"mode contacteur"*) alongside interactive HUD toggle button `🎯 Survol`.
    - Full hardware switch or keyboard navigation (`Space`, `Enter`, `Tab`, directional arrows, numpad `4`/`6`).
    - Contextual step-by-step upward traversal with `Escape` (Control ➔ Zone ➔ Window) without terminating the mode.
    - Automatic detection and target updates for popped menus and dropdown lists after click actions (`new_popped_targets`).

### 🚀 Cross-Platform Robustness & System Fixes
- **Cross-Platform Accessibility Parity (macOS / Linux / Windows)**:
  - Fixed `E0382` compiler errors (*use of moved value: `e.value`*) on macOS and Linux when extracting target `name` and `value` fields in `automation.rs`.
  - Standardized accessibility trees across Windows UI Automation, macOS `AXUIElement` (via JXA), and Linux AT-SPI2 (via Python introspector).

---

## [0.5.4] - 2026-10-22

### 🎯 Hover Mode & Hierarchical Switch Access
- **Pointer Detection & Anti-Jitter Debounce (200 ms)**:
  - Automatic physical pointer stillness detection to trigger vocal narration without auditory overload during rapid movements.
  - 180 ms announcement queue window with seamless preemption (`hover_speech_deadline`).
  - **Adaptive Speech Hierarchy (`build_targeted_hover_speech`)**:
    - Detailed control announcement: accessible label, semantic role, associated keyboard shortcut, and relative position (*e.g., "1 of 4"*).
    - Context deduplication: suppresses redundant parent macro-zone names when hovering within the same interaction block.
  - **AI-Assisted Semantic Zoning (`analyze_navigation_zones_with_llm`)**:
    - Automatic decomposition of complex windows into 2 to 4 logical macro-zones for streamlined navigation.
    - Contextual rewrites of cryptic, truncated, or symbolic labels (*"✕"* ➔ *"Close window"*, *"⚙"* ➔ *"Settings"*) tailored for screen readers and low-vision users.
  - **3-Step Hierarchical Navigation (`SwitchAccessStep`)**:
    - Cascading navigation flow: Window selection ➔ Zone/block selection ➔ Individual control interaction.
    - Dynamic discovery of popped menus, context menus, and dropdown controls post-interaction (`new_popped_targets`).
  - **High-Visibility Visual Feedback**:
    - Bold high-visibility orange borders around target windows and active controls (`draw_screen_orange_border`).
    - Pulsing cyan halo outlining active macro-zones.
  - **Multimodal Control & Universal Shortcuts**:
    - Voice control activation and deactivation (*"hover mode"*, *"switch access"*, *"switch mode"*, *"mode survol"*).
    - Full hardware switch and keyboard support (`Space`, `Enter`, `Tab`, arrow keys, numpad `4`/`6`).
    - Contextual `Escape` key for smooth step-by-step upward traversal through the navigation hierarchy.
    - Interactive `🎯 Survol` HUD toggle button with real-time target status badge.

---

## [0.5.3] - 2026-10-21

### 🚀 Cross-Platform Automation Parity
- **Linux Accessibility (AT-SPI2)**: Implemented full support for UI element discovery and interaction on Linux desktops (X11/Wayland) via the AT-SPI2 accessibility bridge. This enables `click_element`, `list_interactive_elements`, and semantic element finding (`find_best_button`, etc.) on Linux.
- **macOS Automation Enhancements**: Added native `osascript` macros for simulated clicks, keyboard input, and system commands, significantly improving automation reliability on macOS.
- **Unified Command Execution**: The `execute_system_actions` function in `commands.rs` is now fully implemented for non-Windows platforms, translating abstract actions like `ClickButton` into native `xdotool` or `osascript` calls.

### 🧭 Navigation & Command Refinements
- **Disambiguated Search**: The agent now correctly distinguishes between a system-wide search (`open_search` for apps/files) and a web search (`open_search_browser` for the browser's omnibox).
- **Browser Navigation**: Added dedicated `navigate_back` and `navigate_forward` actions for seamless history navigation in web browsers.
- **Direct CLI Execution**: The direct command execution feature (prefix `>`) is now enabled on all platforms (Windows, macOS, Linux).

### 🛠️ Build & CI/CD
- **Comprehensive Pull Request Validation**: GitHub Actions workflows are now configured to run tests and builds on pull requests targeting *any* branch, ensuring code quality before merges.
- **Release Safety**: The release creation step in the CI pipeline is now protected to only run on tag pushes, preventing accidental releases from pull requests.

### 🐛 Bug Fixes & Stability
- **Test Suite Stabilization**: Addressed and fixed multiple unit test failures across Windows, Linux, and macOS environments, ensuring a more stable and reliable build process.
- **Duplicate Import Fix**: Resolved `E0252` compilation errors caused by duplicate `use` statements in `src/ui.rs`, cleaning up the module's namespace.

## [0.5.2] - 2026-10-19

### 🎨 Accessibility Themes & Visual Ergonomics
- **Comprehensive Theme Engine (`AppTheme`)**:
  - Added high-contrast, eye-strain reducing, and colorblind-safe themes:
    - **Cyber Cyan**: Modern neon dark theme (default).
    - **Émeraude Menthe**: Calming forest and mint green palette.
    - **Améthyste Néon**: Synthwave purple and magenta.
    - **High Contrast Yellow (WCAG AAA)**: Pure black and high-visibility gold for low vision.
    - **High Contrast White**: Crisp monochrome styling with pure white text and borders.
    - **Soft Amber**: Warm blue-light reduced palette for night-time comfort.
    - **Colorblind Friendly**: Cobalt blue and high-visibility yellow optimized for deuteranopia and protanopia.
  - **Voice & Modal Control**:
    - Spoken triggers to switch themes on the fly (*"Thème suivant"*, *"Contraste élevé"*, *"Thème sombre"*).
    - Dedicated "Thèmes & Accessibilité" tab in the settings dialog with live preview palette swatches.
    - Theme preference persistence in `.env` (`THEME`).

### 📊 Responsive Floating Cards & Viewport Synchronization
- **Adaptive Table Layouts**:
  - Dynamic proportional column width estimation (`calculate_proportional_col_widths`) based on cell contents and available viewport width.
  - Context menus and shortcuts for copying whole tables, individual rows, or single cells.
- **Floating Window State & Update Pipeline**:
  - Real-time global card registry (`OPEN_FLOATING_CARDS`) keeping LLM reasoning passes synchronized with active floating HUDs.
  - Immediate viewport repaint triggering across card creation and updates.
  - Context preservation preventing cards from accidentally closing when updated within multi-step reasoning chains.

### 🔑 LLM Settings & Window Management
- **Credential Modal Enhancements**:
  - Interactive key inspection with visibility toggle (`show_api_key_plain`), clipboard paste, and custom model reset buttons.
  - Smoothed handling of empty narration responses and silent observation states.
  - Native clipboard support for copying, pasting and cutting (`Ctrl+V`, `Ctrl+C`, `Ctrl+X`) across the prompt input field and credentials dialog, with accurate selection replacement.
- **System Settings & Window Focus**:
  - Direct native shortcuts to open system settings and action center without spawning shell instances.
  - Fixed Omnibox vs Windows Search disambiguation: talking about *"omnibox"* or *"barre d'adresse"* now strictly targets the browser address bar (`focus_address_bar`) with instant zero-latency shortcuts, preventing Windows Search (`Win+S`) from opening.
  - Refined external focus retention and terminal buffer extraction.

---

## [0.5.1] - 2026-10-18

### 🍏 macOS Port & Unix Compatibility
- **Native macOS Support (Apple Silicon M1/M2/M3 & Intel)**:
  - Speech synthesis via the system `say` command with French voice selection (`Amelie`, `Thomas`).
  - Clipboard management on macOS via `pbcopy` and `pbpaste` with heuristic file and image detection.
  - Native document and URL opening using the `open` command.
  - Autostart support managed through `LaunchAgent` (`com.libertide.overlay.plist`).
- **Unix / Linux Stability**:
  - Fixed Unix unit tests and consolidated `xclip` backend for plain text, URI lists, and HTML.
  - Upgraded cryptographic dependency `ring` to version 0.17.13.

### 🤖 Multi-Provider LLM & Reasoning Capacity
- **Expanded API Provider Support**:
  - Unified integration and configuration modal dialog for **OpenAI**, **Anthropic** (Claude), **Mistral AI**, **Zhipu GLM**, **Groq**, and **DeepSeek**.
  - Dynamic persistence of API keys and associated models in the `.env` file.
- **Extended Token Budget**:
  - Increased output generation quota up to 1800 tokens (`max_tokens`) for richer summaries and responses.

### 📊 Interactive Floating Windows & Markdown Rendering
- **Filter and Query Forms (`card_type: "form"`)**:
  - Dynamic generation of interactive forms featuring text inputs, numeric sliders/gauges (`number_slider`), dropdowns (`select`), checkboxes (`checkbox`), and radio buttons (`radio`).
  - Validation and automatic transmission of submitted form criteria to the conversational agent.
- **Rich Markdown Rendering & Responsive Tables**:
  - Support for syntax-highlighted code blocks, blockquotes, horizontal rules, and ordered/unordered lists.
  - Markdown tables with striped rows, horizontal scrolling, and one-click full-table copy.
  - Robust link macro `[link="target"]Label[/link]` and clickable markdown links to trigger actions, file launches, or media playback instantly.

### 🌐 Web Automation & Multimedia Controls
- **Media Detection & Playback Control**:
  - Automatic recognition of `<video>` and `<audio>` tags and player controls via UIA/HTML macros (`[@video]`, `[@audio]`) to start or pause playback.
- **Web Notification Banner Handling**:
  - Automated dismissal or acceptance of intrusive push notification popups and web banners.
- **Microphone Affinity & Lightweight TTS**:
  - Optimized CPAL microphone capture and trimmed direct TTS dependencies in favor of OS-native engines.
  - Reliable executable path resolution during relative launches or executions from `System32`.

## [0.5.0] - 2026-10-17

### ♿ Accessibility & Inclusive Ergonomics
- **Click by Number (`NumberedElementTarget`)**:
  - Dynamic inspection of interactive UI elements (buttons, links, form inputs, tabs) across the active window.
  - High-contrast numbered golden badges overlaid directly over targets.
  - Spoken trigger ("*Numéros*", "*Badges*", "*Click by number*") followed by saying the number to click with zero pointer effort.
- **Single-Switch Access Mode (`switch_access_mode`)**:
  - Automated sequential scanning highlighting active UI actions and quick suggestions.
  - Validation using `Space` (or external single-switch device) to trigger options or toggle the microphone.
- **Adaptive Voice Zoom**:
  - Dynamic rendering scale adjustment via voice (*"Zoom in"*, *"Zoom out"*, *"Grossis"*, *"Taille normale"*) from 70% to 250%.
- **Auditory Feedback (*Earcons*)**:
  - Dedicated acoustic cues (rising/falling pitch tones) for mic state transitions, action confirmation, and emergency stops.

### 📊 Floating Analytical HUDs & File Launching
- **Independent Multi-Viewport Floating Windows (`FloatingCard`)**:
  - Analytical cards rendered in standalone, borderless OS viewports outside the main overlay container.
  - High-contrast *dark-glass* theme with draggable header bars and close buttons.
  - Support for structured data formats:
    - **Tables**: Multi-column comparison grids with striped formatting.
    - **Stats**: Key-value metric dashboards.
    - **Markdown**: Formatted documentation and notes.
- **Native File Launching (`open_file`)**:
  - Universal opening of images, PDFs, spreadsheets, and media documents directly into the OS default application (`cmd /C start` on Windows, `xdg-open` on Unix/Linux).

### 🎙️ Speech Synthesis & Voice Profiles
- **Neural Kokoro-82M TTS Integration**:
  - Integrated `any_tts` with local model caching (`voices/`) and fast fallback to Windows SAPI or Unix speech dispatchers.
  - Dynamic pre-synthesis and sentence pipelining for low-latency playback.
- **Expanded Voice Profiles**:
  - Added and categorized profiles: Denise (natural female), Henri (natural male), Hortense (studio female), Paul (poised male), Sylvie (Canadian French), Jean (dynamic male), and Kokoro (neural).
  - Persistent voice selection stored in `.env` (`VOICE_PROFILE`).
- **Audio Isolation (`mute_audio`)**:
  - Core Audio API mute for third-party media players (Spotify, YouTube, browser streams) while keeping Libertide's TTS voice channel active and audible.

### 🌐 Web & UI Automation Strategies
- **Automated Cookie Consent Handling**:
  - Systematic detection and acceptance of GDPR and cookie banners without interrupting the user.
- **System Toasts & Notification Policy**:
  - Reads incoming toast notifications aloud without forcibly dismissing them, leaving OS window management intact.
- **HTML-to-Markdown & Payload Management**:
  - Refined HTML sanitizer with payload budget bounds (15 KB cap) to optimize token efficiency and LLM reasoning speed.
- **Browser & Console Enhancements**:
  - Dedicated hotkeys for omnibox selection, browser bookmarks toggle (`Ctrl+Shift+B`), tab management, and interactive terminal commands.

### ⏱️ Deferred Execution & Task Scheduling
- **Natural Language Task Scheduling**:
  - Support for `schedule_prompt` and `schedule_prompts` ("*in 10 seconds*", "*dans 5 minutes*").
  - Immediate local cancellation via voice (*"Annule les commandes différées"* / *"Cancel timers"*).

### 🌍 Localization & System Detection
- **Automatic System Locale Detection**:
  - Inspection of OS user default locale (`GetUserDefaultLocaleName` / `LC_ALL`) to adapt system prompts and spoken responses in French, English, Spanish, German, Italian, Portuguese, Russian, Chinese, or Japanese.

---

## [0.4.0] - 2026-09-28

### Added
- Local speech recognition with Whisper (`ggml-base.bin`).
- Window tiling and snapping layouts (2x2 grid, master stack, dual view).
- DeepSeek reasoning pipeline with asynchronous action executions.
- Virtual desktop immersion mode for coding and deep focus.

---

## [0.3.0] - 2026-08-15

### Added
- Twitch IRC chat integration and channel search.
- Direct CLI execution mode prefix (`>` or `$`).
- Transparent overlay built on egui.

---

## [0.2.0] - 2026-07-01

### Added
- Windows UI Automation element discovery and click dispatching.
- Basic voice dictation mode with cursor movement controls.

---

## [0.1.0] - 2026-05-12

### Added
- Initial prototype of Libertide voice agent.