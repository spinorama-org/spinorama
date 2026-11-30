from unittest.mock import Mock

import pytest

from scripts.measure_android_plot_frames import (
    Android,
    FrameHistory,
    candidate_layers,
    frame_history,
    fresh_intervals,
    trial,
)


def test_frame_history_uses_completed_present_fences():
    history = frame_history(
        "16666666\n300 550 500\n0 0 0\n400 9223372036854775807 410\n120 190 180\n121 190 181\n"
    )
    assert history == FrameHistory(refresh_ns=16_666_666, presented_ns=(190, 550))


@pytest.mark.parametrize("output", ["", "0\n", "16666666\nPermission denied\n"])
def test_bad_frame_history_fails(output):
    with pytest.raises(ValueError, match="SurfaceFlinger returned"):
        frame_history(output)


def test_capture_ignores_the_idle_interval_before_the_first_new_frame():
    before = FrameHistory(16_666_666, (200_000_000,))
    after = FrameHistory(16_666_666, (200_000_000, 380_000_000, 400_000_000, 440_000_000))
    assert fresh_intervals(before, after) == (3, [20.0, 40.0])


@pytest.mark.parametrize(
    ("after", "error"),
    [
        (FrameHistory(16_666_666, (3, 4)), "lost its start marker"),
        (FrameHistory(16_666_666, (1, 2)), "fewer than two frames"),
        (FrameHistory(8_333_333, (1, 2, 3)), "refresh period changed"),
    ],
)
def test_incomplete_or_mixed_captures_fail(after, error):
    with pytest.raises(ValueError, match=error):
        fresh_intervals(FrameHistory(16_666_666, (1,)), after)


def test_layer_discovery_selects_activity_buffer_layers_only():
    app = "org.spinorama.app"
    activity = f"{app}/dev.gpui.mobile.GpuiActivity"
    surface = f"SurfaceView[{activity}](BLAST)#52"
    layer_dump = "\n".join(
        (
            f"RequestedLayerState{{{activity}#41 parentId=40}}",
            f"RequestedLayerState{{ActivityRecord{{{activity}#23 parentId=22}}}}",
            f"a4a16 {activity}#40",
            f"{surface}",
            "org.other.app/dev.gpui.mobile.GpuiActivity#70",
        )
    )
    assert candidate_layers(layer_dump, app) == [f"{activity}#41", surface]


def test_frames_without_cursor_movement_do_not_count_as_a_trial():
    device = Mock(spec=Android)
    device.plot.return_value = ((0, 0, 200, 100), 1000.0)
    device.settled_timeline.side_effect = [
        FrameHistory(16_666_666, (1,)),
        FrameHistory(16_666_666, (1, 2, 3)),
    ]
    with pytest.raises(ValueError, match="did not move the cursor"):
        trial(device, "plot layer", 1000, 16.7, True)
