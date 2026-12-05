# Repository checkout

This repository contains code, metadata, and EQ files. Product pictures live in
`spinorama-pictures`; do not add them under `datas/pictures`. Raw measurements
and real-data fixtures are in the private `spinorama-org/spinorama-measurements` submodule
at `datas/measurements`. Access to that repository is required for data-dependent
builds, tests and tools. Cloning this public code repository alone grants no data access.

```sh
git clone https://github.com/spinorama-org/spinorama.git
cd spinorama
git submodule update --init --recursive
```

Website product pictures come from `web/` in a separate sibling checkout.
From the `spinorama` directory, run:

```sh
git clone https://github.com/spinorama-org/spinorama-pictures.git ../spinorama-pictures
```

`just build`, `just build-dev`, `just build-dev-full`, and `just build-dev-site`
copy these prepared images to `dist/pictures` without converting them. Run
`just pictures` to update only pictures and manual images. If the sibling
`web/` directory is missing, the script warns with clone instructions and
continues without updating product pictures.

For an existing checkout, use `git pull --recurse-submodules` followed by
`git submodule update --init --recursive`. The submodule is pinned to a commit;
update and commit that pointer deliberately when publishing data changes.

Headphone data, `tests/datas`, extraction fixtures, `experimental` notebooks and
`output.json` use relative links into the private submodule. They become available
after authorized submodule initialization. `.env`, caches, generated site builds,
and local secrets are not included in either repository.

---

# Spinorama : a library to display speaker frequency response and similar graphs

