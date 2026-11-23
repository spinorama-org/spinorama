# Spinorama native app

One GPUI codebase (copied from `gpui-toolkit/crates/gpui-spinorama`)
shipping to macOS, Linux, Windows, iOS, and Android. The app code is
the library in `src/`; `spinorama` is the desktop binary and `ios/`
/ `android/` are the mobile host crates.

## How measurement data is protected

All measurements ship inside the app as an encrypted `.spack` file
(see `../spinorama-pack`):

- Curves are stored at **display resolution only**: resampled onto
  a 200-point log-frequency grid (20 Hz–20 kHz), SPL quantized to
  0.05 dB, contours on the same grid. Extracted data is a degraded
  copy, never the raw measurements.
- Each measurement is its own ChaCha20-Poly1305 chunk over a
  deflated custom binary trace encoding. `strings` on the binary or
  the pack yields only catalogue names (already public).
- **There is no data key in the app.** At first unlock the app
  fetches the 32-byte pack key from spinorama-api with the user's
  bearer API key (`GET /v1/pack/key`), caches it in the OS
  credential store until the server expiry (30 days), and decrypts
  in memory only. The demo pack's key is public
  (`GET /demo/v1/pack/key`) and opens only the 10 demo speakers.
- Decoded full-pack curves carry the per-key ±0.05 dB fingerprint,
  so a leaked dataset identifies the account it came from. Demo
  data stays pristine, matching the API.
- Without a pack, the app falls back to the live API (previous
  behavior). `SPINORAMA_PACK=off` disables the pack;
  `SPINORAMA_PACK_PATH` / `SPINORAMA_PACK_URL` locate/download it.

Honest limits: a skilled reverse engineer with a valid account can
still dump decrypted curves from memory, and curves can be
re-digitized from screenshots. The design makes anonymous bulk
extraction require defeating the server key release, caps what a
leak is worth (display resolution), and makes leaks traceable.

## Graph options bar

Under the header row, a one-line bar (`Display: … Reset`) mirrors
the website's graph-options form: toggle chips for the on/off
options (trend, zones, annotations, grid, legend, …) and compact
dropdowns for the multi-choice ones, with the
menu set chosen per graph type: trend/zones/annotations/grid/
legend/smooth/SPL-range/palette/markers (+ phase when the payload
has a phase trace) on generic frequency and CEA2034 graphs, a
reduced set on the specialised directivity views, and the views' own
controls on the others — colourscale + colour bar
on contours (always the resampled raster used by the published
images; marching-squares isolines/bands are not offered), plane + frequencies on polar directivity, and
colourscale/wireframe/isolines/opacity (+ grid on 3D, frequency
on the sphere, as 10%-step and standard-band dropdowns replacing
the old sliders) on 3D/sphere. Graph views themselves carry no
control rows. The bar never wraps (it
scrolls horizontally on narrow windows), selections apply at
render time to a copy of the data, and the choice persists in the
OS credential store. Defaults equal the website's, except markers
default off to keep the app's plain-line look. Phase wrap /
remove-delay are not offered: the native renderer does not
recompute phase.

## Build a pack

```sh
make pack-keygen                       # once per pack kind
export SPINORAMA_PACK_KEY_B64=...      # full pack (also server env)
export SPINORAMA_DEMO_PACK_KEY_B64=... # demo pack (also server env)
curl -s https://api.spinorama.org/demo/v1/speakers > build/demo-speakers.json
make pack-demo                         # build/packs/demo.spack (~2 MB)
make pack-full                         # build/packs/measurements.spack
```

Server side (supervisor env, then restart spinorama-api): set the
same two variables. Unset = endpoints answer 503, app cannot
unlock that pack. ErinsAudioCorner measurements never enter packs.

The full pack is large (order of a few hundred MB); ship it as a
first-launch download (`SPINORAMA_PACK_URL`, app-private storage),
not inside the store bundle. The demo pack is small enough to
bundle (iOS host copies the bundled `measurements.spack` resource
into Documents on first launch).

## Build per platform

| Target | Command | Notes |
|---|---|---|
| macOS | `make native-ui` | `spinorama` desktop binary (verified) |
| Linux | `make native-ui` on Linux | needs GPUI dev libs (`libfontconfig/wayland/vulkan/xcb/dbus/systemd` `-dev`); verified built natively on `web01.spin` (x86_64) and launched under Xvfb+lavapipe — binary in `build/native/linux-x86_64/` |
| Windows | `make native-ui` on Windows, or cargo-xwin from macOS (below) | verified PE32+ via cargo-xwin with static CRT — binary in `build/native/windows-x86_64/`; run-on-Windows check pending a powered-on Windows host |
| iOS | `cd crates/spinorama-native-ui/ios && ./build-rust.sh && xcodegen generate` | then open `Spinorama.xcodeproj`; signing needs your Apple team (simulator build verified) |
| Android | `crates/spinorama-native-ui/android/build-rust.sh && cd crates/spinorama-native-ui/android/gradle && ./gradlew assembleDebug` | needs cargo-ndk, NDK 27.x, JDK; debug APK under `app/build/outputs/apk/debug/` (verified) |

Type-check both mobile hosts from macOS with
`make native-ui-check-mobile`.

Windows from macOS (cargo-xwin; needs homebrew `llvm`+`lld` and a
`nasm` binary on PATH for aws-lc):

```sh
cargo binstall cargo-xwin
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo xwin build --release -p spinorama-native-ui --bin spinorama \
  --target x86_64-pc-windows-msvc
```

Linux on the dev host without sudo: `apt-get download` the `-dev`
packages, `dpkg-deb -x` them into `~/local-dev/root`, repoint the
`.pc` prefixes and `.so` symlinks at it, and build with
`PKG_CONFIG_PATH=$HOME/local-dev/root/usr/lib/x86_64-linux-gnu/pkgconfig:$HOME/local-dev/root/usr/share/pkgconfig`.

## Run desktop with a pack

```sh
SPINORAMA_PACK_PATH=build/packs/demo.spack \
SPINORAMA_USE_DEMO=1 ./target/release/spinorama
```

For the full pack, sign in with your API key in the app (stored in
the OS credential store, service `gpui-spinorama`).
