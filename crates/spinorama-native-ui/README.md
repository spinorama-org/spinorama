# Spinorama native app

One GPUI codebase (`crates/spinorama-native-ui`)
shipping to macOS, Linux, Windows, iOS, Android, and WebAssembly. The app code is
the library in `src/`; `spinorama` is the desktop/web binary, `spinorama-render-images`
is the headless batch image renderer, and `ios/` / `android/` are the mobile host crates.

## Open interactive measurements

Open a speaker or headphone while connected. The app loads eligible curves from
the public API. The measurement record includes the original source and licence.
When numerical data is unavailable, the app displays the published graph if one
exists. Recent published images can also be opened offline.

## Generate EQ from a measurement

Open the **EQ** section for a speaker or headphone and choose **Run AutoEQ**.
For an imported room measurement, choose **Generate room EQ**. The setup shows
the source measurement and, where applicable, the target curve.

Choose an objective and optimizer. Set the number of peak filters, the
evaluation budget, and the Q, gain, and frequency limits. Room EQ uses a
cut-only gain range. Select **Generate** to save the result for that measurement
in the local EQ library.

The generated preset shows its source, any target used, and the metric before
and after EQ. Speaker and headphone presets show preference scores. Room
presets show the RMS error in dB relative to the measured room tilt. Select
**Show reference vs EQ** to compare the curves or **Export EQ** to save the
preset file.

## Tune a speaker EQ

Choose **EQ → Manual EQ** to start flat, or select **Tune a copy** in an
existing preset. Pick a measured curve to compare it with the filtered response as
you edit frequency, gain, Q, or preamp. **EQ gain** shows the filter transfer alone.
Use the headroom control to reduce preamp gain when a boost would exceed 0 dB.
**Save preset** adds the result to that speaker’s local EQ library for export.

## Model bass in your room

Open **Room fit** from Explore, or from a speaker’s Details page under **Jump to**.
Enter the rectangular room dimensions, choose a furnishing and a listening distance,
and optionally select a measured speaker. Move the source and listener along three
axes and change frequency to see peaks and nulls on the listener-height slice. A
mirrored second sub plays the same signal at equal gain. The seat graph covers
20–200 Hz. With a speaker selected, it compares the measured on-axis response with
the estimated response at the listening position.

The interactive preview uses third-order image sources with uniform wall absorption.
Levels are relative to one omnidirectional source at one metre. The prediction
assumes the selected speaker radiates omnidirectionally in this bass range.
On desktop, **Run Sonium** uses Sonium’s fast-hybrid room solver for the current
geometry. Install the Sonium Python bindings and NumPy in a Python environment,
then launch the app with that interpreter, for example:

```sh
SPINORAMA_SONIUM_PYTHON=/path/to/venv/bin/python cargo run -p spinorama-native-ui --bin spinorama
```

## Use a local API

```sh
SPINORAMA_API_BASE=http://127.0.0.1:8000/v1 cargo run --release -p spinorama-native-ui --bin spinorama
```

Browse, Compare and Similar use the catalogue on the configured host. If the host
serves only the API, the app reads the public speaker and headphone metadata through
the API. Product photos load from the configured host first. If it has no photo
at that path, the app tries spinorama.org. For ten products whose photos are
missing there, it requests the photo from the manufacturer. The app caches
successful downloads for offline use. Measurement data, graph images and
published EQ files use the configured host.
The app caches the catalogue separately for offline use. An explicit `--dev` URL
takes precedence over the environment variable.

## Refresh a saved catalog

Browse, Compare, Similar, rankings, Statistics, and the EQ libraries can use
catalog data saved on your device. Select **Refresh** beside the catalog
status to check for updates while you keep using the current results. If the
refresh fails, the app keeps those results and offers another refresh.

## Graph options bar

Use the full-screen graph picker to switch graphs for the current speaker
and measurement version. Tap **Display** beside the picker on phones and
in short windows. Larger windows show the controls directly. Frequency
graphs offer options such as legend placement, smoothing, SPL range, and
markers. Where a graph has known trace abbreviations, choose **Legend labels**
in **Display** to show **Short**, **Full**, or **As published** labels. The
Values table and screen-reader controls use full names. Save the choice for a
plot family from Display or Settings.

On CEA2034, horizontal and vertical SPL, and other supported frequency
plots, use **Display → Curves** to show or hide individual curves with the
legend on or off. On wider windows, choose **Curves** in the graph toolbar.
The plot and Values table use the same visibility settings. The SPL list
starts at On Axis and lists the closest angles first.

On compact screens, **Curves** opens a dedicated view. Choose **Display
options** to return to the settings or **Done** to return to the plot or its
Values table.

Use the list’s adjustable action in VoiceOver to scroll longer **Curves**
and **Values** lists. Android accessibility services expose forward and
backward scroll actions as rows become available.

