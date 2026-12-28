"""Fixture audit checks with miniature synthetic utterances."""
import unittest
from check_labels import audit, flag_int


class AuditTests(unittest.TestCase):
    def test_conflict_marks_both_sides(self):
        rows = [dict(id=str(n), features=dict(summary=text, description=""))
                for n, text in enumerate(["Sync device", "SYNC device!"])]
        targets = {"0": dict(route="C05"), "1": dict(route="C04")}
        self.assertEqual(audit(rows, targets, "INT"), {"0": "conflicting_labels", "1": "conflicting_labels"})

    def test_intent_boundaries(self):
        self.assertIsNone(flag_int("C05", "sync my phone"))
        self.assertEqual(flag_int("C05", "disconnect my phone"), "reverse_action")
        self.assertEqual(flag_int("C12", "reserve a meeting room"), "room_booking_or_meeting")
        self.assertEqual(flag_int("C03", "why is my bank account frozen"), "account_status_or_action")
        self.assertIsNone(flag_int("C01", "why is my bank account frozen"))
        self.assertIsNotNone(flag_int("C01", "change calendar event"))

    def test_approval_and_new_request_differ(self):
        self.assertIsNone(flag_int("C09", "is my vacation approved"))
        self.assertIsNotNone(flag_int("C08", "is my vacation approved"))
        self.assertIsNone(flag_int("C08", "request vacation leave"))
