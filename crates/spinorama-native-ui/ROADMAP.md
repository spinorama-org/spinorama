# Spinorama native app roadmap

Bring every Spinorama product page to the shared GPUI app on iOS, Android, macOS, Windows, and Linux. Start with the workflow that determines whether the app is worth opening on a phone. Find a speaker, open the right measurement, and read the graph at the frequency you care about. From there, you can add a second measurement to Compare, find similar speakers, or save the view you want to come back to.

## The current app and website

The native app starts with a speaker and version selector and a graph viewer. It already has a graph catalog, dedicated CEA2034, directivity, contour, polar, and 3D views, and generic renderers. The graph options bar scrolls horizontally on narrow screens. The main frequency plot handles mouse drag and double-click reset in the app code. The mobile hosts share that code, so proving how touch interacts with scrolling belongs in the first release slice. [App state](src/app/spinorama_app.rs#L92) · [Plot interaction](src/app/spinorama_app.rs#L2285) · [Graph catalog](src/types/graph.rs#L1) · [Graph options](README.md#graph-options-bar)

The website combines generated HTML with public catalog metadata, EQ records, and precomputed similarity results. Compare renders two eligible measurements as interactive charts and can fall back to published images. Statistics derives charts and Pareto frontiers from catalog fields. The native app uses the same catalog and the public measurement API. [Page generation](../../scripts/generate_html.py#L579) · [Metadata loading](../../src/website/download.js#L178) · [Compare](../../src/website/compare.js#L1) · [Similar](../../src/website/similar.js#L22) · [Statistics](../../src/website/statistics.js#L710)

| Code | Role in the port |
| --- | --- |
| `spinorama-native-ui`, its iOS and Android hosts, and desktop entry point | Keep one GPUI app. Add native navigation and screens, then reuse the chart renderers. Platform hosts handle lifecycle, insets, input, accessibility, and links. Keep the existing wasm entry point buildable. [Entry points](src/lib.rs#L1) |
| `spinorama-api` | Fetch eligible speaker and headphone curves anonymously. Use the measurement source and license metadata. Keep public image fallbacks for other plots. [API manual](../../manual/09_api.qmd) |
| `spinorama-generate`, `spinorama-annotations`, and `spinorama-dsp` | Keep graph, EQ, and score generation authoritative. Reuse the annotation solver and group delay DSP where applicable. Protect the batch image path when changing interactive views. The workspace contains an image renderer, and `make images` currently builds its renderer from `GPUI_TOOLKIT_DIR`. [Generator](../spinorama-generate/README.md) · [Annotations](../spinorama-annotations/README.md) · [DSP](../spinorama-dsp/src/lib.rs) · [Image build](../../Makefile#L115) |
| `src/spinorama/compute_scores_rust` | Treat the optional Python score extension as part of website generation. Native rankings and charts consume the published scores instead of recalculating them. [Workspace membership](../../Cargo.toml#L8) · [Score extension](../../src/spinorama/compute_scores_rust/Cargo.toml) |

## Page and workflow coverage

| Website entry | Native workflow and parity check | Phase |
| --- | --- | --- |
| Home and speaker search | Browse recent measurements and search by brand or model. Port the website filters, sort orders, counts, and clear-filter behavior. Check result IDs and ordering against the same catalog revision. Use cards on phones and a list or grid on larger displays. [Catalog](https://www.spinorama.org/) · [Filters](../../src/website/nav_filters.html) | 1, 3 |
| Speaker detail and standalone graph pages | Show specs, review links, measurement quality, attribution, origin and version, and scores. Provide Data & EQ, Reference, EQed, and Reference vs EQ where present. Open every published graph in the native plot screen or an attributed picture when only that picture is available. [Speaker example](https://www.spinorama.org/speakers/KEF%20R3/ASR/index_asr.html) · [Graph generation](../../scripts/generate_html.py#L353) | 1, 3 |
| Compare | Pick A and B by model, origin, and version, including EQ variants. Match the website graph selector and options. Show native overlays for compatible, authorized curves. Use the existing overlay image when available and paired views for other graphs. Save named comparisons locally so you can revisit them. [Compare](https://www.spinorama.org/compare.html) · [Overlay support](../../src/website/download.js#L105) | 2 |
| Similar | Resolve the selected speaker’s published neighbors in the same order. Keep the graph selector and preview behavior. Open the neighbor’s details, promote the pair into Compare, or share the current reference and graph. [Similar](https://www.spinorama.org/similar.html) · [Neighbor selection](../../src/website/similar.js#L22) | 2 |
| Speaker Ranking | Port the website’s default filter and sort, score variants, optional subwoofer scores, and missing scores. Pin the selected metric and model name on phones. Verify ties, filter counts, and links back to the exact measurement. [Ranking](https://www.spinorama.org/scores.html) · [Ranking logic](../../src/website/scores.js) | 3 |
| Speaker EQ | Browse published presets and alternatives, view preamp and filter tables, compare reference and EQ plots, and copy, download, or share the published EQ file. [EQ catalog](https://www.spinorama.org/eqs.html) · [EQ page](../../src/website/eqs.html) | 3 |
| Statistics and Pareto | Port Value Chart, Score Distribution, Score Components, and Custom. Within Statistics, give Pareto a direct entry that opens the price-versus-score frontier with its filters ready to edit. Port scatter, histogram, box, violin, and bar charts, with the website’s axes, scales, grouping, filters, bin controls, trend line, and frontier directions. Tap a point or select a table row to open its speaker. [Statistics](https://www.spinorama.org/statistics.html) · [Frontier calculation](../../src/website/statistics.js#L476) | 4 |
| Headphones, Headphone Ranking, Headphone EQ, and details | Port the separate catalog filters, ranking rules, detail and graph routes, and EQ downloads. Show the available reference, target EQ, and Harman views with the correct measurement and target labels. [Headphones](https://www.spinorama.org/headphones.html) · [Headphone Ranking](https://www.spinorama.org/headphone_scores.html) · [Generated EQ page](../../scripts/generate_html.py#L630) · [Detail tabs](../../src/website/headphone_tabs_header.html) | 5 |
| Customization | Port theme, units, plot colors, graphs per row, and plot options by graph family. Provide a preview, saved presets, and resets. [Customization](https://www.spinorama.org/customization.html) · [Web preferences](../../src/website/graph_preferences.js) | 1, 6 |
| Help, Code, Bugs, and external sources | Provide native Help for reading graphs, scores, EQ, measurement provenance, and app access. Link to each manual topic and the canonical Code, Bugs, and reviewer destinations. Give stale or unsupported links a native recovery screen with an option to open the website. [Help](https://www.spinorama.org/docs/index.html) · [Website navigation](../../src/website/nav_menu.html#L42) | 6 |

Use **Browse**, **Compare**, **Explore**, and **Settings** as proposed phone destinations. Put Similar, Ranking, EQ, and Statistics under Explore, and give each a direct entry from relevant detail screens. Desktop can expose all destinations in a sidebar and keep the comparison picker beside the plot. Tablets and resizable windows use the layout that fits the available width. Back restores the previous search, filters, and scroll position. Opening a shared website link restores the supported measurement, graph, or query, and the share action emits the canonical website URL where it can represent the selection.

## Make plots work at phone size

- Give the graph the full available width, with readable axes, units, and a compact legend. Use a single chart column in portrait. Offer a larger plot view with landscape support. Keep **Display**, **Reset view**, and **Inspect** easy to reach. Move less-used controls into a sheet and show only options that apply to the active graph.
- Let inline plots scroll with the page. In the full-screen plot, tap to inspect, drag to move the cursor or pan in zoom mode, and pinch to zoom around the gesture. Keep zoom, inspect, and reset available through explicit controls and keyboard actions. Prototype the gesture mapping on both platforms before committing to it. Show exact units and whether the readout is sampled or interpolated.
- Adapt tick density to width and text scale. Keep logarithmic frequency spacing, zero and reference lines, DI and phase axes, valid-band shading, and gaps in the data. Show important annotations at the point of interest and offer the complete annotation text in a list. Provide a curve list with labeled visibility controls and a tabular readout usable with VoiceOver and TalkBack.
- Use matching ranges and a linked frequency cursor for compatible comparisons. Distinguish A and B through labels and line patterns as well as color. Offer vertical paired plots on narrow screens and a side-by-side layout when space allows. For an optional delta view, require matching quantities and normalization and compute only over the shared valid frequency range.
- Keep a usable contour and polar view on phones. Defer heavy 3D geometry until its view opens, cache it by measurement and display options, and offer a 2D view when 3D is unavailable or slow on a device. Preserve the angle, frequency, units, and color scale as users switch views. Interpolation and render decimation must preserve visible peaks and gaps and respect each source’s resolution.
- Make customization reusable. Start with System, Light, and Dark, metric and imperial units, text and line size, palettes, markers, legend placement, and supported axis, smoothing, and annotation controls. Offer built-in **Default**, **Large text**, and **Technical** presets, user-named presets, and plot-family overrides. Let users pin and reorder the graphs they open most often on detail pages. Apply the most specific setting first, starting with the current view, then the plot-family override, saved preset, and default. Provide separate resets for the view, preset, and app. Verify phase wrap, remove-delay, and contour bands against the available payloads before offering those options.

## Keep data and screen state predictable

These calls show what screens request. The phone slice needs search and plot loading first.

```text
catalog.search(speaker_query) -> Page<SpeakerSummary>
measurements.plot(measurement_ref, graph_id) -> PlotAvailability
measurements.compare(left_ref, right_ref, graph_id) -> Comparison
catalog.statistics(statistics_query) -> StatisticsResult
```

Split the current `app` module into a shared shell and screens as each page arrives. The shell owns typed routes and history, and each screen owns its selection and ephemeral plot state. A `MeasurementRef` binds product kind and the existing catalog key to origin and version, including an EQ variant when applicable. Keep graph identity separate so a selection survives a graph switch. Normalize incoming website links and display names at the boundary. Keep preferences and saved views in one versioned local store and migrate existing graph preferences. Cancel obsolete requests or discard stale responses when the user changes selections.

Use one typed catalog adapter for speaker and headphone metadata, EQ records, and neighbors. Start with the same public artifacts the website uses. Validate and cache one coherent revision so detail, ranking, and statistics agree. Keep pure search, ranking, and statistics queries over that snapshot and fixture-test them against website outputs. If production artifacts cannot supply a coherent revision or required field, add the smallest generated manifest or field in the existing publishing pipeline. Extend the public API when an eligible plot is missing from its responses. [Public catalog validation](../../scripts/check_public_dist.py#L35) · [Website metadata loading](../../src/website/download.js#L178)

The app requests eligible curves from the public API. Published images cover source restrictions, unavailable curves, and saved offline views. A comparison can show interactive curves, an overlay image, or paired images. The measurement details follow the selected version and use a saved catalog when offline. [Native measurement API](src/api.rs) · [Public picture routes](../spinorama-api/src/main.rs)

Keep viewport, cursor, and touch handling in the interactive plot view. Reuse the existing plot model and renderer for the app and headless image workflows. This keeps phone-specific margins, controls, and layout out of batch image output. The alternative of serving complete page views from the backend gives the server control over calculations and revisions, at the cost of network round trips for filters and offline browsing. Local queries are a better first fit for the published catalog and immediate interaction. A versioned manifest from the service-first design is worth adding if the existing metadata and sidecars fail the revision check.

## Build and release in usable slices

| Phase | Delivery | Exit check |
| --- | --- | --- |
| 0. Baseline | Record website route and action fixtures, data access by origin and graph, existing desktop and phone-size render output, and startup and plot timings on named devices. | Account for every route above. Check anonymous requests, source restrictions, published pictures, and offline views. Confirm which comparison links and graph options the public site can restore. |
| 1. Phone-ready speaker view | Add the shared navigation, a browse and search entry point, one rich speaker detail, full-screen CEA2034 and contour views, and basic persisted preferences. | On an iPhone and Android phone, select a speaker and version, read a trace, zoom, reset, rotate, and return to the same results. Check large text, screen readers, access fallback, and desktop and headless rendering. |
| 2. Compare and Similar | Reuse the speaker picker, measurement identity, and mobile plot view. Add A/B overlay, paired views, neighbors, saved comparisons, and share links. | Reopen a saved or shared comparison, preserve both origin and version selections, and verify the supported overlay matrix. Test incompatible graphs, unavailable measurements, stale responses, and reference versus EQ. |
| 3. Speaker catalog and EQ parity | Complete filters, sort and ranking, speaker detail variants, all graph routes, and EQ discovery and export. | Match results and scores for fixed inputs. Check no-result recovery, missing data, and published EQ file, preamp, filter values, and attribution. |
| 4. Statistics and Pareto | Add fixed charts and the custom chart builder with usable phone controls and saved queries. | On the same data revision, match included IDs, histogram bins, chart axis modes, price per speaker, and frontier membership. Exercise ties, missing values, score variants, and log axes with nonpositive inputs. Verify that selecting a point opens the correct detail. |
| 5. Headphones | Add the catalog, ranking, EQ library, detail, and target and Harman plots. Reuse shared navigation and compatible plot components. | Check a multi-origin model and one with missing EQ or score. Verify exact measurement and target selection, ranking semantics, image fallback, and authorized data availability. |
| 6. Customization, help, and release | Complete presets, plot layout settings, contextual Help, offline status, and platform packaging. Refine visuals and accessibility using the same workflows across devices. | Every route and fallback in the matrix can be exercised. Settings survive restart and migrate from the current release. Run signed release candidates on iOS and Android and smoke-test installed macOS, Windows, and Linux builds. |

Speaker **Data & EQ** and headphone **Measurement details** show the
selected source and its published license link. The phone-size tests open
both links offline and check the headphone version switch.
The iOS and Android host crates type-check with these controls.

The Apple silicon 0.2.1 disk image and the app inside it passed strict
signature verification. The Developer ID app has a secure timestamp and
hardened runtime enabled. A fresh copy opened a window when launched with a
Settings link offline. The packager now checks the Developer ID signature,
submits the disk image when given a notary profile, and exposes a separate
`-notarized.dmg` only after acceptance and ticket validation. The packaging
tests preserve the previous image after a rejection or invalid ticket. A
fresh local disk image passed checksum verification and mounted. A temporary
copy of its ad hoc signed app opened a window from the offline Settings link.
Live Apple acceptance and a stapled release image remain open.
[macOS install instructions](README.md#build-per-platform)

The Ubuntu 24.04 x86-64 package installed, opened Statistics from a
`spinorama://` link under Xvfb, and uninstalled with the preferences directory
intact.

Windows MSVC builds embed Common Controls v6 for `TaskDialogIndirect`.
The cross-builds without FXC passed empty GPUI vertex shader bytecode to
Direct3D and crashed at startup. The Windows packaging target checks for
compiled vertex and pixel shaders before it creates the installer.

On a Windows 11 ARM guest, the rebuilt x86-64 installer registered the Start
menu shortcut and `spinorama://` handler. Opening a Statistics link rendered
the 846-point Pareto chart from a saved catalog. Uninstall removed the app
and its registrations and preserved the catalog. The native ARM64 build
rendered the same chart from a command-line link. Defender quarantined an
earlier unsigned ARM64 test installer. The rebuilt x86-64 installer
completed the test with Defender active. [Windows build instructions](README.md#build-per-platform)

The Spinorama speaker icon renders on the iOS 18.3 and Android API 36 home
screens, including Android's themed icon mode. The refreshed unsigned arm64
iOS 0.2.1 device archive contains build 2, the launcher assets, and the
`spinorama` URL scheme. Its Mach-O target is iOS with an iOS 15.0 minimum.
Signing needs a provisioning profile for `org.spinorama.app` with Associated
Domains.

The generated Xcode project builds the Rust library for the selected
platform. A clean simulator build and a device archive linked separate
libraries and reported the expected Mach-O platforms, both with iOS 15.0
as the minimum. The simulator build opened the Settings link. The project
also generated the `applinks:www.spinorama.org` entitlement for signing.

The iOS verifier checks a provisioning profile before archiving. It also
checks that a signed device app and its embedded profile agree on the App
ID, and that the generated website association uses that ID and covers
the supported routes. It rejected the unsigned 0.2.1 device archive.
The positive cases use test entitlements. The build Mac has no Spinorama
provisioning profile. [Mobile app link setup](README.md#publish-mobile-app-links)

The iOS Release bundle includes a required-reason privacy manifest for file
metadata in the app container and timing inside the app. Release linking
removes the unused Rust filesystem-capacity imports. The simulator build
and unsigned device archive include the same validated manifest. The Release
simulator restored Compare, Headphone Values, and offline Score Distribution
after process replacement, and a new Settings link took precedence.
[Apple’s required-reason API guidance](https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api)

Android 0.2.1 build 2 targets API 36 and passed release lint. The QA-signed
arm64 APK and app bundle passed the 16 KiB alignment checks. On both 4 KiB
and 16 KiB Android 16 emulators, the APK opened Settings offline and restored
**Light** and **Large text** after a cold restart. The accessibility tree
identifies the active theme and which plot presets match the current defaults.
The 16 KiB emulator verified the descriptions after a restart and when
switching away from and reapplying a named preset. The patched Android
backend also exposes the native selected flag. The 16 KiB emulator verified
that it moved from Light and Large text to Dark and Default, then survived
a cold restart. [GPUI Android patch](../vendor/gpui-android/VENDORED.md)

Settings shows a live example for all seven plot families. **All plots** has
a separate preview picker for the shared defaults. The phone-size test checks
that each preview fits with large text. The iPhone simulator and 16 KiB Android
emulator switched among Contour, Polar, and Statistics offline and rendered
the contour field in both smooth and 3 dB banded modes. The iPhone also changed
the palette to Viridis and hid the color scale. The native accessibility tree
includes each display toggle and its on or off state.

The Frequency charts preview shows phase alongside SPL. It responds to
**Phase**, **Wrap phase**, and **Remove estimated delay**. The iPhone
simulator and 16 KiB Android emulator changed each control and reopened
Settings after a cold restart with the same family defaults. The phase
axis uses chart height and text size to space its degree labels, including
unwrapped ranges greater than one revolution.

Named plot presets save shared defaults and plot family overrides together.
The iPhone simulator and 16 KiB Android emulator saved Large text, unwrapped
phase, and 3 dB contour bands offline, reset the active settings, and restored
the preset after a cold restart. Both applied a version 2 preset with its
original shared defaults. Native accessibility services can also reach
Help and links and Reset appearance and plots in Settings.
[Plot settings](README.md#graph-options-bar)

On Axis and Compare can switch from SPL and phase to group delay in
milliseconds. Both use the existing one-third-octave phase slope calculation.
The iPhone simulator kept its 632.5 Hz cursor after zooming and switching
views. The Values table reported 2.00 ms for the speaker fixture and 2.00
and 3.00 ms for the comparison fixtures. The 16 KiB Android emulator changed
the Frequency charts preview offline and kept the group-delay and timing
reference settings after a cold restart.
[Group-delay controls](README.md#graph-options-bar)

The standalone Group Delay plot shows the two published audibility
references, including when older measurement data lacks the reference
segments. Smoothing and markers apply to the measurement curve. The iPhone
simulator and 16 KiB Android emulator opened an older SunAudio measurement
and showed each reference once in Values. Below 500 Hz, both exposed
0.77 ms and 1.47 ms as extended references. The phone-size regression also
checks that the values inside the test band survive display changes.

With page-size compatibility mode off, the 16 KiB emulator rendered the
846-sample Pareto chart from a saved catalog. The accessibility tree exposes
its frontier points and the zoom and pan instructions in full screen.
Selecting the $20 result opened Andersson HIS 2.1. Production signing and
physical-device checks remain open. [Google Play target API requirements](https://support.google.com/googleplay/android-developer/answer/11926878?hl=en)
· [Android page sizes](https://developer.android.com/guide/practices/page-sizes)

Catalog screens show when they use saved data and keep the current results
visible during refresh. On the 16 KiB Android emulator with network access
disabled, the accessibility action retried a failed refresh from Speaker
Ranking and Pareto. Both screens kept their filters and results. The iPhone
simulator opened the same screens from saved data with network requests disabled.
[Refresh a saved catalog](README.md#refresh-a-saved-catalog)

On narrow screens, the Statistics chart picker and Filters share one row.
Results, Full screen, and Options share the next. On the 2,400-pixel Android
emulator, the Pareto plot moved 453 pixels up with the saved-catalog notice
visible. Android and iPhone simulator tests opened saved queries, switched
to Score distribution, and entered full screen through accessible controls.
[Statistics controls](README.md#inspect-speakers-in-statistics-and-pareto)

Android supplies fonts to GPUI's SVG renderer so chart titles, tick labels,
and annotations render at the display's pixel density. Screenshots from the
16 KiB emulator show the labels on Pareto, CEA2034, On Axis, SPL Horizontal,
SPL Vertical, and the directivity globe. The APK includes both font notices.

The production website can build and serve the iOS and Android association
files for `www.spinorama.org` once the release signing identifiers are set.
The app upgrades HTTP Spinorama links to HTTPS when they arrive from the
system or the clipboard. The phone-size paste test opens the exact speaker
EQ graph and copies its HTTPS link. The offline Android emulator opened a
filtered Pareto chart on cold launch and restored the requested Compare pair
and Similar reference from links sent to the running app. Package resolution
matched catalog and graph pages and left website-only documentation articles
outside the app filter. Automatic link opening still needs a signed release
and published association files. [Mobile app link setup](README.md#publish-mobile-app-links)

On Android, native accessibility actions opened the Similar speaker picker,
selected ADS L520, and opened a neighbor's details. Android Back returned
to Similar with ADS L520 and On Axis still selected.

The native link audit resolved 10 top-level pages, 68,640 speaker pages, and
1,029 headphone pages from the generated site and its matching catalogs.

```sh
cargo test -p spinorama-native-ui --lib generated_website_links_resolve_in_the_native_app -- --ignored
```

The Android preflight checks both the compiled HTTP and HTTPS intent filters
and the generated website rules. A QA-signed APK with the Statistics route
removed failed with `/statistics.html` in the diagnostic. The same route
removed from `assetlinks.json` also failed with a matching signer. The
unmodified signed APK and website association passed.

Gradle can sign the release APK and app bundle from environment values. A
build with partial signing values failed before packaging. The full QA build
used the supplied test certificate in both artifacts and passed 16 KiB
alignment checks. The association verifier matched the generated file to
the APK and rejected a stale fingerprint. The refreshed QA release passed
lint and installed on the 16 KiB Android 16 emulator. With networking off,
it opened Browse, speaker details, Pareto, Similar, both rankings, and both
EQ catalogs from saved catalog data. Full-screen Paired Compare showed the
saved KEF R3 and Revel F206 measurements, including each origin and version.
On the standalone KEF R3 plot, the Android accessibility tree includes the
saved-image status and the guidance for enabling interactive measurements.
**Light** and **Large text** survived a cold restart. A directed HTTPS
Statistics link also opened Pareto offline. A shared log-scale violin view
from a saved catalog showed the group names below the plot in portrait and
landscape with the legend hidden.

The November 25 release rebuild passed Android release lint. The arm64 APK
and app bundle carried the same disposable QA certificate and current native
library. APK and ELF alignment passed the 16 KiB checks. The association
generated from that certificate matched the APK, and the verifier rejected a
stale fingerprint. With page-size compatibility disabled on a clean 16 KiB
emulator, the APK kept Dark and Large text after restart, opened the $20 Pareto
speaker, and returned from a restored speaker to its filtered histogram bin.

The refreshed macOS disk image and app passed Developer ID signature checks.
The app had a secure timestamp and hardened runtime and launched from an
offline Settings link. The refreshed unsigned iOS archive passed the arm64,
iOS 15.0 minimum, app icon, URL scheme, and privacy manifest checks. Xcode
listed the iPhone 17e as a simulator. Physical installation requires an
available iPhone and a Spinorama provisioning profile with Associated Domains.
[Build and sign the apps](README.md#build-per-platform)

Clean installs on the Android and iPhone simulators fetched all four public
catalog feeds. The saved files matched the production responses byte for
byte, including 1,143 speakers and 147 headphones. Production served the
individual feeds during this check. Android opened Compare, Similar, Pareto,
both rankings, and both EQ libraries with those downloads. After a cold
restart offline, Android reopened Pareto and the iPhone reopened Browse.

The phone-size headphone regression test checks pinch, pan, keyboard
inspection, rotation, and reset. The accessibility tree exposes both sample
and interpolated readings with units. Display controls preserve the zoom and
save defaults for headphones independently of speakers. The headphone plot,
Display panel, and Values view are part of the native visual matrix for
portrait, landscape, large text, and both themes.
[Headphone plot controls](README.md#inspect-a-headphone-plot)

Headphone pins keep the plot type and Reference, Target EQ, or Harman view.
On the iPhone simulator, the Edifier W830NB pins retained their new order
after restart. The Harman shortcut reopened the saved Target Deviation image
offline and copied its exact URL. The phone-size regression test also hides
the Harman shortcut on a measurement that has only a reference plot.
[Pin a graph](README.md#graph-options-bar)

The headphone graph picker lists the available plots for the selected
measurement, with pinned plots first. The iPhone simulator switched from
Reference to the Edifier W830NB Harman Target Deviation plot in full screen
without scrolling and returned to the selected plot in Details. Android API 36
kept that plot through rotation and switched back to Reference in landscape.
Both runs used the same saved images offline.
[Headphone graph picker](README.md#inspect-a-headphone-plot)

The headphone graph picker marks **Saved image** for the active measurement
version. The phone-size test switches between two versions with different
cached plots. On the iPhone simulator and 16 KiB Android emulator, the Edifier
W830NB Harman Target Deviation opened and zoomed offline. A truncated Reference
image had no saved marker and opened the unavailable state.

Compare opens overlays and paired measurements full screen with a shared
cursor and zoom. The phone-size test stacks the charts in portrait, places
them side by side at 680 × 360, and checks that the Values panel fits after
rotation. The native visual matrix includes both layouts in both themes and
with large plot text. On Android API 36, two saved contour images opened
offline and rotated side by side. The Android host uses the visible system-bar
and cutout insets on Android 15 and later. Both saved images clear the cutout
and navigation controls in gesture and three-button mode. Compare stays full
screen through rotation, normal resume, and activity recreation when changing
the navigation mode. The phone-size test restores the paired layout, zoom,
cursor, and Values panel in a new window. Compare exposes both measurement
names, origins, and versions in the accessibility tree for the compact and
full-screen overlays. Paired images identify each measurement above its plot.
[Full-screen comparison](README.md#inspect-a-full-screen-comparison)

Similar links restore the reference speaker and graph on both surfaces.
The phone-size regression test returns from Compare to the same expanded
preview and scroll position, including after reopening a Compare link.
The website test exercises Back through both selectors. [Sharing a Similar
view](README.md#share-a-similar-view)

Changing the comparison graph or hiding a Similar preview cancels both
pending measurement requests. The iPhone simulator changed the graph in
Compare, and the 16 KiB Android emulator opened a link that changed the
graph in the running app. Both tests hid a Similar preview during loading.
In each case, the test server saw both On Axis connections close before
it sent a response. Both screens then displayed CEA2034.

Android restores the reference, graph, and open neighbor when you return
to the task after background process death. The API 36 emulator reopened
the ninth neighbor offline and sent the restored pair to Compare. A
phone-size test also restores the preview after its order changes in a
catalog refresh.

Compare and Similar use the public render service for styled overlays and
individual plot images. The local API returned dark images through both
routes and reported the missing Adam A7V contour. The iPhone simulator
displayed the saved dark KEF R3 contour, exposed the missing side in the
accessibility tree, and sent the pair from Similar to Compare offline.

Similar previews open saved overlays and available side images in the
full-screen image viewer. The iPhone simulator and Android API 36 emulator
zoomed both image types offline, restored the original image with **Fit**,
and returned to the expanded preview. Both also opened the contour pair in
Compare. The iPhone accessibility tree exposed the zoom percentage before
zoom, after zoom, and after **Fit**. [Enlarge a published plot](README.md#enlarge-a-published-plot)

The iPhone simulator and Android API 36 emulator exposed the measurement
origins and versions in full-screen Compare, the neighbor distance and
axis relationship in Similar, the saved-image count in the Gallery, and
the Help instructions. The checks used cached plots with networking disabled.

Public Compare images now offer **Overlay** and **Paired** for supported
graphs. The iPhone simulator switched between all three saved On Axis
images for KEF R3 and Adam A7V while offline and full screen. The
phone-size regression test checks the portrait and landscape layouts,
recovery when only an overlay is saved, and restoration of Paired from
Android activity state.

The public paired endpoint returns two watermarked WebPs from one render
request for compatible frequency plots. A loopback API run aligned the grid
in both images even though the input bundles had different frequency, SPL,
and DI ranges. The 16 KiB Android emulator opened that archive from cache
offline and kept both plots in full screen through rotation. Compare labels
the plots **Shared axes** or **Independent axes** according to the source.

Full-screen speaker, headphone, and Compare images open a viewer with zoom,
pan, and fit controls. An Android 16 emulator opened all three from saved
images. A two-finger pinch enlarged panel B in Compare. A swipe moved the
image, and rotation preserved the zoom and measurement label. **Done**
returned to the same pair. [Enlarge a published plot](README.md#enlarge-a-published-plot)

Compare links now carry the layout alongside the two measurement versions and
the graph. Mobile Chromium loaded both published plots from a Paired link and
restored Paired with Back after switching to Overlay. The iPhone simulator
opened the same selection from the app link offline, copied the website link
from the accessibility controls, and opened a link without a layout in Overlay.
[Sharing a comparison](README.md#inspect-a-full-screen-comparison)

On iOS and Android, **Share link** opens the system share controls. Compact
Compare offers **Share** beside **Edit comparison**. The iPhone simulator
copied the complete Paired Compare link and a custom Statistics histogram with
its brand filter and bin count. The iPad simulator copied the comparison from
its share popover. The 16 KiB Android emulator displayed both links in the
Sharesheet and returned to the same screens when it was dismissed.
[Sharing a comparison](README.md#inspect-a-full-screen-comparison)

Full-screen Compare can plot the difference in dB between matching SPL
curves. The numeric test covers different frequency grids, missing samples,
ambiguous trace names, and incompatible axes. The iPhone simulator drew the
KEF R3 and Genelec 8351A difference and reported −0.09 dB at 3,187.9 Hz for On
Axis. An independent calculation from both measurement fixtures matched it.

CEA2034, horizontal and vertical SPL, and interactive Compare shade the
published out-of-range bands. Difference uses the intersection of both valid
ranges and preserves missing samples within it. The phone-size test checks the
band's logarithmic width and keeps the large-text legend inside the landscape
safe area. The iPhone simulator and Android API 36 emulator exposed the bands
in their accessibility trees. KEF R3 and Genelec 8351A fixtures with cutoffs
at 640 Hz and 6,300 Hz produced a 2.19 dB On Axis difference at 2,008.0 Hz on
both platforms, matching the calculation from the two input curves.

Android API 36 replaced the background process and reopened the same task
in Difference with Values at 3,246.8 Hz. The next cursor step confirmed
that zoom survived. With the fixture server stopped, reopening the task
showed both saved public plots in Paired. The phone-size test also covers a
catalog refresh during restoration.

The phone-size Compare test changes Trend, updates the graph family's text
size, and resets the local display. Android session restoration keeps local
overrides and applies current family defaults. Older sessions and named
comparisons reopen with the display settings they saved.

Full-screen Compare has a **Saved** control. A named comparison can reopen
the zoomed chart, cursor, hidden curves, and Values panel. The iPhone
simulator and 16 KiB Android emulator both saved a Difference view at
3,130.0 Hz and reopened it after a cold launch. The next cursor step reached
3,073.2 Hz before and after the restart on both platforms.
[Save a comparison](README.md#inspect-a-full-screen-comparison)

Full-screen interactive Compare uses the same Display controls as headphone
plots. The phone-size test changes text and curve width in portrait, saves the
family defaults in landscape, and keeps the zoom range and cursor. The
iPhone simulator applied and saved Large text and Thick curves on KEF R3
and Genelec 8351A while keeping its reading at 632.5 Hz.

**Display → Paired plots** chooses Auto, Stacked, or Side by side in Compare.
The phone-size tests keep the zoom and cursor when the plots move, restore the
arrangement for a saved image pair, and apply family defaults to Similar's
paired image previews. The Android emulator used accessibility actions to
switch a stacked landscape comparison to side by side and kept the choice
after rotating back to portrait, where the plots stack.
[Inspect a full-screen comparison](README.md#inspect-a-full-screen-comparison)

Compare and interactive headphone plots have a scrollable **Display → Curves**
list with full curve names and labeled visibility controls. Turning the legend
off leaves these controls available. Layout tests cover 320-point portrait and
scrolling in landscape. They also check that Paired and Difference toggle the
correct traces and that changing visibility keeps the current zoom and cursor.
The iPhone simulator and 16 KiB Android emulator hid and restored the KEF R3 On
Axis curve in Compare with the legend off and the cursor at 632.5 Hz. The Android
Back key and gesture closed the panel and kept the full-screen chart open.

The same controls are available on standalone CEA2034, horizontal and
vertical SPL, and supported frequency plots. Directivity lists On Axis
first, followed by the closest angles. Tests cover switching between the
desktop toolbar and phone Display, scrolling the angle list in landscape,
and toggling a generic trace while Values stays at the same frequency and
zoom. The iPhone simulator and 16 KiB Android emulator hid and restored the
KEF R3 On Axis reading in CEA2034 Values at 632.5 Hz. The iPhone simulator
also toggled the horizontal −10° curve. The Android emulator toggled the
vertical −10° curve, scrolled to later angles, and kept the full-screen plot
open when Back dismissed the panel. [Speaker curve controls](README.md#graph-options-bar)

Curves and Values expose native accessibility scroll actions. The 16 KiB
Android emulator used the platform accessibility service API to scroll both
lists forward and back. It verified scroll events, clipped row bounds, and
the available direction at the first row. The iPhone simulator invoked both
UIKit adjustable actions on the same lists and verified each scroll offset.

In compact portrait and landscape, Curves opens a dedicated screen whose
accessibility tree contains the list and its navigation controls. iPhone
simulator checks covered speaker and Compare curves. On the 16 KiB Android
emulator, native scroll actions still moved the list, and both Done and Back
returned to Values at 632.5 Hz. The desktop toolbar still opens a popover.

Speaker plots and Compare offer **Short**, **Full**, and **As published**
legend labels. The aliases match the website. On the iPhone simulator,
**Short** fit more CEA2034 curves in the Compare legend. The legend controls
and Values exposed full names, and selecting a legend entry toggled the
corresponding curve. On the 16 KiB Android emulator, the Settings preview
restored **Short** after a cold restart and switched to **Full** offline.
The Compare landscape test keeps the save action in reach while the Display
controls scroll. [Legend labels](README.md#graph-options-bar)

Chart notes use the selected plot text size on speaker frequency plots and
in Compare. Compare lists the annotations from each measurement with its A
or B label. The iPhone simulator opened annotated On Axis and Compare
fixtures and restored the Compare cursor at 632.5 Hz. The phone-size tests cover
phase units, figure notes, rotation, and suppressing annotations in Display.

Interactive frequency plots size the vertical gutters to their tick labels.
With Large text on the iPhone simulator, the same CEA2034 overlay went from
590 to 732 pixels of plot width in a 1,170-pixel capture. Both the SPL and DI
labels fit, and the cursor kept its 632.5 Hz reading. Phone-size tests check
that paired plots use equal widths and that a tap maps to the correct
frequency on the speaker plot.

The 320-point layout tests keep the full-screen speaker and headphone
controls within reach, including after the headphone cursor moves to 20 kHz.
On the iPhone simulator and a 320 dp Android viewport, the speaker chart
zoomed and Reset restored the original plotted region. The iPhone copied
the exact KEF R3 CEA2034 link. Both mobile builds kept headphone zoom and
Reset visible during inspection.

The graph picker and **Display** fit inside the full-screen speaker toolbar
at 320 and 390 points wide and in landscape. The iPhone simulator and 16 KiB
Android emulator opened Display with a tap near its bottom edge, changed
the grid, and switched from CEA2034 to On Axis. Android changed the grid
in both orientations.

The speaker Display menus expose their current values and support keyboard
and native accessibility actions. On the iPhone simulator, Smoothing and
Legend opened from their accessibility labels and saved as family defaults.
At 320 dp, Android applied and saved both settings through native
accessibility clicks. The saved preferences matched the selected values.
The keyboard test adds and removes Polar frequencies in one open menu.

Speaker **Values** keeps lower and higher frequency controls above the
scrolling table. The phone-size regression test steps within the zoomed range,
verifies the interpolated SPL, and checks that the controls and table fit in
landscape. On the iPhone simulator and Android emulator, CEA2034 and horizontal
SPL moved from 632.5 to 590.2 Hz and back. The zoomed On Axis example took a
smaller step to 611.0 Hz and reported 77.42 dB, matching the fixture interpolation.
Android kept the table open and retained the 611.0 Hz reading through rotation.
In a short landscape window, the horizontal SPL rows scrolled while both
frequency buttons stayed in place.

Full-screen Compare and Headphone Values fit above the safe area in the
320-point landscape tests. The readings scroll while the frequency controls
and the headphone's Copy link button stay in place. On the iPhone simulator,
the frequency carried through Overlay, Paired, and Difference. Headphone
Values moved the cursor and copied the exact Edifier W830NB graph link.
The 16 KiB Android emulator kept the Compare reading through rotation.
Touch scrolling moved the rows in all three Compare layouts and Headphone
Values without moving the frequency buttons.

Speaker Ranking uses the default measurement to sort by score. You can open
each published version. Offline tests on iOS 27.2 and Android API 36 read the three
KEF R3 versions, including a missing preference score, opened the Erin's Audio
Corner measurement, and returned to the filtered results. The phone-size test
also restores the ranking's scroll position. [Compare published measurements
in Speaker ranking](README.md#compare-published-measurements-in-speaker-ranking)

Speaker Ranking and Browse share the reviewer and twelve numeric filters.
Ranking links restore the search, filters, and sort. With the saved public
catalog, iOS 27.2 showed the invalid price range and returned to the same
results after correction. Android API 36 restored a reviewer, price range,
and F3 limit from a link, then cleared the filters and updated the count.

Browse and Speaker Ranking matched the website's result lists and order for
974 queries over the same 1,143-speaker snapshot. The comparison included
model prefixes, misspellings, reviewer and numeric filters, and brand and
model ordering in both directions. The iPhone simulator showed **Relevance**
for an offline search. The Android emulator restored a reversed ranking
link. [Find a speaker](README.md#find-a-speaker)

The speaker catalog records the public plot images for each reference and
EQ measurement. The native gallery uses this list even when offline. The
staged site matched 65,831 entries across 1,438 measurements to their
images and standalone pages, including normalized in-room response and
horizontal and vertical directivity. The iPhone simulator showed all five
Adam A7V plots in the gallery offline, opened the normalized in-room
response, and copied its exact URL using **Copy link**.

The speaker gallery's **Saved images** view checks the local cache for the
selected measurement. On an Android emulator with Wi-Fi and mobile data
disabled, it offered the saved CEA2034 image and skipped a damaged On Axis
entry. The viewer zoomed the saved image, and **Done** returned to the
filtered gallery. [Browse a measurement’s graphs](README.md#browse-a-measurements-graphs)

The speaker graph picker marks saved images for the selected reference or EQ
version. The iPhone simulator and 16 KiB Android emulator switched to KEF R3
Reference On Axis and EQed CEA2034 and zoomed both images offline. The
truncated reference CEA2034 and uncached EQed On Axis had no saved label.
Android ran the EQ check in landscape.

Switching graphs cancels the pending request for the previous interactive
speaker plot. The iPhone simulator reproduced a delayed 76.00 dB On Axis
response replacing a newer 96.00 dB reading. With the fix, switching to
CEA2034 closed the old HTTP request on the iPhone simulator and the 16 KiB
Android emulator. Returning to On Axis kept the 96.00 dB reading.
[Request cancellation test](tests/runtime.rs)

Speaker plots load on demand. In Chromium at 390 × 844, opening CEA2034 made
one measurement request, down from four. Horizontal and vertical SPL each
requested their own plane and opened with the other plane unavailable. The
browser's globe estimate reused the loaded horizontal plane and requested
vertical SPL once.
Polar fetched a plane the first time it was selected. A return to either
loaded plane or CEA2034 made no new request.
The browser's primary contour map uses the native contour texture and spaces
its frequency labels to fit the available width.
On the 16 KiB Android emulator, direct links to CEA2034, On Axis, and both
SPL planes opened interactive plots with one anonymous fixture request each.
CEA2034 opened its saved public image offline without a measurement request.

All four native Globe links open the matching measured map. Radius is
log-frequency, 0° points right, and unmeasured directions show **No sample**.
The normalized variants display dB relative to the on-axis response. New
Globe payloads retain levels outside the displayed color range for inspection.
The iPhone simulator opened each link with one anonymous request and read
four distinct fixture values at 1 kHz and +90°. On the 16 KiB Android emulator,
a tap read 6.12 dB relative to on-axis with a +3 dB color limit. The emulator
kept the **No sample** selection and moved the probe controls beside the map
in landscape.

**3D estimate** loads the horizontal and vertical planes on demand and uses
the probe's frequency. Dragging rotates the estimate without rebuilding its
mesh. Angle labels follow the plot text size, and **Display** can hide the
color scale. The iPhone simulator switched from the measured map to the 3D
estimate and back. Chromium verified the browser's estimate at 320 × 640,
390 × 844, and 844 × 390, including dragging and the scale toggle.

Measured plots support arrow-key probe steps and **Reset probe**. Both 3D
views have **Camera** controls for rotation, tilt, and zoom, and **Reset view**
restores the fitted camera. The phone-size test fits all six camera buttons
on one row at 320 points. The iPhone simulator verified the camera buttons.
The 16 KiB Android emulator stepped and reset the measured probe. It verified
rotation, zoom, and camera reset on both 3D views with keyboard and accessibility
actions. On both plots, a horizontal drag rotated the view, a pinch matched the
zoom button at the same scale, and **Reset view** restored the original image.
XCTest also dragged, pinched, and reset both plots on the iPhone simulator.
[Inspect a contour plot](README.md#inspect-a-contour-plot)

**3D estimate** shows the selected frequency and steps within the frequency
range shared by both measured planes. Published unmeasured bands narrow that
range. On the 16 KiB Android emulator, the estimate was unavailable at
3,162.3 Hz in a shaded band that started at 2,000 Hz. The fixture's numeric
curve reached 4,000 Hz. A step moved to the shared boundary at 2,000 Hz,
then to 1,781.8 Hz.
Returning to **Measured** kept the frequency and angle. The phone-size test
enlarges the readout with **Large** plot text and checks the case where the
two planes share no frequencies.

If a 3D draw fails, **Show 2D map** opens the contour map and **Show measured
globe** opens the measured view of the estimate. Both keep the selected probe
and display settings. **Retry 3D** recreates the renderer. The phone-size
tests trigger a render failure in each view and exercise fallback and retry.

Contour maps, readouts, and surfaces retain the measured triangle beside a
missing corner. The regression test covers each of the four corners.
Wireframe and isolines follow the surviving mesh. The iPhone simulator kept
the interpolated reading from 3D to Map. Selecting the gap and returning to
3D kept the **No sample** reading. The Android emulator retained the exact
1 kHz sample through a plot text change and rotation to landscape.

The contour map, measured globe, 3D surface, and globe estimate share the
seven palettes and 3 dB color bands. Bands apply to color after interpolation.
The Android emulator kept Magma, the bands, and the probe reading from 3D
to Map. The iPhone simulator kept Heat, the bands, and the selected
frequency from the measured globe to the 3D estimate.

The 3D contour camera fits the rendered viewport and leaves room for the
axis labels. The phone-size test checks the framing at 320 and 390 points
wide and in landscape. It also checks zoom and orientation through a resize.
On the Android emulator, the KEF R3 surface grew from 51% to 63% of the
portrait plot width. In landscape, Camera shares the view selector row so
the surface keeps more of the screen height. The iPhone simulator kept the
pinched view through rotation and restored the fitted view with **Reset view**.
**Display → Plot text** now sizes the 3D contour's axis titles and tick labels.
The camera leaves more room for Large text. GPU labels account for display
density, and short viewports reserve space for titles before placing tick labels.
The Android and iPhone simulator tests selected Large on the KEF R3 surface
and rotated to landscape with the same 1 kHz, 0° probe reading. The captures
show the frequency, angle, and SPL titles clear of the tick labels.
[Contour controls](README.md#inspect-a-contour-plot)

CEA2034 stays interactive when a curve contains missing samples. The
iPhone simulator and 16 KiB Android emulator opened Genelec 8351A Values,
showed **No sample** below the measured range, and recovered the reading
when the cursor returned. A dense fixture broke the Sound Power stroke
between 450 Hz and 1 kHz. Values showed **No sample** for Sound Power
and -10.00 dB for On Axis at the same frequency.

Headphone Browse and Ranking matched the website for 712 queries over the
same 147-entry catalog, including all five sorts in both directions and each
connectivity filter. The phone-size test opens a filtered link, changes the
measurement qualities, copies the updated link, and opens the matching
default measurement.
The iPhone simulator showed the price-range error and the recovered count.
Android exposed the result count, ranking switch, and full result row in
its accessibility tree for an offline link to the wired 1More P50.
[Headphone filters](README.md#filter-and-share-headphone-results)

The connectivity filters cover 132 wired, 14 hybrid, and one wireless entry.
Browse on the iPhone simulator and Ranking on the Android emulator restored
links for all three filters and displayed these counts from the saved catalog.
Each label describes the reviewed variant. Hybrid includes Bluetooth with
USB audio on models such as the Edifier W830NB. Wireless playback requires
a receiver in the headphones. The catalog records manufacturer sources
where they clarify the measurement review. [Headphone catalog](../../datas/headphones.toml)
· [Edifier W830NB](https://www.edifier.com/p/over-ear-on-ear-headphones/w830nb)
· [Soundpeats H3](https://soundpeats.com/products/soundpeats-h3)

Headphone detail shows notes, specifications, and review links for the
selected measurement. The phone-size test switches versions and checks the
updated details and labels. The iPhone simulator reopened the Edifier W830NB
and UGreen Max5c from a saved catalog and exposed their USB and Bluetooth
measurement notes, specifications, and source links to accessibility tools.
The generated website detail template uses the same catalog fields.
[Headphone details](README.md#filter-and-share-headphone-results)

The graph and website publishers generate separate pages and images for each
available headphone measurement. The website links between those versions and
keeps model-level EQ on the default. A two-version fixture verified the
authorized API traces, the public images, and the iPhone simulator opening
and copying the exact alternate graph link offline. All 147 existing galleries
and their 882 graph links were checked against the staged images.

The published catalog lists the graphs backed by both a public page and an
image for each measurement. A fresh build validated the manifest and all 882
entries, and a sparse fixture rejected publication when its only plot image
was removed. Native Browse opens an available alternate when the default has
no public plots. Measurement notes remain accessible, and explicit graph
links retain their selected version and graph kind. Older cached catalogs
continue to use the existing image lookup. The iPhone simulator opened the
alternate's saved Target Deviation image from Browse, copied its exact URL,
and showed the default measurement's notes offline.

Headphone links resolve model names containing literal or percent-encoded
slashes. On the 16 KiB Android emulator, a directed HTTPS link with the
literal slash opened KZ Castor (Harman Target/Silver). A second link opened
its Harman Target Deviation plot in full screen from the saved image.

Back returns from a shared plot to its originating list through the
measurement details. The phone-size tests paste a speaker link from Help
and recover the ranking search and filter. They also replace a linked
headphone plot and return to the same filtered ranking and row positions.
The Android 16 KiB emulator retained both filters and all nine visible
ranking rows in place after opening two headphone plot links offline.

Mobile session state also restores the catalog behind the active graph.
After process replacement on the iPhone simulator and Android 16 emulator,
Back from the Edifier W830NB plot returned through Details to the filtered
12-result headphone ranking. The visible rows kept their order and bounds.
On Android, Back from a KEF R3 plot link restored the JBL 305P Mark ii
measurement list and then the filtered 49-result speaker ranking at its
previous scroll position. The speaker regression test also covers a catalog
that finishes loading after the view is restored.

On Android 16, both the edge gesture and the navigation-bar Back button
closed the image viewer, the full-screen plot, and Details one step at a
time. The same nine ranked rows returned. Statistics Back returns from
Results to the full-screen chart before leaving full screen. At Browse, Back
returned to the Android launcher.

Tapping Search opens the software keyboard on iOS and Android. In
Headphone Ranking, typing `sony` on the iPhone simulator reduced 34
results to two. Typing `akg` on the 16 KiB Android 16 emulator reduced
the same list to four. Return on iOS and system Back on Android closed
the keyboard and preserved the query. Tapping Search again reopened the
keyboard with the query still in place. On Android, Back dismissed the
reopened keyboard and a subsequent Back returned to Explore.

Speaker EQ and Headphone EQ restore and share their catalog queries.
The two libraries match all 446 website result lists and orders from the
same catalog snapshots, covering 1,074 speaker models and 147 headphones
with presets. The website checks cover an alternate-only speaker preset,
live search, and switching both the headphone filter table and its download.
The iPhone simulator reopened a filtered speaker library after viewing its
preset. The Android emulator switched headphone presets, exposed the new
filter values to accessibility services, and returned to the filtered list.
[Find and share EQ presets](README.md#find-and-share-eq-presets)

The native chart tests and website Custom controls use the same Statistics
fixture. They check per-speaker prices, histogram bounds and counts with and
without a bin width, and the points, trend endpoints, and both frontiers
on logarithmic axes. Reversing the website catalog leaves the frontier
unchanged when models have the same price. The native phone-size test opens
the selected model at a shared frontier point and checks that both models
appear in the accessibility tree.

Histogram bins and box or violin groups in **Results** open the speakers
whose values produced that row. The iPhone simulator verified both
histogram edges, per-speaker prices, and membership in linear box and
logarithmic violin plots. Android API 36 kept the member search when
returning from speaker details. After activity recreation, Android opens
the chart's aggregate Results. [Inspect speakers in Statistics and Pareto](README.md#inspect-speakers-in-statistics-and-pareto)

Native log-scale violin plots now estimate density in the original metric
units, then apply the log axis. The normalized price outline matched the
website SVG on the shared fixture. The iPhone simulator showed large group
labels on both box and violin plots with the legend hidden. It also showed
a horizontal mark for a group with one value. Android API 36 kept the
labels aligned through zoom, panning, reset, and rotation to landscape.

The phone-size test copies and reopens a saved Custom chart, including its
filters and histogram settings. The website opens the shared histogram in
Custom and updates the link when the chart is rendered again.
Distribution and component links identify the individual chart. A
390 × 844 Chromium run with the shared fixture verifies that a linked
chart below the fold comes into view.

Full-screen Statistics supports pinch zoom, panning, and keyboard navigation.
The phone-size tests check point selection after zooming, arrow-key panning,
and restoration of the viewport. On Android API 36, an offline 846-point
Pareto chart kept its legend visible in portrait and landscape. A swipe
panned both axes, a tap selected the JBL 306P Mark II, and the app restored
the viewport after activity recreation. **Reset view** returned to the full
chart. [Statistics plot controls](README.md#inspect-speakers-in-statistics-and-pareto)

On an iPhone 16 simulator with iOS 27.2, XCTest pinched and panned the offline
846-point Pareto chart. The zoom and pan held through rotation. **Reset view**
restored the original plot, and tapping the $20 frontier point opened
Andersson HIS 2.1. The vertical axis title stays beside the plot and clears
the sample count in landscape on iOS 27.2 and Android API 36.

Statistics now sizes the vertical gutter to the tick labels and moves
horizontal labels inside the chart at its edges. On the iPhone simulator,
the same 846-point Pareto view with Large text grew from 248 to 283 points
wide. Zoom and Reset view kept the chart bounds, and tapping the $20 point
opened Andersson HIS 2.1. A shared Score Distribution link opened the
histogram full screen with both its 0 and 10 labels visible.

Statistics uses the shared Display panel. The phone-size tests keep the
selected speaker and viewport while changing Pareto's line width. They
also restore the histogram's local grid setting from Android activity state
and read older sessions. On the iPhone simulator, saving the Statistics and
bar charts defaults kept the selected speaker. After restart, Score
Distribution inherited the chosen text size, palette, and grid setting.

The iPhone test found the speaker name, measurement version, and plot heading
in the accessibility tree after opening the Pareto result. It also switched
the KEF R3 from ASR to Erin's Audio Corner through the Version control. On
Android API 36, system accessibility clicks changed the measurement, plot,
and speaker from the detail page. Android exposes the page and plot titles
as headings.

The iOS 27.2 simulator and Android API 36 emulator both opened a shared
Custom histogram from a saved catalog offline and accepted a second Statistics
link while running. Android kept the full-screen distribution through rotation.
The API 36 emulator restored its full-screen histogram Results through activity
recreation and when reopening the task after Android removed the background
process. A fresh Similar link opened its requested speaker after another process
restart.

Statistics now restores the selected points, open bin or group, and its search
against the current catalog. The phone-size tests refresh the catalog while
Nearby is open and return to the histogram Results when a bin becomes empty.
After process replacement, the iPhone simulator reopened a filtered price bin
and opened its matching speaker. The 16 KiB Android emulator returned to the
filtered Pareto Nearby list in the same task. Back from the speaker returned to
that list, and Back again showed the original selected point.

The return path also survives process replacement while a speaker is open.
The iPhone simulator reopened a full-screen speaker view and returned to the
same filtered price bin, with the same row at 302.3 points from the top of
the screen. The 16 KiB Android emulator reopened the speaker in the same task.
Back returned to its filtered Nearby list, then to the original Pareto point.
[Inspect speakers in Statistics and Pareto](README.md#inspect-speakers-in-statistics-and-pareto)

On iOS 18.3, accepting the system's first-link prompt opened the shared
histogram offline. A second link opened Settings in the running app. The status
bar switched colors with the Light and Dark settings and remained readable
over the full-screen dark histogram. The app now creates its window after the
UIKit scene connects. The iPhone 16 simulator kept its histogram full screen in
both landscape orientations and on return to portrait. Landscape uses the
system's side insets around the camera cutout and has no extra top gap.

iOS scene restoration uses the same chart state as Android. The app saves
the selection, viewport, cursor, and display overrides, then reloads the
data through the usual access checks. If UIKit omits its saved activity,
the app reads a one-time cache file tied to the same scene identifier.
After background process replacement on iOS 18.3.1 and 27.2, Compare
Difference reopened at 1,770.6 Hz with the
same 0.41 dB On Axis reading. The next step confirmed that the zoom survived.
Headphone Values reopened at 677.7 Hz. On both simulators, a new Settings
link took precedence over the saved chart, and Score Distribution Results
reopened offline. Similar reopened the expanded Genelec 8351A CEA2034
preview offline and consumed the cache file.
[UIKit scene restoration](https://developer.apple.com/documentation/uikit/restoring-your-app-s-state)

On an iPad Air simulator, the landscape sidebar opened Value & Pareto from a
saved catalog. Selecting a shared frontier point offered both speakers. Opening
the second speaker, going back, and resuming the app restored the same two
results. Physical-device interaction and distribution signing still need
verification.

The toolbar Help button explains the active plot, ranking, comparison, or
EQ screen. The Android emulator opened Pareto help offline and returned to
the same zoomed chart. The phone-size tests also return to histogram Results
and preserve an alternate speaker graph link after opening Help.
[Get help for the current screen](README.md#get-help-for-the-current-screen)

Android saves the active speaker or headphone measurement and chart controls
in its activity state. The restore tests reopen an alternate speaker EQ
plot after catalog load, keep an alternate headphone plot inline, and carry
a contour reading back into Polar cut. The app reloads each plot through its
normal data access path. The API 36 emulator replaced the background
process and reopened two saved plots offline, the KEF R3 CEA2034 plot and
an alternate headphone Target Deviation plot. Both stayed full screen.

Mobile sessions save the camera rotation, tilt, zoom, and display controls for
the 3D contour and globe estimate. Zoom follows the fitted view when the
reopened viewport has a different size. After process replacement, the
Android emulator reopened the same 3D contour with wireframe and its
890.9 Hz probe. The iPhone simulator reopened the globe estimate at 890.9 Hz
with the same rendered camera view and wireframe setting.

The contour test carries one reading through Map, Polar cut, and 3D. It
checks pinch zoom, frequency and angle controls, gaps in the measurement,
and the side-by-side 3D layout at 780 × 360. Metal captures of the KEF R3
fixture show the marker and color scale in portrait and landscape.

Contour **Values** opens at the current probe. The phone-size test selects
an exact frequency and angle, checks a gap, and returns to the plot with
the same probe. The iPhone simulator restored the open frequency list
after process replacement and showed normalized measured globe values
in landscape. The 16 KiB Android emulator used accessibility actions to
page to both ends of a 121-angle list. Selecting a sample and pressing
Back returned to the 3D surface at that sample.
[Contour plot inspection](README.md#inspect-a-contour-plot)

Contour, surface, and globe plots offer color scale length and thickness in
**Display**. Short scales use fewer tick labels. The Settings preview uses the
same sizing rules and stores the options in plot-family defaults and presets.

The native visual matrix covers speaker details, Compare, contour, dense
statistics, headphone plots, and public image fallbacks. A full Metal run
rendered 252 captures. The Difference plot, its Values panel, Compare with
one missing image, and the headphone graph picker each cover desktop,
portrait, and landscape in both themes and both plot text sizes. The
large-text dark Difference capture verified labels from −2 to +2 dB and
a visible zero reference line. [Capture instructions](README.md#capture-native-screens)

Use the existing measurement fixtures and API smoke tests for data parity.
On real devices, cover gesture arbitration, background and resume, link
opening, connectivity loss, and source-restricted picture fallback.
`make native-ui-check-mobile` verifies compilation. [API smoke tests](../spinorama-api/tests/api_smoke.rs) · [Build recipes](../../Makefile#L137)

The WebAssembly viewer starts from the checked-in HTML page. Chromium at
390 × 844 rendered KEF R3 CEA2034 using an anonymous API fixture and showed
the startup error when the generated JavaScript file was unavailable.
A mouse click and an emulated touch tap each opened **Chart notes**. A
cancelled mouse press and a cancelled two-finger gesture each left the plot
open. The next click or tap worked in both cases. Swiping inside the display
controls revealed Grid and Legend through GPUI's touch scrolling. Cargo uses
the locally patched GPUI browser backend for WebAssembly. The documented
release build produces a 26 MB WebAssembly module after `wasm-bindgen`.
[WebAssembly build instructions](README.md#build-the-webassembly-viewer) ·
[GPUI browser patch](../vendor/gpui_web/VENDORED.md)

Measure cold launch to usable Browse, time to first plot from a saved image and a live request, interaction latency, and peak memory for two curves, a dense contour, and the custom statistics chart. Set release budgets after the Phase 0 measurements. Initial targets for discussion are a warm cached chart visible within 500 ms and 95% of frames under 16.7 ms while inspecting a 2D chart on the chosen 60 Hz reference phones. Track live requests separately by network condition. Check that caches stay bounded through repeated chart switches and offline transitions.

The [macOS benchmark](README.md#benchmark-the-native-ui-on-macos) ran five fresh processes per workload on Mac16,11 on 2026-11-24. All 20 runs passed. Chart timings cover input dispatch, scene drawing, and Metal readback in a 390 × 844 logical viewport. Each chart had 200 measured interactions. Browse used a saved catalog with 1,143 speakers.

| Workload | Median startup to readback | 95th percentile interaction | Median peak RSS |
| --- | ---: | ---: | ---: |
| Cached Browse | 88.0 ms | | 67.0 MiB |
| Compare, two traces | 105.9 ms | 3.37 ms | 74.7 MiB |
| Contour, 154 frequencies × 37 angles | 103.8 ms | 3.38 ms | 74.0 MiB |
| Custom Statistics, 878 samples | 116.1 ms | 4.21 ms | 85.8 MiB |

Browse startup ranged from 85.4 to 103.8 ms. One Compare process reached 195.7 MiB peak RSS. The other four reached 73.0 to 84.0 MiB.

Before the switch to anonymous API access, the first-plot benchmark loaded seven Revel F206 CEA2034 curves and captured the first plot frame. Five runs with an unlocked demo pack took 49.0 ms median (48.6–50.7 ms). Five loopback HTTP runs using the source demo payloads took 49.6 ms median (48.3–54.9 ms). The public demo API took 453.6 and 463.5 ms on the first two runs and returned HTTP 429 on the third. The public lease endpoint returned HTTP 503, so the pack run used a temporary local lease server. Reference-phone frame timing and network measurements remain open.

The [Android frame timing tool](README.md#measure-android-plot-frames) captures
SurfaceFlinger presentation intervals during verified cursor drags. It
checks the cursor direction, rejects an incomplete frame history or a
refresh-period change, and records the raw timestamps. The 16 KiB emulator
completed five KEF R3 CEA2034 trials and rejected a nonexistent layer. Use
the signed release on a physical phone to establish the frame budget.

[Android cold startup timing](README.md#measure-android-cold-startup) records
full display when Browse shows results or a timing link opens an interactive
CEA2034 chart. The 16 KiB emulator confirmed separate markers for saved
Browse and a delayed live KEF R3 measurement. A fixture HTTP 404 opened the
public image fallback without a chart completion marker. An ordinary link
opened the interactive chart.

[iOS startup timing](README.md#measure-ios-startup) exposes the same readiness
check as an Instruments signpost. The iPhone simulator recorded saved Browse
and a delayed live CEA2034 chart. The failed measurement and ordinary launch
emitted no startup signpost. Physical-phone startup and memory measurements
remain open.

For the first implementation task, take the existing KEF R3 CEA2034 fixture through Browse, speaker detail, and the full-screen plot. Prove the gestures and readable axes on both mobile hosts, then use that flow to build Compare.