On narrow speaker plots, **Share** or **Copy** uses the exact graph link.
**Reset** restores the frequency range. On narrow headphone plots, use **+** and **−**
to zoom. **Values** and **Reset** are on the same row.
When a frequency plot has annotations, choose **Chart notes** to read them at
the current plot text size. **Show plot** returns to the same zoom and cursor.
On an interactive speaker plot, open **Inspect** and **Values**. The **‹ Hz**
and **Hz ›** buttons move the cursor while the table stays open. Each step
covers one percent of the visible frequency axis.
On **On Axis** plots with unwrapped phase data, use **Group delay** in
**Display** to switch to milliseconds while keeping your zoom and cursor.
**Remove estimated delay** switches between corrected and measured phase
as the basis for the estimate. In **Compare**, both measurements need phase
data for this view.

The standalone **Group Delay** plot shows two audibility references. In
**Values**, each reference appears once. **Extended reference** identifies
values on the dashed sections below 500 Hz and above 4 kHz. Use the legend
to hide or show a reference. The curves use bounds from the pink-impulse
listening test. [Audibility of Group-Delay Equalization](https://research.aalto.fi/en/publications/audibility-of-group-delay-equalization/)

Contour and polar views have their own controls for color, angles, and
frequencies. Select **Save as family default** to reuse your settings on
other graphs in the same family. **Reset display** returns to those defaults.

In **Settings**, choose a graph family under **Plot defaults for** to edit its
defaults and see an example of that graph. With **All plots** selected, use
**Preview graph** to choose the example while editing the shared defaults.
The examples update as you change the display and are available offline.
Choose **Frequency charts** to preview phase and group delay. With
**Frequency charts** selected under **Plot defaults for**, changes apply to
that family. With **All plots** selected, they update the shared defaults.

To save a complete setup, choose **All plots**, enter a name, and select
**Save plot preset**. Selecting its name restores the shared defaults and
each plot family's settings. Presets saved by earlier versions apply the
shared defaults they originally captured.

To add a shortcut, select **Pin graph** on a speaker detail page or **Pin**
beside the headphone graph picker. A headphone shortcut keeps both the
view, such as **EQ for Harman**, and the graph, such as **Target deviation**.
It appears on measurements that offer that plot. Use **Settings** to reorder
or remove pinned graphs.

When Android recreates the app's screen, it reopens the selected speaker or
headphone measurement and graph. The app restores the full-screen state,
frequency zoom and cursor, and plot display overrides. On a speaker contour,
it also restores the selected view, frequency, and angle.

**Graph** and **EQ** open a gallery for the selected measurement. The app plots
available numerical data on the device. A private measurement can still show
its published image. **Graph vs EQ** places the reference and corrected plots
side by side on desktop and stacks them on a phone. Gallery figures keep their
aspect ratio as the available width and height change. Select a plot to enlarge it.

Open an **On Axis** graph, then choose **Display**. **Phase** appears when the
measurement includes a phase trace. **Wrap phase** switches between the ±180°
view and unwrapped phase. **Remove estimated delay** appears when the
generator has estimated a delay. These controls also work with compatible native
curves in **Compare**. Existing payloads and packs show their published phase
trace. Regenerating the measurement or rebuilding its pack from updated payloads
adds the variants.

On a contour **Map**, enable **3 dB bands** in **Display** to see level ranges
from −30 to +3 dB. The colorbar shows the same bands, and the cursor
reports the underlying level at the selected frequency and angle.

Use **Scale length** and **Scale thickness** in **Display** to resize the
visible color scale on a contour map, 3D surface, or globe. Length is a
percentage of the available width. Thickness is in logical pixels.
**Auto** follows the view's layout. To reuse the size, choose **Save as
family default** or change the settings under **Contours, surfaces and
globes**.

## Inspect a contour plot

Tap the **Map** or **Polar cut** to inspect the measurement. When you switch
to **3D**, the marker follows the same frequency and angle. Use the Hz and
angle buttons to move the marker. The reading shows **No sample** at gaps in
the data.

Open **Values** to list the measured angles at the current frequency.
Select an angle, then open **Frequencies** and select a frequency to move
the probe to an exact grid point. Each row shows the level and whether it
is a sample or an interpolation. If the grid has a gap, the row shows
**No sample**. Select **Show plot** to return to the plot with the same probe.

The measured **Globe** shows frequency as distance from the center. Select
**3D estimate** to view the selected frequency using both measured planes.
**Measured values** opens the measured globe's grid from either view.
Use **− Hz** and **+ Hz** beside the estimate to step by one sixth of an octave.
The shared range excludes frequencies marked unmeasured. If the selected
frequency falls outside it, step toward the range to move to its nearest boundary.
On a measured plot, focus the plot and press **←** or **→** to change frequency.
Press **↑** or **↓** to change angle. Press **Home** or select **Reset probe**
to return to the initial reading.

On a 3D surface or globe, drag to rotate and pinch to zoom. Open **Camera**
for rotation, tilt, and zoom buttons.
On a 3D surface, choose **Display → Plot text → Large** to enlarge the axis
titles and tick labels. Use **Save as family default** to keep the text size
for contour plots.
With the plot focused, use the arrow keys to rotate. Press **Page Up**
or **Page Down** to zoom. Press **Home** or select **Reset view** to restore
the original camera framing.

## Inspect a full-screen comparison

After both measurements load in **Compare**, select **Full screen**.
For supported graphs, choose **Overlay** or **Paired** with interactive
plots or public images. **Overlay** draws both measurements on the same
axes. In a paired comparison, open **Display → Paired plots** and choose
**Auto**, **Stacked**, or **Side by side**. Side by side uses a stacked layout
on narrow screens. A saved comparison keeps your arrangement.

To reuse the arrangement, select **Save as family default** or change
**Paired plots** in **Settings**. Similar uses the same defaults for paired
image previews.

**Edit comparison** lets you change the current chart's display. Settings
such as plot text size still follow the defaults for that graph family
unless you change them in the comparison. Use **Reset display** to restore
all family defaults.

To keep a full-screen view, select **Saved**, then **Save current comparison**.
Enter a name and select **Save**. Select the saved name to reopen the same
measurements, graph, and display options. When interactive curves are
available, the saved view also restores the zoom, cursor, hidden curves,
and whether Difference and Values were open. Select **Chart** to return to
your current view.

Interactive paired plots share the frequency range and cursor. Tap a
chart to select a frequency or pinch to zoom. In **Values**, use **‹ Hz**
and **Hz ›** to move the shared cursor. In full screen, the controls and
column headings stay visible as you scroll the readings.

**Chart notes** lists the available annotations separately for measurement A
and measurement B in a full-screen interactive comparison.

In a full-screen interactive comparison, open **Display** to adjust plot
text, curve width, palette, legend, and other chart options. The cursor
and zoom stay in place. Use **Save as family default** to reuse the display
settings on other plots in that graph family.

Open **Display → Curves** to show or hide individual curves with the legend
on or off. Overlay and Paired list the curves for A and B. Difference lists
the curves for B minus A.

**Shared axes** means the server rendered both public images with the same
frequency and vertical scales. **Independent axes** means the app loaded
the available images individually. Read the scale on each plot before
comparing their levels.

For compatible interactive SPL plots, choose **Difference** in full screen.
The chart shows B minus A in dB for matching curves over their shared
valid frequency range. Missing samples leave gaps. **Values** indicates
when either measurement needed interpolation at the cursor frequency.
When the measurement publishes a validity limit, the speaker and Compare
plots shade the frequencies outside that limit.

When iOS restores the scene or Android recreates the activity, Compare restores
Difference, the cursor, zoom, and an open Values panel after it reloads
compatible curves. If only public images are available, it uses the
comparison's Overlay or Paired layout. A new link opens its own destination.

Select **Compare** at the top to return to the comparison with your zoom and
cursor still active. **Full screen** also opens saved and published graph
images for measurements without interactive curves.

Return from full screen to share a comparison. Select **Share** or
**Copy link**. The link keeps both measurements, the graph, and the
**Overlay** or **Paired** selection.
The website uses its own paired-plot arrangement. To share from the website,
choose **Layout** and copy the address.

On iOS and Android, **Share link** opens the system share sheet. Choose
**Copy** there to put the link on the clipboard. Desktop and web use
**Copy link** to copy directly.

## Inspect a headphone plot

Open **Full-screen plot** and use the graph picker above the chart to switch
plots for the selected measurement. Pinned plots appear first. Choose a plot
marked **Saved image** to open it offline. Select **Details** to return to the
selected plot on the detail page.

On an interactive plot, pinch to zoom around the gesture. Tap to select a
frequency, then drag to move the cursor. Close inspection with **Done**
before dragging a zoomed plot to pan it.

Open **Display** to adjust plot text, curve width, palette, markers, grid,
legend, smoothing, and dB range. **Reset display** restores the inherited
settings and keeps the current zoom. **Save as family default** applies
your changes to other headphone plots.

Open **Display → Curves** to show or hide individual curves even when the
legend is off.

Open **Values** to read each visible curve at the selected frequency.
The rows show the unit and distinguish a sample from an interpolated
value. Use **‹ Hz** and **Hz ›** to move the cursor. The link button below
the readings shares the current measurement graph.

## Get help for the current screen

Select **?** in the toolbar of a plot, comparison, ranking, Statistics chart,
or EQ screen. The first section explains what the current screen shows and
how to use it. Select **Back** to return to your chart or results. Screen help
works offline. The links under **Online manual** open the website.

## Inspect speakers in Statistics and Pareto

On a narrow screen, use the chart picker to switch views. **Filters** shows
the number of active filters. Open **Options** to edit a **Custom** chart, save
or reopen a query, or share a link. Select **Options** again to close it.

Open **Full screen** to pinch around a point or use **Zoom in** and **Zoom
out**. Swipe the zoomed plot to pan, or focus the plot and use the arrow
keys. **Reset view** shows the full chart again. The **Results** tab keeps
the full result set while you zoom.

Use **Display** on the chart to adjust plot text, palette, legend, grid, and
line width where the chart draws lines. Changes keep your zoom and selected
speaker. **Reset display** restores the family defaults. **Save as family
default** applies your choices to Statistics and bar charts.

On a scatter or speaker bar chart, tap a mark to see the selected speaker
and its axis values. When several speakers are close together, choose
**Nearby** to see the matches in order of distance from your tap. Select
a row to open that speaker's measurement. **All plotted speakers**
switches back to the full results list and restores its search.

When models share a spot on the Pareto frontier, the frontier list includes
each model. Select one to open its measurement.

On a histogram, box plot, or violin plot, open **Results** and select a bin
or group to see its speakers and their values. Open a speaker to see its
measurement. **Statistics** returns to the same speakers, and **Results**
returns to the bins or groups.

If the catalog refreshes or the phone restores the app, Statistics keeps
the selected speakers and the search in an open list. If the bin, group,
or nearby selection disappears from the chart, the app returns to **Results**.
When the phone restores a speaker opened from Statistics, select **Statistics**
to return to the previous chart or list at the same scroll position.

Box and violin plots label their groups below the plot, including when the
legend is hidden. Zoom in to read the labels on crowded charts.

**Share link** includes the Statistics chart and its filters.
On the website, use **Link to chart** for a score distribution or component.
For a **Custom** chart, select **Render Chart** and copy the address.

## Share a Similar view

In **Similar**, choose a reference speaker and graph, then use the link
button. The link opens the same view in the app and on the website. To
share a specific pair, open it in **Compare** and share the comparison link.

On iOS and Android, return to the same app window to reopen the reference,
graph, and expanded preview after the system reclaims the background process.

Public images in **Compare** and **Similar** can use the app's theme, curve
palette, and large plot text. When the comparison renderer cannot draw an
overlay, the app can request a rendered image for each measurement. If
only one image is available, the app shows it and labels the missing side.
Saved images can reopen offline.

## Enlarge a published plot

Open a speaker or headphone plot in full screen and select **Zoom image**.
In full-screen **Compare**, select **Zoom image** beside the overlay or the
measurement you want to read. In **Similar**, select **Preview**, then
**Zoom image** beside the overlay or measurement.

Pinch or use **+** and **−** to zoom. Drag the enlarged image to pan, or use
the arrow keys. Select **Fit** to see the whole image and **Done** to return
to the plot or preview. Saved images support the same controls offline.

## Find a speaker

Type a brand or model in **Browse** or **Speaker ranking**. Search also accepts
partial model names and common misspellings. In **Browse**, typing changes the
default sort from **Latest review** to **Relevance**. You can select another
sort under **Filters and sort**. In **Speaker ranking**, choose **Relevance**
under **Sort by** to put the closest matches first.

## Compare published measurements in Speaker ranking

In **Explore**, open **Speaker ranking**. Each row uses the speaker's default
measurement. If a speaker has several versions, select its measurement count
to see the preference scores, F3, flatness, and review links. Select **Open
graphs** on a measurement to open that version. **Measurements** returns to
the versions, and **Ranking** returns to the same search and scroll position.

Select **Filters** to choose a reviewer or limit results by price, F3, or
other measurements. The **Show** button displays the number of matching
speakers and takes you back to the results. Use the link button to share the
current search, filters, and sort.

## Browse a measurement’s graphs

Open **Data & EQ** to see the selected measurement's source and reviews.
If the catalog includes a license link for that measurement, open it with
**Measurement license**.

Open a speaker, choose a measurement version, then select **Graph**.
Select a preview to open the full-screen graph. Use **Gallery** to return to
the same position.

In **Settings**, set **Graphs per row** to one, two, or four. The gallery uses
fewer columns when the window is too narrow. Previews load as you scroll and
remain available offline while cached.

Select **Saved images** in the gallery to see the cached images for the
selected measurement. Open one to zoom and pan offline. **Done** returns
to the saved view. Select **All images** to see every published plot.
The graph picker also marks **Saved image** beside the cached plots for the
current measurement, so you can switch plots offline from full screen.

## Filter and share headphone results

Open **Headphones** or **Headphone ranking** from **Explore**. Search by
brand or model, then use **Filters and sort** to narrow by category,
connectivity, reviewer, measurement quality, or price in USD. Choose
**Hybrid** for headphones that support both wired and wireless playback.
Wired playback can use analog or USB audio.

The filter screen shows how many headphones match. Use the link button on
the results screen to share the current search, filters, and sort.

Open a result and choose a measurement version when several are available.
**Measurement details** shows the available notes, specifications, and
connectivity source. It also shows **Measurement license** when the selected
version has a published license link. Review links follow the selected
measurement. If you choose another version, the score is labeled as the
default measurement’s score.

When browsing public plots, the app opens the first available measurement if
the default has no public plot. Versions labeled **No public plots** still
open their measurement details. The graph link preserves the exact version
and graph displayed when a public page exists for it.

## Find and share EQ presets

Open **Speaker EQ** or **Headphone EQ** from **Explore**. Search by brand
or model, or choose **Filters and sort**. The results show models with
published presets, their default preset, and the preset count when there
are alternatives.

The link button shares the current library search, filters, and sort. Open
a model to see its filters and choose a preset. **Copy file link** on the
preset screen shares the published EQ file.

## Export an EQ preset

Open a preset in **Speaker EQ** or **Headphone EQ**. Choose **Export EQ file**,
then pick a location in the system file picker. Copy or export the preset while
connected to cache its published text file for offline use.

## Build per platform

| Target | Command | Notes |
|---|---|---|
| macOS | `just native-ui-macos` | Disk image in `build/native/macos/` |
| Linux | `just workspace-build`, then `just native-ui-linux-deb` on Debian or Ubuntu | Package in `build/native/linux/` |
| Windows | Build the x86-64 release binary, then run `just native-ui-windows` | Installer in `build/native/windows-x86_64/` |
| iOS | `cd crates/spinorama-native-ui/ios && xcodegen generate` | Open `Spinorama.xcodeproj` and build the Spinorama scheme |
| Android | `crates/spinorama-native-ui/android/build-rust.sh && cd crates/spinorama-native-ui/android/gradle && ./gradlew assembleDebug` | Needs cargo-ndk, NDK 27.x, Android SDK Platform 36, and a JDK. The debug APK is in `app/build/outputs/apk/debug/`. |

Type-check both mobile hosts from macOS with
`just native-ui-check-mobile`.

Android uses the IBM Plex Sans and Lilex fonts from the pinned GPUI toolkit
for SVG chart text. The APK includes both font notices in `assets/font-notices/`.

### Run on the iOS simulator

Install Xcode, an iOS simulator runtime, XcodeGen and the Rust targets below.
From the repository root, run these commands on an Apple silicon Mac.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
xcrun simctl list devices available
just ios-sim <device-UUID>
```

If your simulator is already booted, run `just ios-sim` with no argument.
The recipe builds the Release app, installs it, launches it and opens the simulator window in Device Hub or Simulator.

### Prepare an iOS build for TestFlight

1. Register the explicit App ID `org.spinorama.apps`, enable **Associated Domains**, and select that ID when creating the iOS app record in App Store Connect.
2. Generate an **App Store Connect** provisioning profile for the ID using your **Apple Distribution** certificate. The certificate's private key must be available in your Mac's Keychain. [Apple provisioning guide](https://developer.apple.com/help/account/provisioning-profiles/create-an-app-store-provisioning-profile/)
3. From the repository root, run the recipe with the downloaded profile and a new build number for this marketing version. For example:

   ```sh
   just testflight "$HOME/Downloads/Spinorama.mobileprovision" 3
   ```

The recipe installs the profile in Xcode's user profile library, archives the device app,
exports it and verifies the IPA's signature, profile, bundle ID, build number,
privacy manifest and universal-link entitlement. It prints the IPA path under
`build/native/ios-store/`. Upload that IPA using Transporter. Once Apple processes
the build, select it in App Store Connect under **TestFlight**. [Upload builds](https://developer.apple.com/help/app-store-connect/manage-builds/upload-builds)

For a local device build before you have the profile, run `just ios-archive 3`.
The output is an unsigned `.xcarchive`. The website's
`conf/mobile-app-signing.json` needs the App ID prefix from the verified profile
for universal links. See **Publish mobile app links** below.

### Prepare a Microsoft Store build

On a Windows x64 build machine, install Rust's MSVC toolchain, Visual Studio C++
build tools, the Windows SDK (including `fxc.exe` and `MakeAppx.exe`), Python with
Pillow, Git Bash and just. Copy the package name, publisher and publisher display
name from the app's **Product identity** page in Partner Center. From Git Bash:

```sh
just microsoft-store --identity "$PACKAGE_NAME" --publisher "$PACKAGE_PUBLISHER" \
  --publisher-display-name "$PUBLISHER_DISPLAY_NAME" --version 1.0.0.0
```

The recipe builds the x64 executable, verifies its Direct3D shaders, and packages
it with its icons and `spinorama://` handler. Upload the resulting `.msix` from
`build/native/windows-store/` to Partner Center. Use `--display-name` if the
reserved product name differs from Spinorama, `--binary` to package a prebuilt
x64 executable, or `--certificate-thumbprint` to sign a package for local installation.
Use a four-part version with a positive major version and a final zero.
[Microsoft Store package requirements](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-package-requirements)

### Prepare an Android release

For an Android release, supply these values through the environment and run
`./gradlew assembleRelease bundleRelease` from the Gradle directory.

| Variable | Value |
| --- | --- |
| `SPINORAMA_ANDROID_KEYSTORE` | Path to the release keystore |
| `SPINORAMA_ANDROID_STORE_PASSWORD` | Keystore password |
| `SPINORAMA_ANDROID_KEY_ALIAS` | Signing key alias |
| `SPINORAMA_ANDROID_KEY_PASSWORD` | Signing key password |

Gradle signs the APK and app bundle when all four values are set. With all
four unset, it builds unsigned artifacts for external signing. The outputs
are in `app/build/outputs/`. If GraalVM fails to link the Android JDK image,
set `JAVA_HOME` to the JDK bundled with Android Studio.
[Android app signing](https://developer.android.com/studio/publish/app-signing)

### Publish mobile app links

Use `https://www.spinorama.org` for links that should open the mobile app
when it is installed. The bare domain redirects to the canonical site.

Set `apple_app_id_prefix` in `conf/mobile-app-signing.json` to the prefix
of `application-identifier` in the signed iOS app. Set
`android_signing_sha256` to the SHA-256 certificate fingerprints of the APKs
users install. For Google Play releases, use the Play App Signing certificate.
The file contains public signing identifiers. [Apple associated domains](https://developer.apple.com/documentation/xcode/supporting-associated-domains) · [Android website associations](https://developer.android.com/training/app-links/configure-assetlinks)

Run `just build` and `just check-public-dist`. The production build writes
the configured platform files under `dist/.well-known/`. The production
nginx configuration serves these files directly as JSON over HTTPS.

Before publishing, check the signed iOS device app that contains the
embedded provisioning profile against the generated website association.
The verifier checks the App ID and Associated Domains entitlement and
checks that the association includes the routes supported by Spinorama.

```sh
python3 -m scripts.verify_ios_app_links app path/to/Spinorama.app \
  dist/.well-known/apple-app-site-association
```

To check the certificate before publishing, run the verifier from the
repository root with the APK that users install. For a Play release, use an
APK signed by Play. The verifier checks the signer, the HTTP and HTTPS routes
in the compiled manifest, and the generated website association. The
association must list the supported routes before the catch-all exclusion.

```sh
python3 crates/spinorama-native-ui/android/verify_app_links.py \
  --build-tools "$ANDROID_HOME/build-tools/36.0.0" \
  path/to/distribution.apk dist/.well-known/assetlinks.json
```

After publishing the association files, install the signed apps and open a
shared Statistics or Compare link from another app to verify that it opens
Spinorama.

### Install the desktop apps

On macOS, run `just native-ui-macos` from the repository root with Python 3
and the Xcode command-line tools installed. Open the disk image and drag
**Spinorama** onto **Applications**. The installed app handles
`spinorama://open/` links, including `spinorama://open/statistics.html`.

The macOS recipe uses ad hoc signing for local installs. For distribution, use
a Developer ID Application signing identity and a Keychain profile created
with `xcrun notarytool store-credentials`. The following command submits the
disk image to Apple, staples the ticket, and verifies the result.
[Apple packaging guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

```sh
python3 crates/spinorama-native-ui/macos/package.py \
  --sign-identity "Developer ID Application: …" \
  --notary-profile spinorama-notary
```

Use the `-notarized.dmg` output for distribution. The command prints the
submission ID for retrieving Apple's log with `xcrun notarytool log`.
If you only need a Developer ID–signed image, pass `--sign-identity` alone.

Windows release builds need the SDK shader compiler `fxc.exe` so GPUI can
embed its Direct3D shaders. For a macOS cross-build, install Homebrew
`llvm`, `lld`, and `nasm`. Set `GPUI_FXC_PATH` to an executable that can
run the Windows SDK compiler with FXC arguments. Use a fresh Cargo target
directory when you configure or change the compiler.

```sh
cargo binstall cargo-xwin
GPUI_FXC_PATH="/absolute/path/to/fxc-wrapper" \
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo xwin build --release -p spinorama-native-ui --bin spinorama \
  --target x86_64-pc-windows-msvc --target-dir target/windows-release
just WINDOWS_BINARY=target/windows-release/x86_64-pc-windows-msvc/release/spinorama.exe native-ui-windows
```

Install NSIS before running `just native-ui-windows`. The target checks the
executable for compiled vertex and pixel shaders before packaging. The
installer adds a Start menu shortcut and handles `spinorama://open/` links
for your Windows account. Uninstall Spinorama from **Installed apps**.

For Debian or Ubuntu, build on the distribution and architecture where you
plan to install. Install the GPUI development libraries, `dpkg-dev`, and
Python 3.11 or newer. Run `just workspace-build` and `just native-ui-linux-deb`.
Install the resulting package with `sudo apt install ./path/to/spinorama.deb`.
The package adds a **Spinorama** launcher and registers `spinorama://open/`
links with the desktop.

Linux on the dev host without sudo: `apt-get download` the `-dev`
packages, `dpkg-deb -x` them into `~/local-dev/root`, repoint the
`.pc` prefixes and `.so` symlinks at it, and build with
`PKG_CONFIG_PATH=$HOME/local-dev/root/usr/lib/x86_64-linux-gnu/pkgconfig:$HOME/local-dev/root/usr/share/pkgconfig`.

### Build the WebAssembly viewer

Install nightly Rust with `rust-src` and the `wasm32-unknown-unknown` target.
Match the `wasm-bindgen` CLI to the library version in `Cargo.lock`. Run these
commands from the repository root.

```sh
cargo +nightly --config crates/spinorama-native-ui/wasm-target.toml \
  build -Z build-std=std,panic_abort --release --locked --target wasm32-unknown-unknown \
  -p spinorama-native-ui --bin spinorama
wasm-bindgen --target web --out-dir build/native/wasm \
  target/wasm32-unknown-unknown/release/spinorama.wasm
cp crates/spinorama-native-ui/index.html build/native/wasm/index.html
```

Serve `build/native/wasm` and open `index.html` in a browser with WebGPU.
Serve the files with
`Cross-Origin-Opener-Policy: same-origin` and
`Cross-Origin-Embedder-Policy: require-corp` for shared memory. The viewer
fetches measurements from the public Spinorama API.

## Run the regression tests

From the repository root, run `just workspace-test` to include native unit
and GPUI interaction tests. On a Metal-capable Mac, run `just test-native-replay` to
exercise the app against a local HTTP fixture and compare its screenshots.
The replay uses the Python interpreter selected by `PYTHON` and requires
Pillow. CI uses Pillow 13.0.0.

The fixture includes a downsampled public Cambridge Audio LR S measurement from
Erin’s Audio Corner. The replay checks a recorded 1 kHz value in the reference
plot and uses a synthetic 3 dB correction to catch swapped EQ panels. Other
journeys check anonymous and keyed access, delayed responses during selection
changes, ranking navigation, and decoded photo reuse after scrolling.

Replays write screenshots and HTTP requests to `target/native-replay`. A visual
difference also writes the baseline, actual frame, and highlighted pixels in
`differences/`. The pull-request suite covers desktop and phone. To include
the nightly dark theme with large text, run
`just NATIVE_REPLAY_FLAGS=--matrix test-native-replay`. Review the captures
before updating the reference images with
`python scripts/compare_native_visuals.py target/native-replay --matrix --approve`.

Run `npm run test:dev -- tests/dev/measurement_data.test.js` to check the web
loader against public Cambridge and KEF measurements on dev.spinorama.org.
Set `SPINORAMA_TEST_URL` to test another deployment.

## Capture native screens

Run these commands on macOS from the repository root.

```sh
cargo build --release -p spinorama-native-ui --features capture-bench --bin spinorama
target/release/spinorama --visual-manifest --json
target/release/spinorama --capture-visuals build/native/visuals
```

The manifest's `native_captures` entries give the PNG names, logical viewport
sizes, device scale, theme, and plot text size. The renderer uses local fixtures
and runs without credentials. Add `--filter contour-landscape` to the capture
command to render only the landscape contour cases.

Use `--filter compare-difference` to capture the Difference chart and its
Values panel. Use `--filter compare-partial-pair` for a saved comparison image
with one missing side, or `--filter headphone-picker` for the open graph
picker. Each includes desktop, portrait, and landscape views in both themes
and both plot text sizes.

The speaker and contour plots use the KEF R3 measurements in
[`tests/fixtures`](tests/fixtures). Compare uses the reference trace and a
synthetic EQ variant. Statistics and headphones use synthetic data. The saved
picture case regenerates a chart image from the speaker fixture.

## Benchmark the native UI on macOS

Build the release binary with `capture-bench` as above. Use the same copy of the
published `metadata.json` for Browse and Statistics across runs.

```sh
/usr/bin/time -l target/release/spinorama --benchmark-ui browse build/native/bench/browse 1 /path/to/metadata.json
/usr/bin/time -l target/release/spinorama --benchmark-ui compare build/native/bench/compare 40
/usr/bin/time -l target/release/spinorama --benchmark-ui contour build/native/bench/contour 40
/usr/bin/time -l target/release/spinorama --benchmark-ui statistics build/native/bench/statistics 40 /path/to/metadata.json
```

Browse measures startup with a fresh app that reads a saved speaker catalog.
Its timing starts at headless context creation and ends after the first frame
with catalog results is rendered and read back. The interaction count only
applies to the plot workloads.

Compare and Contour move the cursor on the KEF R3 plots. Statistics toggles
the trend line on a custom price and score chart with Pareto points. Each
interaction must change both the chart state and its rendered pixels.

Each run writes `report.json` with the input, CPU scene drawing, and Metal
rendering and readback times, along with PNGs of the first and final frames.
Browse saves only the first frame. Use the maximum resident set size from
`/usr/bin/time -l` for peak process memory. Repeat the commands in fresh
processes to compare runs. The headless viewport is 390 × 844 logical pixels
at 2× scale. Measure frame presentation on the reference phones when setting
mobile release budgets.

### Measure the first speaker plot

Use the KEF R3 ASR measurement to compare the live request with a bundled test fixture.

```sh
target/release/spinorama --benchmark-ui speaker build/native/bench/fixture "KEF R3" asr --offline
target/release/spinorama --benchmark-ui speaker build/native/bench/http "KEF R3" asr
```

Read `plot_request_to_readback_ms` and `first.evidence.source` in each
`report.json`. The timing covers the app's data request, parsing, and first
CEA2034 frame through Metal readback. The speaker benchmark saves the first PNG.
Group HTTP runs by network conditions and record any request failures.

### Measure Android plot frames

On an ADB-connected Android phone, open an interactive full-screen speaker
frequency plot and select **Inspect**. Leave the chart visible. Run the
same plot, orientation, refresh mode, and app build for each capture.

```sh
python3 -m scripts.measure_android_plot_frames --serial DEVICE_SERIAL > android-plot-frames.json
```

The script drags the cursor in alternating directions for five trials. It
checks that the cursor moved each time and measures intervals between new
presentations on the native chart layer. The JSON records each trial's
frequencies, refresh period, presentation timestamps, and interval counts
within the 16.7 ms budget. A failed trial makes the command exit nonzero.
The capture starts after the plot is ready. Record startup and data-request
latency separately. [Android presentation timestamps](https://android.googlesource.com/platform/frameworks/native/+/c364f9df46853a58f61df0f0dd6d7c03b3b47fab/services/surfaceflinger/FrameTracker.h)

If the device lists more than one presenting layer, use `--layer` to select
the native plot buffer by its exact SurfaceFlinger name. Use `--drag-ms` to
shorten the gesture if the frame history loses the start of the trial.
Use physical-phone captures when setting release budgets.

### Measure Android cold startup

Set `SERIAL` to the reference phone's ADB serial and `PACKAGE` to the app's
installed application ID. Open Browse once so the
app can save the catalog. Then measure a cold launcher start and a cold
start into an interactive speaker plot.

```sh
ACTIVITY="$PACKAGE/dev.gpui.mobile.GpuiActivity"
adb -s "$SERIAL" shell am start -S -W -n "$ACTIVITY" \
  -a android.intent.action.MAIN -c android.intent.category.LAUNCHER
adb -s "$SERIAL" shell am start -S -W -n "$ACTIVITY" \
  -a android.intent.action.VIEW \
  -d 'spinorama://open/speakers/KEF%20R3/ASR/asr/CEA2034.html' \
  --es spinorama.startup cea2034
```

Run each command separately and wait for the matching log entries before
starting the next trial. Keep runs marked `LaunchState: COLD`. `Displayed`
measures Android's initial display. `Fully drawn` measures launch to the
populated catalog or interactive chart. `SpinoramaStartup` identifies the
content as `browse-current`, `browse-cached`, or `cea2034-live`. A chart loading screen, image fallback, or failed
measurement produces no plot completion marker.
[Android app startup timing](https://developer.android.com/topic/performance/issues/launch-time)

```sh
adb -s "$SERIAL" logcat -v time ActivityTaskManager:I SpinoramaStartup:I '*:S'
```

Use the same speaker and version across trials. Group runs by network conditions.

### Measure iOS startup

Profile the app on the reference iPhone with Instruments. Use the App Launch
template and add Points of Interest. Set one of these launch argument sets
for each run. The plot command takes the same measurement link as Android.

```text
--measure-startup-browse
--measure-startup-plot spinorama://open/speakers/KEF%20R3/ASR/asr/CEA2034.html
```

Measure from the process launch on the timeline to the **Startup content
ready** event in the `org.spinorama.apps` subsystem. The event uses the same
content labels as Android. The arguments open the selected screen directly
for the trial. Record device and cache state for each launch.
[Apple app launch profiling](https://developer.apple.com/documentation/xcode/reducing-your-app-s-launch-time)
