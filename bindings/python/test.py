import json
import pickle
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from primelayout import ReportError, render_html, render_pdf

root, at = map(Path, sys.argv[1:])

for file in (root / "ui/site/examples").glob("*.plyt"):
    template = file.read_text(encoding="utf-8")
    data = json.loads(file.with_suffix(".json").read_text(encoding="utf-8"))
    out = at / "reports" / file.name
    out.with_suffix(".pdf").write_bytes(render_pdf(template, data))
    out.with_suffix(".html").write_bytes(render_html(template, data).encode("utf-8"))

first = (root / "examples/first.plyt").read_text(encoding="utf-8")
data = {"number": "è/€/😀", "lines": []}
assert render_pdf(first, data).startswith(b"%PDF-")
assert "è/€" in render_html(first, data)


def refused(stage, *args, **options):
    try:
        render_pdf(*args, **options)
    except ReportError as e:
        assert e.stage == stage, e.stage
        return e
    raise AssertionError(f"no error: {stage}")


error = refused("template", "#primelayout 0.2\n\n@nonsense\n")
assert error.line == 3 and str(error).startswith("line 3: "), error
assert pickle.loads(pickle.dumps(error)).line == 3
refused("params", first, data, params={"nobody": 1})
refused("fonts", first, data, fonts=[b"text"])
assert refused("check", first, data, strict=True).issues[0]["message"]

inter = (root / "ui/site/fonts/Inter-Regular.otf").read_bytes()
assert render_pdf(first, data, fonts=[inter]) == render_pdf(first, data)

with ThreadPoolExecutor(8) as pool:
    many = set(pool.map(lambda _: render_pdf(first, data), range(32)))
assert len(many) == 1
