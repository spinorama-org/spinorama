"""Check source staging and build failures without contacting deployment hosts."""

# ruff: noqa: S603 - subprocesses execute test-owned commands.

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import pytest


@pytest.fixture
def deployment(tmp_path):
    root = tmp_path / "checkout"
    (root / "scripts").mkdir(parents=True)
    (root / "crates").mkdir(parents=True)
    (root / "Cargo.toml").write_text("[workspace]\n")
    (root / "Cargo.lock").write_text("")
    source = Path(__file__).parents[1]
    for name in ("deploy_binaries.sh", "dev_deploy_common.sh"):
        shutil.copy2(source / "scripts" / name, root / "scripts" / name)
    commands = tmp_path / "commands"
    commands.mkdir()
    remote = tmp_path / "remote"
    remote.mkdir()
    stub = commands / "ssh"
    stub.write_text(
        f"#!{sys.executable}\n"
        """import json, os, pathlib, sys
name = pathlib.Path(sys.argv[0]).name
with open(os.environ['DEPLOY_TEST_LOG'], 'a') as stream:
    stream.write(json.dumps([name, *sys.argv[1:]]) + '\\n')
args = [a for a in sys.argv[1:] if a not in ('-oBatchMode=yes', '-oConnectTimeout=10', '-o', 'BatchMode=yes', 'ConnectTimeout=10')]
if name == 'ssh':
    joined = ' '.join(args)
    if 'mktemp -d' in joined and 'incoming' in joined:
        print('spinorama-bin/.incoming.12345678')
    elif 'flock' in joined and 'build.lock' in joined:
        sys.exit(int(os.environ.get('DEPLOY_BUILD_STATUS', '0')))
    elif 'sh -s -- .cache/spinorama/linux-deploy' in joined:
        print('.cache/spinorama/linux-deploy/run.12345678')
    elif 'getconf GNU_LIBC_VERSION' in joined:
        print('glibc 2.39')
    elif 'df -Pk' in joined:
        print('Filesystem 1024-blocks Used Available Capacity Mounted on')
        print('/dev/sda1 10000000 1000000 9000000 10% /')
elif name == 'rsync':
    dest = sys.argv[-1]
    if ':' not in dest and dest.endswith('/'):
        # Fetch artifacts from builder into local artifact_dir.
        dst = pathlib.Path(dest)
        dst.mkdir(parents=True, exist_ok=True)
        bins = [
            'generate-graph', 'generate-peq', 'generate-meta', 'generate-radar',
            'generate-eq-compare', 'generate-headphone-meta',
            'generate-headphone-graph', 'generate-peq-headphone', 'spinorama-api',
        ]
        for b in bins:
            p = dst / b
            p.write_text('#!/bin/sh\\nexit 0\\n')
            p.chmod(0o755)
        (dst / 'glibc-required').write_text('2.39\\n')
"""
    )
    stub.chmod(0o755)
    shutil.copy2(stub, commands / "rsync")
    env = dict(
        os.environ,
        PATH=f"{commands}:{os.environ['PATH']}",
        DEPLOY_TEST_LOG=str(tmp_path / "commands.jsonl"),
        DEPLOY_TEST_REMOTE=str(remote),
    )
    return root, env


def run_deploy(deployment, target, status=0):
    root, env = deployment
    result = subprocess.run(
        [shutil.which("sh"), str(root / "scripts/deploy_binaries.sh"), target],
        env=dict(env, DEPLOY_BUILD_STATUS=str(status)),
        capture_output=True,
        text=True,
        stdin=subprocess.DEVNULL,
        timeout=10,
        check=False,
    )
    calls = [json.loads(line) for line in Path(env["DEPLOY_TEST_LOG"]).read_text().splitlines()]
    return result, calls


def test_stages_the_workspace_crates_before_building(deployment):
    result, calls = run_deploy(deployment, "dev")
    assert result.returncode == 0, result.stdout + result.stderr
    assert "supervisorctl restart spinorama-api" in result.stdout
    build = next(
        i
        for i, call in enumerate(calls)
        if call[0] == "ssh" and any("build.lock" in arg for arg in call)
    )
    assert any(
        call[0] == "rsync"
        and call[-2].endswith("/crates/")
        and call[-1].endswith(":.cache/spinorama/linux-deploy/run.12345678/crates/")
        for call in calls[:build]
    )


@pytest.mark.parametrize("target", ["dev", "prod", "all"])
def test_failed_remote_build_stops_before_installing_or_checking_glibc(deployment, target):
    result, calls = run_deploy(deployment, target, status=42)
    assert result.returncode != 0
    assert "Installed on" not in result.stdout
    assert not any(
        "getconf GNU_LIBC_VERSION" in arg or ".install.lock" in arg
        for call in calls
        for arg in call
    )


