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

`make build`, `make build-dev`, `make build-dev-full`, and `make build-dev-site`
copy these prepared images to `dist/pictures` without converting them. Run
`make pictures` to update only pictures and manual images. If the sibling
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

### Prerequisites

| Tool | Version | Notes |
|------|---------|-------|
| Python | 3.12 | |
| Node.js / npm | LTS | |
| git | any | |
| C compiler / linker | platform default | Native Rust builds; MSVC Build Tools on Windows |

### Linux / macOS

```bash
make install
source env.sh
```

`make install` installs Python packages in `.venv`, Rust through rustup in the
user's `~/.cargo` and `~/.rustup` directories, and JavaScript dependencies from
the lockfile. It does not run a system package manager or change shell profiles.
Existing `CARGO_HOME` and `RUSTUP_HOME` settings are respected. Install Python
3.12, Node.js/npm, Git, and a C compiler/linker beforehand. Use
`SPINORAMA_PYTHON=/path/to/python3.12 make install` to select Python explicitly.

`make setup` (or `./scripts/setup.sh`) also prepares website assets and builds
the native generators and API. Installation does not run lint checks.
`source env.sh` activates the environment without downloading packages.

`requirements.txt` contains the Python runtime and metadata editor dependencies.
Use `make install-dev` for pytest, Ruff, rustfmt, and Clippy. Install optional
Python reference extensions with `make python-reference`. Selenium browser tests
need `python -m pip install -e '.[browser]'` in the activated environment.
Notebook and language-server tools are not installed by default. The full
Python reference test suite requires `make python-reference` before
`make test-python`; the native Rust tests do not require these extensions.

### Windows (PowerShell)

Install [Python 3.12](https://www.python.org/downloads/),
[Node.js](https://nodejs.org/), [git](https://git-scm.com/), and MSVC Build Tools, then
run:

```powershell
.\scripts\setup.ps1
```

The PowerShell script uses `.venv` and user-local rustup too. Pass `-InstallOnly`
to skip asset generation and native compilation. It enables `PYTHONUTF8=1` in
the current session so that Python reads files as UTF-8.

If you prefer to set it yourself:

```powershell
# Current session only
$env:PYTHONUTF8 = "1"

# Persistent (user-level)
[System.Environment]::SetEnvironmentVariable("PYTHONUTF8", "1", "User")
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

Generate the site and speaker graphs first (`make build-dev-full` and `make graphs`). Run `make graph-dev` and open a graph at `http://localhost:8888`. This serves the current graph preference scripts and routes graph rendering to a locally built API using `dist-private/speakers` and `dist-private/headphones`. Changes to those scripts take effect on reload; restart the server after changing Rust code. The local server allows 1,000 new graph renders per minute by default; set `GRAPH_DEV_RENDER_LIMIT` to change that limit.

For a smaller refresh, run `make images-dev` after building the site. It recomputes the graph data and PNG/WebP images for the 20 speakers on the default home page, using the built site's metadata and the same date ordering as the page. All available measurements for those speakers are included. Set `DEV_GRAPH_COUNT` to change the number, or `JOBS` to change the number of generator workers. The command updates local files; deploy the site separately if needed.

In another terminal, run `make test-graph-dev` to check that the real rendered image changes when switching colors and themes. The default test uses Moondrop MM3A; set `SPINORAMA_GRAPH_PATH` to another generated standalone graph page if needed. `DEV_PORT` selects a different port for both commands.

To export pictures for one speaker without a browser, run:

```sh
make graph-variants SPEAKER="Moondrop MM3A"
```

Open `output/graph-variants/Moondrop MM3A/` to inspect the light and dark WebP files. The command includes available measurement and EQ versions for graphs supported by the on-demand renderer, including radar graphs, globes, 2D and 3D contours, EQ response graphs, histograms, and the combined EQ summary. Set `VERSION=asr` or `GRAPH="On Axis"` to narrow the output. Contours and globes use a colorscale in both palette variants.