[![GPLv3 license](https://img.shields.io/badge/License-GPLv3-blue.svg)](http://perso.crans.org/besson/LICENSE.html)
[![Maintenance](https://img.shields.io/badge/Maintained%3F-yes-green.svg)](https://github.com/spinorama-org/spinorama/graphs/commit-activity)
[![Website www.spinorama.org](https://img.shields.io/website-up-down-green-red/http/shields.io.svg)](https://www.spinorama.org/)
[![pre-commit](https://img.shields.io/badge/pre--commit-enabled-brightgreen?logo=pre-commit&logoColor=white)](https://github.com/pre-commit/pre-commit)
[![Spinorama Python](https://github.com/spinorama-org/spinorama/actions/workflows/pythonapp.yml/badge.svg?branch=develop)](https://github.com/spinorama-org/spinorama/actions/workflows/pythonapp.yml)
[![Spinorama Javascript](https://github.com/spinorama-org/spinorama/actions/workflows/webapp.yml/badge.svg?branch=develop)](https://github.com/spinorama-org/spinorama/actions/workflows/webapp.yml)

This library provides an easy way to view, compare or analyse speakers data. This can help you take informed decision when buying a speaker instead of relying on commercial information or internet buzz. There are enough measurements now that you can do statistical analysis if you wanted too.

## Jump to [spinorama.org](https://spinorama.org) of all (1000+) speakers measurements.

## Jump to the [documentation](https://spinorama.org/docs) to learn more about what it can do and how to use it.

## Development setup

### Install system tools on Linux or macOS

- Install Git, `curl`, and a C compiler and linker. On macOS, run
  `xcode-select --install` to install the Command Line Tools. On Ubuntu,
  run `sudo apt install git curl build-essential`.
- Install Python 3.12 with `venv` support. On macOS with Homebrew, run
  `brew install python@3.12`. On Ubuntu 24.04, run
  `sudo apt install python3.12 python3.12-venv`. See [Python downloads](https://www.python.org/downloads/).
- Install Node.js 26 LTS with its bundled npm. Check with `node --version`
  and `npm --version`. See [Node.js downloads](https://nodejs.org/en/download/).
- Install `just` and confirm it is on your `PATH` with `just --version`.
  The recipes have been tested with 1.59. On macOS with Homebrew, run
  `brew install just`. See [just installation options](https://just.systems/man/en/packages.html).

The project setup uses an existing rustup-managed toolchain or installs stable
Rust through [rustup](https://rustup.rs/). To install `just` with Cargo, run
the rustup installer first, open a new terminal, and run `cargo install just --locked`.

### Install project dependencies on Linux or macOS

From the repository root, run:

```bash
just install
eval "$(just env)"
just --list
```

`just install` creates or reuses `.venv` and installs the Python packages in
`requirements.txt`. It installs the JavaScript packages into `node_modules`
with `npm ci`, using `package-lock.json`. Rustup uses `~/.cargo` and
`~/.rustup` by default and respects existing `CARGO_HOME` and `RUSTUP_HOME` settings.
Run `eval "$(just env)"` in each new Bash or Zsh session to activate the environment.
For a website refresh without deployment, run `just update-website dev --skip-deploy`.
For headphone data only, run `just update-headphones dev --skip-deploy`.
Both recipes list their options with `--help`.

Run `just ios-sim` to launch the native app on a booted iPhone simulator.
The native app guide covers signed TestFlight exports and Microsoft Store packaging.
[Native release instructions](crates/spinorama-native-ui/README.md#prepare-an-ios-build-for-testflight)

To select a Python executable when creating the environment, run
`SPINORAMA_PYTHON=/path/to/python3.12 just install`. If an existing `.venv`
uses another Python version, move it aside before rerunning the installer.
To reinstall just the JavaScript dependencies, run `just install-js`.

For a full build setup, run `just setup` in place of `just install`. It also
prepares website assets and builds the Rust workspace in release mode. For
data-dependent builds, initialize the private submodules as described in
[Repository checkout](#repository-checkout).

### Install test and lint tools

- Run `just install-dev` for pytest, Ruff, rustfmt, and Clippy.
- Run `just python-reference` before `just test-python` to build the Python
  reference extensions.
- Run `just test-js` for the frontend unit tests. For browser smoke tests,
  run `npx playwright install chromium` before `just test-dev`.
- For Selenium tests, activate the Python environment and run
  `python -m pip install -e '.[browser]'`.

Run Cargo commands for the entire Rust workspace from the repository root.

```sh
just workspace-build
just workspace-check
just workspace-fmt
just workspace-clippy
just workspace-test
```

### Set up on Windows with PowerShell

Install Python 3.12 with `python` on your `PATH`, Node.js 26 LTS with npm,
Git, and Visual Studio Build Tools with the Desktop development with C++
workload. From the repository root, run the PowerShell setup script:

```powershell
.\scripts\setup.ps1
```

The script installs Python packages in `.venv`, installs Rust through
user-local rustup, and runs `npm ci`. Pass `-InstallOnly` to skip asset
generation and native compilation. In each new PowerShell session, run these
commands from the repository root to activate the Python environment:

```powershell
.\.venv\Scripts\Activate.ps1
$env:PYTHONPATH = "$PWD;$PWD\src;$PWD\src\website;$PWD\scripts"
$env:PYTHONUTF8 = "1"
```

## Private-data CI

Python CI is opt-in on trusted pushes only. Set repository variable
`ENABLE_PRIVATE_DATA_CI=true` and secret `MEASUREMENTS_READ_TOKEN` to a fine-grained
read-only token permitted to read all three repositories. Never expose that token or
private measurements to public pull-request jobs. JavaScript CI runs without the
private submodule.

## Private GraphExtract tools

GraphExtract lives at https://github.com/spinorama-org/graphextract and is mounted
as the private `src/graphextract` submodule. Recursive submodule initialization
requires access to both private repositories. Extraction helpers and legacy
modules are relative links into that submodule; they are not part of the public
Spinorama Python distribution.

### Test graph display options locally

Generate the site and speaker graphs first (`just build-dev-full` and `just graphs`). Run `just graph-dev` and open a graph at `http://localhost:8888`. This serves the current graph preference scripts and routes graph rendering to a locally built API using `dist-private/speakers` and `dist-private/headphones`. Changes to those scripts take effect on reload; restart the server after changing Rust code. The local server allows 1,000 new graph renders per minute by default; set `GRAPH_DEV_RENDER_LIMIT` to change that limit.

For a smaller refresh, run `just images-dev` after building the site. It recomputes the graph data and PNG/WebP images for the 20 speakers on the default home page, using the built site's metadata and the same date ordering as the page. All available measurements for those speakers are included. Set `DEV_GRAPH_COUNT` to change the number, or `JOBS` to change the number of generator workers. The command updates local files; deploy the site separately if needed.

In another terminal, run `just test-graph-dev` to check that the real rendered image changes when switching colors and themes. The default test uses Moondrop MM3A; set `SPINORAMA_GRAPH_PATH` to another generated standalone graph page if needed. `DEV_PORT` selects a different port for both commands.

To export pictures for one speaker without a browser, run:

```sh
just SPEAKER="Moondrop MM3A" graph-variants
```

Open `output/graph-variants/Moondrop MM3A/` to inspect the light and dark WebP files. The command includes available measurement and EQ versions for graphs supported by the on-demand renderer, including radar graphs, globes, 2D and 3D contours, EQ response graphs, histograms, and the combined EQ summary. Set `VERSION=asr` or `GRAPH="On Axis"` to narrow the output. Contours and globes use a colorscale in both palette variants.