@pytest.mark.parametrize("data_dir", ["/var/www/html/private", "relative/path"])
def test_dev_graph_data_refuses_public_or_relative_destinations(tmp_path, data_dir):
    script = Path(__file__).parents[1] / "scripts/update_graph_data_dev.sh"
    result = subprocess.run(
        [shutil.which("sh"), str(script)],
        env=dict(os.environ, SPINORAMA_DATA_DIR=data_dir),
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 2


def test_dev_graph_sync_copies_bundles_and_contours_but_not_other_payloads(tmp_path):
    rsync = shutil.which("rsync")
    if rsync is None:
        pytest.skip("rsync is not installed")
    source = Path(__file__).parents[1]
    root = tmp_path / "checkout"
    (root / "scripts").mkdir(parents=True)
    for name in ("update_graph_data_dev.sh", "spinorama-api-start.sh", "dev_deploy_common.sh"):
        shutil.copy2(source / "scripts" / name, root / "scripts" / name)
    graph = root / "dist-private/speakers/Example Speaker/Lab/test"
    (graph / "traces").mkdir(parents=True)
    (graph / "traces/CEA2034.json").write_text('{"traces": []}')
    (graph.parent.parent / "eq_compare.json").write_text('{"data": []}')
    (graph.parent.parent / "spider.json").write_text('{"data": []}')
    (graph / "CEA2034.json").write_text('{"data": []}')
    (graph / "SPL Horizontal Contour.json").write_text('{"data": []}')
    (graph / "SPL Horizontal Contour 3D.json").write_text('{"data": []}')
    (graph / "SPL Horizontal Radar.json").write_text('{"data": []}')
    (graph / "SPL Horizontal Globe.json").write_text('{"data": []}')
    filter_traces = graph.parent / "filters/traces"
    filter_traces.mkdir(parents=True)
    (filter_traces / "filters_eq_full.json").write_text('{"traces": []}')
    (filter_traces.parent / "filters_on_hist_fullrange.json").write_text('{"data": []}')
    (filter_traces.parent / "filters_auto_eq.json").write_text('{"data": []}')
    headphone_graph = root / "dist-private/headphones/Example Headphone/ASR/asr"
    (headphone_graph / "traces").mkdir(parents=True)
    (headphone_graph / "traces/Frequency Response.json").write_text('{"traces": []}')
    (headphone_graph / "Frequency Response.json").write_text('{"data": []}')
    assets = root / "dist/json"
    assets.mkdir(parents=True)
    (assets / "metadata.json").write_text('{"Example Speaker": {}}')
    (assets / "headphone.json").write_text("{}")
    headphone = root / "datas/headphones/Example Headphone/asr"
    headphone.mkdir(parents=True)
    (headphone / "frequency_response.csv").write_text("frequency,spl\n100,80\n")
    private = tmp_path / "private-api"
    (private / "speakers").mkdir(parents=True)
    (private / "assets").mkdir()
    run_dir = tmp_path / "run"
    run_dir.mkdir()
    commands = tmp_path / "commands"
    commands.mkdir()
    shim = commands / "rsync"
    shim.write_text(
        f"#!{sys.executable}\n"
        "import os, sys\n"
        "args = [arg.replace('web01.spin:', '').replace('/home/spin/run/spin-api/', os.environ['DEV_TEST_RUN'] + '/') for arg in sys.argv[1:]]\n"
        "os.execv(os.environ['DEV_TEST_RSYNC'], [os.environ['DEV_TEST_RSYNC'], *args])\n"
    )
    shim.chmod(0o755)
    (commands / "ssh").write_text(
        "#!/bin/sh\n"
        "case \"$*\" in\n"
        "  *'df -Pk'*) printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\\n/dev/sda1 10000000 1000000 9000000 10%% /\\n' ;;\n"
        "esac\n"
        "exit 0\n"
    )
    (commands / "ssh").chmod(0o755)
    (root / "datas").mkdir(exist_ok=True)
    (root / "datas/origins.toml").write_text("[origins]\n")
    (root / "dist-private/json").mkdir(parents=True, exist_ok=True)
    (root / "dist-private/json/metadata.json").write_text('{"Example Speaker": {"private": true}}')
    result = subprocess.run(
        [shutil.which("sh"), str(root / "scripts/update_graph_data_dev.sh")],
        env=dict(
            os.environ,
            PATH=f"{commands}:{os.environ['PATH']}",
            SPINORAMA_DATA_DIR=str(private),
            DEV_TEST_RSYNC=rsync,
            DEV_TEST_RUN=str(run_dir),
            DEV_API_HOST="web01.spin",
        ),
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert (private / "speakers/Example Speaker/Lab/test/traces/CEA2034.json").is_file()
    assert (private / "speakers/Example Speaker/eq_compare.json").is_file()
    assert (private / "speakers/Example Speaker/spider.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/test/CEA2034.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/test/SPL Horizontal Contour.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/test/SPL Horizontal Contour 3D.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/test/SPL Horizontal Radar.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/test/SPL Horizontal Globe.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/filters/traces/filters_eq_full.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/filters/filters_on_hist_fullrange.json").is_file()
    assert (private / "speakers/Example Speaker/Lab/filters/filters_auto_eq.json").is_file()
    assert (private / "headphones-graphs/Example Headphone/ASR/asr/traces/Frequency Response.json").is_file()
    assert (private / "headphones-graphs/Example Headphone/ASR/asr/Frequency Response.json").is_file()
    assert (private / "assets/metadata.json").is_file()
    assert json.loads((private / "assets/metadata.json").read_text()) == {"Example Speaker": {"private": True}}
    assert (private / "assets/headphone.json").is_file()
    assert (private / "assets/headphones/Example Headphone/asr/frequency_response.csv").is_file()
    assert (run_dir / "spinorama-api-start.sh").is_file()
