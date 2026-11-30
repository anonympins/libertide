
# <img src="public/favicon-256x256.png" width="64" alt="Libertide Overlay Interface" valign="middle"> Libertide
> **Empowering everyone to use their computer with complete freedom and autonomy.**  
> Libertide is a lightweight, high-performance assistive desktop overlay combining intelligent voice control, AI webcam & hardware eye-tracking with magnetic snapping, anti-tremor hover navigation, click-by-number badges, single & two-switch access, virtual predictive keyboard, encrypted portable vaults, local multimodal vision AI, and local smart-home automation to eliminate physical barriers without requiring expensive proprietary hardware.

[![Version](https://img.shields.io/github/v/release/anonympins/libertide?label=Version)](https://github.com/anonympins/libertide/releases)
[![License](https://img.shields.io/github/license/anonympins/libertide?label=License)](https://github.com/anonympins/libertide/blob/main/LICENSE)
[![WCAG Accessibility](https://img.shields.io/badge/Accessibility-WCAG%20AAA-brightgreen)](#-visual-comfort--high-visibility-wcag-aaa)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-blue)](#-getting-started-in-3-steps)
![Repo size](https://img.shields.io/github/repo-size/anonympins/libertide)
![Lines of Code](https://anonympins.github.io/libertide/badge.svg)
![Downloads](https://img.shields.io/github/downloads/anonympins/libertide/total)

[![Windows Build](https://img.shields.io/github/actions/workflow/status/anonympins/libertide/rust-windows.yml?label=Windows)](https://github.com/anonympins/libertide/actions/workflows/rust-windows.yml)
[![UNIX Build](https://img.shields.io/github/actions/workflow/status/anonympins/libertide/rust-unix.yml?label=Linux%20%2F%20UNIX)](https://github.com/anonympins/libertide/actions/workflows/rust-unix.yml)
[![macOS Build](https://img.shields.io/github/actions/workflow/status/anonympins/libertide/rust-macos.yml?label=macOS)](https://github.com/anonympins/libertide/actions/workflows/rust-macos.yml)

<p align="center">
  <img src="public/screenshot-1.png?v=2" alt="Libertide transparent interface" width="240">
  <img src="public/screenshot-2.png?v=2" alt="Visual guidance and assisted hover" width="240">
  <img src="public/screenshot-3.png?v=2" alt="LLM settings" width="240">
  <img src="public/screenshot-4.png?v=2" alt="Twitch" width="240">
</p>

**VIDEO :**

[![Video](https://i.ibb.co/KzDQ9TCV/video-capture-t0000-00seg-4404.png)](https://youtu.be/22TXWJBLRN4)

---

## 💡 Why Libertide? (The Autonomy Challenge)

Modern operating systems and websites require **surgical precision**: fast double-clicks, targeting tiny close buttons, dismissing invasive cookie banners, and holding complex key combinations.

For millions of people, these ordinary interactions become an exhausting hurdle, causing pain or digital exclusion:

- **Tremors and motor impairments** (*Parkinson's disease, essential tremor, ataxia*): clicking small targets triggers accidental clicks or frustrating misses.
- **Severely limited mobility or paralysis** (*Tetraplegia, ALS / Lou Gehrig's disease, muscular dystrophies*): standard mouse or keyboard usage is difficult or impossible.
- **Chronic pain and temporary injuries** (*RSI, acute tendonitis, carpal tunnel syndrome, cast on a limb*): every mouse movement exacerbates discomfort.
- **Low vision and eye fatigue** (*AMD, low vision, light sensitivity*): difficulty locating the cursor or reading low-contrast gray text.
- **Cognitive overload and attention disorders**: difficulty navigating pages cluttered with ads and intricate dropdown menus.

> **The Libertide promise:** You no longer need to adapt to the computer. The computer adapts to your abilities, your rhythm, and your movements.

---

## 🛡️ The Solution: Compassionate Technology

Libertide runs as a **transparent, unobtrusive assistive overlay** displayed above your existing desktop apps (Word, web browsers, emails, file explorers). It combines several core innovations:

### 1. 🎯 Shake-Free Aiming & Clicking (Numbered Badges & Stabilizer)
- **For Everyone:** No need for millimeter-level accuracy on tiny buttons! Large golden numbered badges appear over every clickable element. Simply speak the badge number (*"click 4"*), type the number on your keyboard, or dwell over it briefly to trigger a click.
- **For Caregivers & Occupational Therapists:** Eliminates dysmetria and physical strain for individuals with intention tremors, ataxia, or Parkinson's disease. Features an anti-tremor stabilizer (configurable dwell timer from 0 to 2500 ms with debounce filtering) and dynamic badge reconciliation to prevent disruptive renumbering while scrolling.

### 2. 👁️ Full Gaze Control (Webcam AI Eye-Tracking & Dedicated Hardware)
- **For Everyone:** Your gaze becomes a magic mouse! Look at a button, and the cursor is magnetically attracted to it.
- **For Caregivers & Occupational Therapists:** Complete solution for tetraplegia, locked-in syndrome (ALS), or advanced muscular dystrophies:
  - **No Costly Hardware Needed:** Works with a standard computer webcam powered by an embedded local neural network (L2CS-Net ONNX, ~2.6 MB).
  - **Medical Hardware Compatible:** Connects directly via universal OpenGaze (TCP 4242) and OpenTrack (UDP 4242) protocols for Tobii bars, GazePoint GP3, or Pupil Labs.
  - **Physiological Filtering:** Employs a *1€ (One Euro)* filter to smooth involuntary nystagmus and micro-saccades, paired with selective hysteresis magnetism to lock onto targets without erratic jumps.

### 3. 🔘 Single & Two-Switch Access, Auditory Whispering & BCI / EMG Gateway
- **For Everyone:** A single button or dual-switch pedal controls everything! Advance through elements at your own pace and confirm whenever you are ready.
- **For Caregivers & Occupational Therapists:** Tailored for users with minimal residual movement (*sip-and-puff* switches, blink detectors, muscle twitches, foot pedals):
  - **Two-Switch Step Scanning:** Switch 1 (Step / Tab / Space) manually advances focus; Switch 2 (Select / Enter) confirms the action, eliminating time-pressure anxiety.
  - **Auditory Scanning & Whispering:** Discretely announces control names and semantic roles (*"button"*, *"link"*, *"input field"*) through speech synthesis into earphones before validation, empowering blind single-switch users to navigate screen-free.
  - **Free Wireless Companion Gateway:** Instantly transforms any smartphone, tablet, or inexpensive ESP32 microcontroller into a wireless switch button (local WebSocket/HTTP/UDP server) with haptic vibration feedback.
  - **Brain-Computer Interface (BCI / LSL) & IIR Filtering:** Ingests real-time P300 markers and muscle contraction EMG streams conditioned through 2nd-order Direct Form II Transposed IIR filters: Butterworth bandpass (20–450 Hz) and dual-notch rejection (50 Hz & 60 Hz, Q=15.0) to eliminate electrical hum.

### 4. ⌨️ Predictive Virtual Keyboard & AAC Communication Board (ARASAAC)
- **For Everyone:** An on-screen keyboard predicting next words and complete phrases before you finish typing, or a pictorial board you can click or scan.
- **For Caregivers & Speech Therapists:** Comprehensive non-verbal communication suite:
  - **ARASAAC Pictograms with Fitzgerald Color Coding:** Categorized into Social (Orange), Subject (Yellow), Verb (Green), Object (Blue), and Feelings (Pink) with high-contrast accessibility borders.
  - **Generative AI Sentence Expansion:** Reconstitutes telegraphic symbol sequences into fluent, grammatically polite natural sentences in the active language (local Qwen 2.5 0.5B / cloud LLMs), strictly preserving Subject-Verb-Object (SVO) rules.
  - **Multi-Switch & Dwell Compatible:** Two-stage hierarchical scanning (Category tabs ➔ Pictograms) with instant jump-to-validate ergonomics.

### 5. 🎙️ 100% Private Voice Dictation & AI Companion (Zero Cloud)
- **For Everyone:** Dictate emails, assignments, or documents effortlessly. Ask questions to your computer, and it responds with empathy and clarity.
- **For Caregivers & Healthcare Institutions:** **Strict medical confidentiality (GDPR / HIPAA / Medical privacy)**:
  - Continuous speech dictation (Whisper) and local language models (Llama 3, Qwen 2.5) run **entirely offline on your machine**; no voice recordings or health-related data ever leave the device.
  - **Multimodal Vision Grounding (Qwen2-VL):** Real-time spatial UI reasoning capable of identifying unlabelled icons, HTML5 canvas widgets, complex graphs, and handwritten captchas, with conversational multi-turn image caching (`LAST_VLM_IMAGE_URIS`).
  - **Native OS Keyring Vault:** Plain-text API keys in `.env` are automatically migrated to OS encrypted keychains (Windows Credential Manager, macOS Keychain, Linux Secret Service).
  - Safety safeguards: instant emergency stop via the `Escape` key or the voice command *"Stop"*.

### 6. 🔒 Portable Zero-Cloud Encrypted Vault (.vault)
- **For Everyone:** Take your entire assistive setup anywhere on a USB thumb drive.
- **For Occupational Therapists & Schools:** Users can move between school, hospital, and home workstations:
  - Encrypts user profiles (eye calibration matrices, voice cloning samples, macros, key remappings, and KNX aliases) with AES-256-GCM and PBKDF2-HMAC-SHA256 (10,000 rounds).
  - OS file association: double-clicking a `.vault` or `.libertide` file opens the secure PIN dialog and instantly configures the desktop.

### 7. 🏠 Bedroom Autonomy & Smart Home (Hospital Bed, Lights, Blinds)
- **For Everyone:** Control your room using your voice or gaze: turn off lights, close blinds, or adjust the thermostat without moving.
- **For Caregivers & Occupational Therapists:** Substantially lowers caregiver reliance for routine comfort tasks:
  - **Controls motorized hospital beds** (*backrest elevation, flat inclination*) and patient room surroundings.
  - Direct local communication without Internet dependency: compatible with Home Assistant (WebSocket TLS `wss://` with background event bus tracking for fall detection, smoke, and nurse calls), KNXnet/IP gateways (native UDP cEMI telegrams), and hospital building automation systems (BACnet/IP).
  - **1-Touch Medical Scenes:** *Sleep Scene* (bed laid flat, shutters closed, lights off, system audio muted, workstation session locked), *Meal / Work Scene* (headrest raised, lighting to 85%, blinds opened, text editor centered), and *Relax Scene*.

### 8. 🪟 Simplified Floating Cards, Live Subtitles & Smooth Audio Ducking
- **For Everyone:** Dense online content (articles, schedules, weather) is transformed into clean summary cards. Videos and calls are captioned in real time without audio blast.
- **For Caregivers & Speech Therapists:** Relieves cognitive load for patients with brain injuries, post-stroke conditions, or attention deficit disorders (ADHD). Loopback audio capture instantly transcribes spoken audio for deaf and hard-of-hearing users with an accompanying audio spectrum visualizer.
  - **Dynamic Audio Ducking:** Gently attenuates background media (Spotify, YouTube, VLC) down to ~18% volume via a smooth 5-step fade-out curve while speaking or listening, then restores original volume seamlessly.
  - **Zero-Disk Native WinRT OCR:** Sub-25ms in-memory text recognition eliminating temporary disk files and script lag.

### 9. ⏰ Health Reminders, Timers & Proactive Wellness
- **For Everyone:** Simply say: *"Remind me to drink a glass of water in 20 minutes"* or *"Timer 5 minutes"*.
- **For Caregivers:** Programmable medication and hydration schedule manager (one-time natural language reminders or recurring `@hourly` crons). Background wellness companion that suggests posture adjustments, hydration, and muscle relaxation without interrupting active typing.

### 10. 🎵 Accessible Music & Anti-Spasticity Drum Machine
- **For Everyone:** Create music, drum grooves, and playful synthesizer tones using a single switch or your gaze.
- **For Occupational Therapists & Music Therapists:** Motor rehabilitation and leisure engagement tool. The 8 sound pads are quantized to a 4/4 rhythm with a morphing filter that prevents accidental burst triggers caused by spasticity or tremors.

### 11. 🛡️ Friction Shield, Privacy & Payment Transaction Safeguard
- **For Everyone:** Libertide automatically bypasses intrusive cookie banners so you can browse peacefully.
- **For Families & Legal Guardians:** Impenetrable financial shield: the assistant can help assemble an online shopping cart, but **strictly halts execution before any payment or checkout page**, requiring manual verification and explicit consent from the user or caregiver.
  - **Privacy & Data Shield:** Instant clipboard purging (`ClearClipboard`) and workstation locking (`LockSession`).
  - **Crisis & Safety Routing:** Compassionate listening and emergency helpline guidance (3114, 114, 15/112, 988) preventing harmful commands.

### 12. 🎨 High-Visibility Visual Comfort (WCAG AAA Compliance)
- **For Everyone:** Scale your display up to 250% by voice (*"Zoom in"*) and select the color palette that is gentlest on your eyes.
- **For Ophthalmologists & Orthoptists:** Compliant with the most rigorous accessibility standards:
  - Profiles tailored to eye conditions: *High-Visibility Yellow & Black* (AMD, low vision), *Soft Amber* (photophobia, chronic headaches), *High Contrast Glare-Free*, and color blindness profiles (protanopia, deuteranopia).
  - **Binaural 3D Spatial Radar:** Acoustic feedback originates spatially from the exact screen coordinates of the targeted control, paired with a 1.0-second panoramic screen radar sweep translating layout into a pentatonic musical beacon map.
  - **Adaptive Energy Saver:** Throttles GUI rendering from 60 FPS down to ~4 FPS during idle states, saving battery on motorized wheelchair tablets.

---

## 📖 Everyday Use Cases (Real-World Examples)

### ✉️ 1. Drafting an email or document without strain
1. Open your mail client or word processor.
2. Press `F8`, touch the auxiliary trackball button, or say *"Dictation mode"*.
3. Dictate your thoughts naturally:
   - *"Hello Doctor comma new line"*
   - *"I confirm our appointment next Tuesday period"*
4. Say *"Stop dictation"* or press `Escape`.

### 🌍 2. Browsing the web without struggling against the screen
- **Read without eye strain**: *"Summarize this article"*  
  ➔ Libertide inspects the web page and displays a clear summary card in large, readable typography.
- **Target and click links**: Press `F7` or say *"Hover mode"*:
  ➔ Golden numbered badges overlay every clickable link and control.
  ➔ Speak *"Click 4"* or type `4` on the numeric keypad to open it.

### 👁️ 3. Hands-free control with Eye Tracking & Dwell
- Turn on Eye Tracking: point with your gaze towards any control or link.
  ➔ Libertide magnetizes the cursor directly onto the target, outlines it, and auto-triggers via dwell timer without requiring any physical hands or switch click.

### 💬 4. Communicating using the AAC Pictogram Board
- Open the AAC board by clicking **💬 CAA** or saying *"AAC board"*:
  ➔ Select symbols (e.g. *[Me]* + *[Drink]* + *[Water]*).
  ➔ Libertide synthesizes: *"I would like a glass of water, please."* and speaks it aloud through the neural TTS narrator.

### 🖱️ 5. Clicking without shaking
- **With gaze or mouse**: Point at the target area: Libertide outlines it and speaks the button label (*"Close window"*, *"Search"*), executing upon dwell timer expiration or single switch tap.

### 🏠 6. Controlling your home and medical bed hands-free
- Say *"Turn on the living room light"* or *"Tilt the medical bed"*:
  ➔ Libertide dispatches the command locally over WebSocket or direct KNX UDP without passing through cloud services.

### ⌨️ 7. Writing with the adaptive virtual keyboard
- Say *"Virtual keyboard"* (or *"Clavier virtuel"*) or press the keyboard button:
  ➔ An accessible on-screen keyboard opens with auto-scanning, multilingual word prediction, and single-click voicing or document injection.

### 🔒 8. Roaming with your Encrypted Portable Vault (.vault)
- Plug in your USB key with your `profile.vault` file, or double-click it:
  ➔ Libertide prompts for your secure PIN, decrypts your eye calibrations and macros locally, and applies them instantly without cloud sync.

### 🪟 9. Organizing your workspace
- *"Put the browser on the left and my notes on the right"*  
  ➔ Windows snap edge-to-edge automatically.
- *"Mute sound"* / *"Louder"*.

### 📺 10. Live video and audio subtitles
- Say *"Start subtitles"* / *"Stop subtitles"*:
  ➔ Libertide captures system audio output in loopback and displays real-time subtitles in a high-contrast floating card accompanied by a live 16-band spectrum equalizer.

### ⏱️ 11. Reminders and deferred commands
- *"Remind me to take my medication in 30 minutes"*
- *"In 10 minutes close the browser"*
- *"Remind me to drink water every hour"* / *"Every 30m"*

### 📺 12. Twitch streams & Live Chat
- *"Open Twitch chat for kamet0"*
- Look at live status, viewer count and stream title, or click *"🌐 Join on Twitch"* to watch.

### 🌿 13. Proactive Companion wellness thoughts
- Say *"Enable thoughts"* / *"Disable thoughts"* to toggle gentle periodic wellness and posture check-ins.

---

## ⌨️ Essential Shortcuts

| Shortcut / Trigger | Action |
| :--- | :--- |
| **`F7`** / **Trackball Button 5** | Toggles Stabilized Hover & Click-by-Number badges *(customizable)*. |
| **`F8`** / **`Pause/Break`** / **Trackball Button 4** | Starts or stops instant local speech dictation *(customizable)*. |
| **`F9`** | Cycles natural speech voices (Denise, Henri, Hortense, Paul, Sylvie, Jean, Cloned) *(customizable)*. |
| **`F4`** | Clears chat memory and window analysis cache *(customizable)*. |
| **`Numpad 0-9`** / **Number Keys** | Directly selects and clicks the corresponding badge number (in Hover/Badge mode). |
| **`Backspace`** | Deletes the last entered digit in the number buffer; when empty, navigates back one step. |
| **`Spacebar`** / **`Enter`** | Confirms/clicks the focused badge or selected element; validates number buffer immediately (Single-switch). |
| **`Tab` / `Space` (Switch 1)** | **Two-Switch Step Scanning**: advances focus through rows, categories, or controls at your own pace. |
| **`Enter` (Switch 2)** | **Two-Switch Selection**: confirms and triggers the currently focused control. |
| **`Tab` / `Shift+Tab` / Arrow Keys** | Steps forward/backward through switch access targets or regions. |
| **`Middle Mouse Button`** | Instantly silences text-to-speech reading. |
| **`Escape`** | **Safety & Emergency Stop**: immediately aborts agent execution, exits eye-tracking calibration, silences voice, exits dictation, or navigates back one step. |
 
*(Note: all shortcuts can be rebound to any keyboard key in Settings > Keybindings or via the `.env` file).*

---

## 🚀 Getting Started in 3 Steps

### Step 1: Download Libertide
Download the binary built for your OS from the Releases page:
- **Windows** (`.exe`): Windows 10 & 11 (64-bit).
- **macOS**: Apple Silicon (M1/M2/M3/M4) or Intel.
- **Linux**: Ubuntu, Debian, Fedora, Arch (X11 / Wayland).

### Step 2: Plug in your existing devices
Libertide requires no specialized hardware:
- Built-in microphone or any USB headset.
- Any standard webcam (for AI gaze tracking), mouse, trackball, trackpad, eye-tracker (Tobii, GazePoint), or adaptive switch.

### Step 3: Configure your AI provider
To process natural language commands, configure your preferred LLM provider:
1. Launch the application.
2. Click the **⚙ Settings** button in the lower bar (or say *"API Key"*).
3. Choose your provider:
   - **Cloud Providers**: **DeepSeek**, **OpenAI**, **Anthropic**, **Mistral**, **Groq**, or **GLM** (paste your API key; automatically stored in your encrypted OS Keyring).
   - **100% Local & Free (Zero API Key)**: Choose **Local** and select your preferred on-device model from the presets:
     - *Qwen 2.5 1.5B Instruct* (~986 MB)
     - *Llama 3.2 1B Instruct* (~770 MB)
     - *Qwen 2.5 3B Instruct* (~1.9 GB) [Default]
     - *Llama 3.2 3B Instruct* (~2.0 GB)
     - *Qwen 2.5 7B Instruct* (~4.7 GB)
     - *Meta-Llama 3.1 8B Instruct* (~4.9 GB)  
   - **Vision-Language Models (VLM)** for image & GUI grounding:
     - *Qwen 2 VL 2B Instruct* (~1.5 GB)
     - *Qwen 2.5 VL 7B Instruct* (~4.7 GB)  
     Click **⬇ Download** to download the model with real-time speed/progress monitoring and resume support.

*(On the first speech-recognition session, the lightweight local Whisper model downloads automatically in the background).*

---

## 🛠️ Building from Source

Libertide is built natively in **Rust** using `eframe` (`egui`):

### Prerequisites
- [Rust](https://rustup.rs/) (latest stable toolchain)
- C/C++ compiler (`MSVC` on Windows, `clang` on macOS, `gcc` on Linux)
- *Linux only:* `libasound2-dev`, `libx11-dev`, `libxtst-dev`, `libudev-dev`, `python3-gi` (for AT-SPI)

### Build Steps
```bash
# Clone repository
git clone https://github.com/anonympins/libertide.git
cd libertide

# Run in development mode
cargo run --release

# Run with Vulkan GPU acceleration (Windows / Linux)
cargo run --release --features vulkan
```

---

## 🤝 For Caregivers, Families, and Occupational Therapists

If you are assisting someone with diminishing autonomy, Libertide provides vital design guarantees:

- **Zero vendor lock-in**: users keep their favorite software, web browsers, and routines. Libertide doesn't replace their environment; it makes it accessible.
- **Adapts over time**: start with simple stabilized hover, introduce voice dictation, and transition to single-switch access whenever condition changes dictate.
- **Zero proprietary subscriptions required**: Libertide is completely free and open-source.
- **Safety first**: pressing `Escape` instantly returns full manual control to the user or caregiver.

---

## 🗣️ Core Voice Commands Guide

Libertide understands English, French, and most modern languages:

| Category | What you can say out loud |
| :--- | :--- |
| **Interface Control** | *"Hide"* • *"Show up"* • *"Emergency stop"* • *"Stop"* |
| **Privacy & Security** | *"Clear clipboard"* • *"Lock session"* • *"Lock PC"* • *"Ergonomic break"* |
| **Eye Tracking & Gaze** | *"Enable snapping"* • *"Disable snapping"* • *"Tare / Calibrate"* • *"Continuous mode"* |
| **Virtual Keyboard** | *"Virtual keyboard"* • *"Open keyboard"* • *"Keyboard mode"* |
| **AAC Pictograms** | *"AAC board"* • *"Tableau CAA"* • *"Mode CAA"* • *"Pictograms"* |
| **Vision & Files** | *"What do you see?"* • *"Describe this image"* • *"Read this PDF / document"* |
| **Home Automation** | *"Turn on the light"* • *"Turn off living room"* • *"Open blinds"* • *"Set heating to 21 degrees"* • *"Raise the bed"* |
| **Medical Bed Scenes** | *"Sleep mode"* • *"Meal mode"* • *"Work mode"* • *"Relax mode"* |
| **Autostart** | *"Enable autostart"* • *"Disable autostart"* • *"Check autostart"* |
| **Instrument & Rhythm** | *"Drum machine"* • *"Music mode"* • *"Play music"* |
| **Window Focus** | *"Focus Chrome"* • *"Bring Notepad to front"* • *"Switch to VS Code"* |
| **Live Subtitles** | *"Start subtitles"* • *"Stop subtitles"* • *"Active les sous-titres"* |
| **Auditory Radar** | *"Enable sound map"* • *"Disable sound map"* |
| **Pointing & Clicking Help** | *"Hover mode"* • *"Numbers"* / *"Badges"* • *"Click 3"* • *"Switch mode"* |
| **Display & Themes** | *"Zoom in"* • *"Zoom out"* • *"Reset zoom"* • *"High contrast"* • *"Next theme"* • *"Switch to English / French / German / Spanish"* |
| **Dictation & Writing** | *"Dictation mode"* • *"New line"* • *"Delete word"* • *"Stop dictation"* |
| **Reading & Summaries** | *"Summarize this page"* • *"Analyze page"* • *"What is this video about?"* • *"Read this text"* |
| **Workspace & Comfort** | *"Tile windows side by side"* • *"Mute sound"* • *"Close tab"* |
| **Reminders & Cron** | *"Remind me to take my medicine in 20 minutes"* • *"Remind me every hour"* • *"Timer 5 minutes"* • *"Cancel reminders"* |
| **Proactive Wellness** | *"Enable thoughts"* • *"Disable thoughts"* |

---

## ❓ Frequently Asked Questions (FAQ)

**Does Libertide work without expensive assistive hardware?**  
Yes, absolutely. That is the core mission: a standard webcam, any basic microphone, and a regular mouse or keyboard spacebar are all you need.

**Can I use professional eye-trackers like Tobii or GazePoint?**  
Yes. While Libertide provides a full built-in neural gaze tracker using standard webcams (via L2CS-Net ONNX), it also natively connects over TCP/UDP to OpenGaze and OpenTrack protocols for high-frequency hardware trackers.

**How does Libertide handle apps without native accessibility tags (canvas, legacy tools)?**  
Libertide includes an embedded OCR engine that scans visual screen regions in real time. Visual labels and controls in custom apps or remote desktops are automatically recognized, read aloud, and assigned click badges.

**Do my voice and private data remain private?**  
Speech recognition for continuous dictation runs directly on your local machine via Whisper. Your speech is not sent to external servers for continuous transcription.

**Can I use Libertide at school or at work?**  
Yes. Libertide acts as a non-intrusive transparent desktop overlay without modifying core operating system files or requiring elevated administrative rights for daily tasks.

---

<p align="center">
  <b>Libertide — Crafted with passion for autonomy and digital inclusion for all.</b><br>
  Distributed under a free, open-source license.
</p>