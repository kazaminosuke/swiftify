<div align="center">

<img src="packaging/icons/swiftify-256.png" width="128" alt="Material Audio icon">

# Material Audio

A Qt Quick desktop music player with a Rust audio engine and Material 3 Expressive UI.
This fork is developing fully native YouTube Music playback alongside a local music library.

</div>

## Development status

`main` is the development and trial branch. It plays YouTube Music
natively through the Rust audio engine in the main window (home, search,
albums, artists, playlists, library, history, radio, lyrics) next to the local
library; Spotify is optional and off in the CachyOS release. See the
[feature audit](docs/feature-audit.md) and [roadmap](docs/development-roadmap.md)
for what is verified, and [AGENTS.md](AGENTS.md) for the requirements. It is a
fork of [Swiftify](https://github.com/swiftify-org/swiftify).

For the app rename, alternate icons and upgrade compatibility, see the
[branding and migration notes (日本語)](docs/branding-migration-ja.md).

The desktop application includes a local library and playlists, metadata
editing, visualizers, EQ, ReplayGain, independent tempo and pitch, and
synchronized lyrics. The Linux target uses Wayland, MPRIS and PipeWire through
the desktop's audio compatibility layers. CachyOS with Hyprland is the primary
trial environment.

<table>
  <tr>
    <td><img src="assets/eq.png" alt="Equalizer, tempo and pitch settings" width="400"></td>
    <td><img src="assets/immersive.png" alt="Immersive player with visualizer and lyrics" width="400"></td>
  </tr>
</table>

## Install on CachyOS

From a checkout, build the Spotify-disabled Release against the system Qt (at
most four jobs) and install it for your user, without root:

```sh
tools/build-cachyos-release.sh --install
```

Material Audio then starts from the application launcher or as `swiftify` in a
terminal. The app lives in `~/.local/opt/swiftify`; settings, data, cache and
the YouTube Music sign-in stay in their usual places, so running the same
command again updates without losing them. The staged
`../dist/swiftify-<version>-cachyos-x86_64/` directory holds `install.sh` and
`uninstall.sh` for reinstalling or removing without a rebuild. See
[the install notes](packaging/cachyos/README.md).

## Try on CachyOS

The Linux packaging workflow produces the `linux-disabled` Artifact for a
trial with Spotify excluded at build time. The [CachyOS trial guide](docs/cachyos-trial.md)
covers download, checksum, a separate profile and hardware checks.

Start Material Audio and add local audio through the library. To display local lyrics,
place a same-stem `.lrc` or `.ttml` sidecar next to the recording. Enhanced
LRC and TTML support word cues, and the lyrics controls save timing corrections
per track. See [synchronized lyrics](docs/synchronized-lyrics.md) for file
selection and timing behavior.

Choose Japanese in Settings → Language or use a Japanese system locale. Qt
uses the system font fallback for Japanese glyphs.

## Build from source

The build needs CMake 3.24+, Ninja, a C++20
compiler, stable Rust, Qt 6.12.1+ (Base, Declarative and Shader Tools), and QCoro
Core and Network for Qt 6. Qt Test and QuickTest are required when testing.
On Linux, install the ALSA, PulseAudio, and libsecret development libraries
and a Wayland platform plugin for Qt. The first configure fetches Corrosion and fonts
with pinned revisions or hashes.

For an Arch-based system with the required Qt version and a Rustup toolchain
available:

```sh
sudo pacman -S --needed base-devel git cmake ninja pkgconf qcoro \
  qt6-base qt6-declarative qt6-shadertools qt6-wayland libpulse alsa-lib libsecret
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DENABLE_SPOTIFY=OFF
cmake --build build
ctest --test-dir build --output-on-failure
cmake --install build --prefix "$HOME/.local"
```

For a portable Linux x86_64 package, use a Qt kit with Wayland and Shader Tools.
The release tarball now targets Ubuntu 24.04 or comparable newer systems,
not 22.04. It needs `glslc`, SPIRV-Headers, Vulkan development files,
libarchive, FFmpeg 5.1+ (libswresample and libavutil development files),
patchelf and Python 3 to build. The script verifies and stages the official
[ONNX Runtime 1.32.0 CPU SDK](https://github.com/microsoft/onnxruntime/releases/tag/v1.32.0)
and its notices, **not** TIFA weights. The user supplies the system Vulkan
loader (`libvulkan.so.1`); a working hardware driver is optional. The
`.dependencies.txt` records the actual GLIBC requirement and external libraries.
Ordinary non-tarball CMake builds can still set `-DSWIFTIFY_AI_VULKAN=OFF
-DSWIFTIFY_AI_TIFA=OFF` for older systems.

The `--test` option runs the Qt tests with Xvfb. To recheck the extracted
runtime use `bash tools/linux-ai-runtime.sh verify /path/to/swiftify-directory`.
CI also runs a small ggml graph with Mesa lavapipe. This is a software
Vulkan test, not a discrete GPU benchmark. See the [Linux AI runtime notes (日本語)](docs/linux-ai-release.md).

```sh
./tools/build-linux-tarball.sh --qt "$QT_ROOT_DIR" --out dist --without-spotify --test
```

Other build paths are in the [Debian helper](tools/build-debian.sh),
[Windows helper](tools/build-windows.ps1) and [macOS packager](tools/build-macos-dmg.sh).
Use `CMAKE_PREFIX_PATH` with a compatible Qt kit when distribution packages are
older. Linux desktop integration is enabled by default and can be configured
with `SWIFTIFY_DESKTOP_INTEGRATION`.

### YouTube Music and local files

Material Audio opens YouTube Music by default. Search and browse in the main window
and play through the Rust audio engine. Local Files opens the local
library in the same window. Launch with `--local-only` for a local workspace
without YouTube Music catalogue requests.

On Linux, open Settings → Account to connect YouTube Music using Firefox and
the desktop Secret Service. Follow the pairing steps in Settings. Material Audio keeps
the session in the desktop keyring and uses Firefox only to sign in. Playback
and catalogue access are native. See the [CachyOS integration notes](docs/youtube-music-integration.md)
for the pairing requirements, development commands and verification status.

See the [feature audit](docs/feature-audit.md) and [development roadmap](docs/development-roadmap.md)
for the current functionality and planned verification.

### Optional Spotify

Build with `-DENABLE_SPOTIFY=ON` to include the Spotify integration.
It requires QtKeychain, OpenSSL on Linux, and Qt WebSockets when Soloist is
enabled. On Linux, account storage uses a Secret Service provider. The
application opens the YouTube Music workspace by default, including in builds
with Spotify support. Quit the running window before switching modes.

Launch `swiftify --enable-spotify` to open the Spotify workspace. The
`SWIFTIFY_ENABLE_SPOTIFY=1` environment variable sets the same default, and
`--disable-spotify` overrides it. Spotify playback through librespot requires
Spotify Premium. The Spotify account screen accepts a Spotify client ID with
the redirect URI `http://127.0.0.1:8898/login`. See
[upstream Spotify setup](https://github.com/swiftify-org/swiftify#before-you-start)
for service-specific instructions.

## Playback controls

An existing Material Audio process handles these commands from a second invocation.

| Flag | Action |
| --- | --- |
| `--immersive` | Open the immersive player |
| `--play-pause` | Play or pause |
| `--next` | Play the next track |
| `--previous` | Play the previous track |
| `--stats` | Open playback statistics |

`swiftify --version` prints the version and starts nothing.

For example, these Hyprland bindings open the immersive player and control playback.

```ini
bind = SUPER SHIFT, M, exec, swiftify --immersive
bind = , XF86AudioPlay, exec, swiftify --play-pause
```

## Development

See [Contributing](CONTRIBUTING.md), the
[native playback guide](docs/native-playback.md) and the
[historical records](docs/history/README.md). Lyrics translation, readings and
timing run on your computer: see [AI features](docs/ai-features.md).

## Authors and license

Swiftify was developed by [shred0s](https://github.com/shred0s) and the
[upstream contributors](https://github.com/swiftify-org/swiftify/graphs/contributors).
Material Audio is licensed under GPL-3.0-or-later. [License](LICENSE) · [Third-party licenses](THIRD_PARTY_LICENSES.md) · [Dependency notices](packaging/licenses/)
