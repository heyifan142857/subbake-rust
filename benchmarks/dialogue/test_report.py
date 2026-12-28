import unittest
from decimal import Decimal
from report import HERE, audit, cues, fee


class Scoring(unittest.TestCase):
    def test_format_and_missing_cues(self):
        a = {1: ("1", "time", "<i>Hi</i>"), 2: ("2", "time", "Hi")}
        b = {1: ("1", "changed", "你好")}
        self.assertEqual(audit(a, b)["format_failures"], [1, 2])
        self.assertEqual(audit(a, a)["format_failures"], [])

    def test_name_changes_are_within_run(self):
        a = {i: (str(i), "time", "Felix") for i in range(4)}
        b = {i: (str(i), "time", v) for i, v in enumerate(["菲利克斯", "费利克斯", "费利克斯", "他"])}
        self.assertEqual(audit(a, b)["inconsistent"], 1)
        self.assertEqual(audit(a, b)["unresolved"], [(3, "Felix")])
        self.assertEqual(audit(a, a)["inconsistent"], 0)

    def test_frozen_fixture(self):
        a = cues(HERE / "night-shift.srt")
        self.assertEqual(len(a), 108)
        self.assertEqual(sum(sum(v.values()) for v in audit(a, a)["names"].values()), 23)

    def test_cached_input_is_not_charged_twice(self):
        usage = dict(cached_input_tokens=100, input_tokens=200, output_tokens=10)
        self.assertEqual(fee(usage, True), Decimal("0.000284"))
        self.assertEqual(fee(usage, False), Decimal("0.000142"))
