import json
import os
import unittest
from datetime import date
from decimal import Decimal
from pathlib import Path

from primelayout_client import PrimeLayoutClient, PrimeLayoutError, __version__

API = os.environ["PRIMELAYOUT_TEST_API"]
STUB = os.environ["PRIMELAYOUT_TEST_STUB"]
TEMPLATE = (Path(__file__).parents[3] / "examples/first.plyt").read_text("utf-8")
DATA = {"number": "7/2026", "lines": [{"desc": "Perché no", "qty": 2, "amount": 80}]}


def at(name, **options):
    return PrimeLayoutClient(url=f"{STUB}/{name}", **options)


def echo(*args, **more):
    return json.loads(at("echo").render_html("T", *args, **more))


class RealApi(unittest.TestCase):
    def test_pdf(self):
        pdf = PrimeLayoutClient(url=API).render_pdf(TEMPLATE, DATA)
        self.assertEqual(pdf[:5], b"%PDF-")

    def test_html_accents_and_all(self):
        html = PrimeLayoutClient(url=API + "/").render_html(TEMPLATE, DATA)
        self.assertRegex(html, "(?i)^<!doctype html>")
        self.assertIn("Perché no", html)

    def test_a_mistake_in_the_template_comes_with_its_line(self):
        broken = TEMPLATE.replace("size: 18pt", "size: huge")
        with self.assertRaises(PrimeLayoutError) as e:
            PrimeLayoutClient(url=API).render_pdf(broken, DATA)
        self.assertEqual((e.exception.status, e.exception.stage), (422, "template"))
        self.assertEqual(e.exception.line, 13)
        self.assertRegex(str(e.exception), "^line 13: .")

    def test_strict_lists_what_a_reader_would_see_broken(self):
        with self.assertRaises(PrimeLayoutError) as e:
            client = PrimeLayoutClient(url=API)
            client.render_pdf(TEMPLATE, {**DATA, "number": "漢"}, strict=True)
        self.assertEqual(e.exception.stage, "check")
        self.assertIsNone(e.exception.issues[0].page)
        self.assertIn("no glyph", e.exception.issues[0].message)


class Requests(unittest.TestCase):
    def test_everything_asked_for_is_sent(self):
        body = echo({"a": 1}, params={"year": 2026}, strict=True)["body"]
        self.assertEqual(
            body,
            {
                "template": "T",
                "data": {"a": 1},
                "params": {"year": 2026},
                "format": "html",
                "strict": True,
            },
        )
        pdf = json.loads(at("echo").render_pdf("T", {"a": 1}))
        self.assertEqual(
            pdf["body"], {"template": "T", "data": {"a": 1}, "format": "pdf"}
        )

    def test_what_databases_give(self):
        sent = echo({"total": Decimal("12.5"), "day": date(2026, 12, 31)})["body"]
        self.assertEqual(sent["data"], {"total": 12.5, "day": "2026-12-31"})

    def test_what_is_not_data_is_refused_here(self):
        with self.assertRaises(TypeError):
            echo({"a": object()})
        with self.assertRaises(ValueError):
            echo({"a": float("nan")})

    def test_it_says_who_it_is(self):
        agent = echo()["headers"]["user-agent"]
        self.assertEqual(agent, f"primelayout-client-python/{__version__}")


class Errors(unittest.TestCase):
    def failure(self, client):
        with self.assertRaises(PrimeLayoutError) as e:
            client.render_pdf("T")
        return e.exception

    def test_they_carry_what_the_service_says(self):
        e = self.failure(at("busy"))
        self.assertEqual((e.status, e.stage, str(e)), (429, "limits", "slow down"))
        self.assertEqual(e.retry_after, 7)

    def test_an_answer_that_is_not_from_the_service(self):
        e = self.failure(at("gateway"))
        self.assertEqual((e.status, e.stage), (502, "connection"))
        e = self.failure(at("website"))
        self.assertEqual((e.status, e.stage), (200, "connection"))

    def test_no_answer(self):
        e = self.failure(PrimeLayoutClient(url="http://127.0.0.1:1"))
        self.assertEqual((e.status, e.stage), (None, "connection"))
        e = self.failure(at("slow", timeout=0.2))
        self.assertEqual((e.status, e.stage), (None, "connection"))


if __name__ == "__main__":
    unittest.main()
