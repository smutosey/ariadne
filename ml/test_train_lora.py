"""Small offline checks for the training boundary, without a GPU."""
import unittest
from train_lora import samples, tokenize


class Tokenizer:
    eos_token_id = 99

    def apply_chat_template(self, messages, tokenize, add_generation_prompt):
        return [1, 2, 3] + ([] if add_generation_prompt else [4, 5, 99, 6])

    def decode(self, tokens):
        return "route" if tokens == [4, 5] else "unknown"


class TrainingTests(unittest.TestCase):
    def setUp(self):
        self.row = dict(split="train", id="A", answer="route", user="issue", system="partial")
        self.data = dict(project="NS", system="catalog", allowed=["route"],
                         rows=[self.row, dict(self.row, split="test", id="B")])

    def test_labels_only_include_answer_and_eos(self):
        self.assertEqual(tokenize(Tokenizer(), ("partial", "issue", "route")),
                         ([1, 2, 3, 4, 5], [4, 5, 99]))

    def test_split_boundary(self):
        self.assertEqual(samples(self.data, "train"), [("partial", "issue", "route")])
        with self.assertRaises(ValueError):
            samples(self.data, "test")
        self.row["split"] = "validation"
        self.assertEqual(samples(self.data, "validation"), [("catalog", "issue", "route")])

    def test_reject_unknown_answers_or_full_history(self):
        for changed in [dict(answer="other"), dict(system="catalog")]:
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                samples(dict(self.data, rows=[dict(self.row, **changed)]), "train")
