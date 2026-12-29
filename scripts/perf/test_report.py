import csv
from pathlib import Path
import tempfile
import unittest

from report import difference, frames, quantile, rates, summarize


class ReportTests(unittest.TestCase):
    def test_delta_excludes_absent_and_structured_fields(self):
        first = dict(cpu=8, gpu=None, states={"idle": 100}, gap95=35)
        second = dict(cpu=6.5, gpu=0, states={"sleep": 100}, gap95=None, fp=115)
        self.assertEqual(difference(first, second), {"cpu": -1.5})

    def test_weighted_cpu_and_nearest_rank(self):
        rows = [{"s": t, "cpu": c} for t, c in [(1, 0), (2, 2), (5, 5)]]
        average, samples = rates(rows, "cpu")
        self.assertEqual(average, 1.25)
        self.assertEqual(samples, [2, 1])
        self.assertEqual(quantile(list(range(1, 21)), .95), 19)
        self.assertIsNone(quantile([], .99))

    def test_missing_or_reset_driver_counter(self):
        rows = [{"s": i, "gpu": c} for i, c in enumerate([None, 8, 10, 0, None, 15])]
        self.assertEqual(rates(rows, "gpu"), (2., [2.]))
        self.assertEqual(rates(rows[:2], "gpu"), (None, []))

    def test_control_has_no_app_and_no_fake_gpu(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "desktop.csv"
            path.write_text("s,pid,ws_cpu_ns,ws_gpu_ns,ws_rss,probe_ms,screen_hz,screen_awake\n"
                            "0,,0,,1048576,2,160,1\n1,,500000000,,1048576,1,60,0\n")
            row = summarize(path)
            self.assertEqual(row["ws_cpu"], 50.)
            self.assertEqual(row["ws_rss"], 1.)
            self.assertIsNone(row["ws_gpu_ms_s"])
            self.assertEqual((row["screen_min"], row["screen_max"]), (60., 160.))
            self.assertEqual(row["inactive_samples"], 1)
            self.assertNotIn("overlay_samples", row)
            self.assertNotIn("cpu", row)

    def test_display_can_be_active_but_covered(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "desktop.csv"
            path.write_text("s,pid,ws_cpu_ns,ws_gpu_ns,ws_rss,probe_ms,screen_awake,screen_overlay\n"
                            "0,,0,,,1,1,0\n1,,1,,,1,1,1\n2,,2,,,1,1,\n")
            row = summarize(path)
            self.assertEqual((row["inactive_samples"], row["overlay_samples"]), (0, 1))

    def test_start_window_skips_initialization_and_uses_kernel_high_water(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "sleep.csv"
            path.write_text(
                "s,pid,cpu_ns,footprint,rss,peak_footprint,wakeups,idle_wakeups,energy_nj,"
                "cycles,instructions,switches,gpu_ns,ws_cpu_ns,ws_gpu_ns,ws_rss,probe_ms,threads\n"
                "0,7,0,0,0,0,0,0,0,0,0,0,,,,,1,1\n"
                "1.001,7,900000000,4194304,1048576,8388608,40,4,100000000,0,0,80,,,,,2,9\n"
                "3.001,7,1000000000,2097152,3145728,8388608,42,5,160000000,0,0,100,,,,,2,7\n"
            )
            info = summarize(path, 1, 3)
            self.assertAlmostEqual(info["cpu"], 5)
            self.assertEqual((info["fp"], info["fp_peak"], info["lifetime_peak"]), (3, 4, 8))
            self.assertEqual((info["fp_change"], info["rss_change"]), (-2, 2))
            self.assertAlmostEqual(info["wake_s"], 1)
            self.assertAlmostEqual(info["mW"], 30)
            self.assertEqual((info["threads"], info["threads_peak"]), (8, 9))
            self.assertIsNone(info["minstr_s"])
            self.assertIsNone(info["ws_cpu"])

    def test_rejects_truncated_trace(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "idle.frames"
            path.write_text("s,state,hz,distance\n0.001,idle,60,")
            with self.assertRaisesRegex(ValueError, "incomplete"):
                frames(path, 0, 1)

    def test_redraw_intervals_and_step_latency(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "steps.frames"
            with path.open("w") as stream:
                writer = csv.writer(stream)
                writer.writerow("s state hz distance cat_s moved_s moves cat bed toy dot miss pointer_changed held scroll".split())
                for tick, drawn, moved in [(1.36, 1.361, 0), (1.38, 0, 1.381), (1.39, 1.392, 0)]:
                    writer.writerow([tick, "move", 60, 5, drawn, moved, int(moved > 0), int(drawn > 0), 0, 0, 0, 0, 0, 0, 0])
            row = frames(path, 1., 2.)
            self.assertEqual((row["tick_hz"], row["cat_hz"], row["moves_hz"]), (3., 2., 1.))
            self.assertAlmostEqual(row["gap50"], 31.)
            self.assertAlmostEqual(row["poll50_ms"], 10.)
            self.assertAlmostEqual(row["position50_ms"], 11.)
            self.assertAlmostEqual(row["present50_ms"], 22.)
            self.assertAlmostEqual(row["present99_ms"], 22.)
            self.assertEqual(row["dist99"], 5)


if __name__ == "__main__":
    unittest.main()
