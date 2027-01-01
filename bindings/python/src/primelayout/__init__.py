"""PDF and HTML reports from a template and JSON data, made in this process.

>>> pdf = render_pdf(template, {"number": "7/2026", "lines": []})
"""

from __future__ import annotations

import ctypes
import json
import struct
import sys
from functools import lru_cache
from pathlib import Path
from typing import Any, Iterable, Mapping, Optional

__all__ = ["ReportError", "render_html", "render_pdf"]


class ReportError(Exception):
    """The report cannot be made as it is.

    ``stage`` says where: ``request``, ``template``, ``params``, ``fonts``,
    ``layout``, ``draw``, ``check`` or ``internal``. ``line`` is the template's,
    when the problem is on one. ``issues`` are the problems ``strict`` found.
    """

    def __init__(
        self,
        message: str,
        stage: str = "internal",
        line: Optional[int] = None,
        issues: Iterable[Mapping[str, Any]] = (),
    ) -> None:
        super().__init__(message, stage, line, list(issues))
        self.message = message
        self.stage = stage
        self.line = line
        self.issues = list(issues)

    def __str__(self) -> str:
        return f"line {self.line}: {self.message}" if self.line else self.message


def render_pdf(
    template: str,
    data: Any = None,
    *,
    params: Optional[Mapping[str, Any]] = None,
    strict: bool = False,
    fonts: Iterable[bytes] = (),
) -> bytes:
    """The report as a PDF.

    ``template`` is the text of a ``.plyt`` file, ``data`` anything
    :func:`json.dumps` takes, ``params`` the values of the report's
    ``@param``\\ s. ``strict`` raises instead of making a report with problems a
    reader would see. ``fonts`` are font files, for the families the template
    names; one that is not there is set in Inter.
    """
    return _render("pdf", template, data, params, strict, fonts)


def render_html(
    template: str,
    data: Any = None,
    *,
    params: Optional[Mapping[str, Any]] = None,
    strict: bool = False,
    fonts: Iterable[bytes] = (),
) -> str:
    """The report as one page of HTML that holds all of its pages.

    The arguments are those of :func:`render_pdf`.
    """
    return _render("html", template, data, params, strict, fonts).decode("utf-8")


def _render(
    format: str,
    template: str,
    data: Any,
    params: Optional[Mapping[str, Any]],
    strict: bool,
    fonts: Iterable[bytes],
) -> bytes:
    request = {
        "template": template,
        "data": {} if data is None else data,
        "params": None if params is None else dict(params),
        "strict": strict,
        "format": format,
    }
    parts = [json.dumps(request, allow_nan=False).encode("utf-8"), *fonts]
    message = b"".join(x for p in parts for x in (struct.pack("<I", len(p)), p))

    # The bytes are described in crates/primelayout-engine/src/lib.rs. Other
    # threads go on while the engine works: ctypes lets go of the lock.
    engine = _engine()
    size = ctypes.c_size_t()
    answer = engine.primelayout_call(message, len(message), ctypes.byref(size))
    try:
        kind = ctypes.string_at(answer, 1)
        body = ctypes.string_at(answer + 1, size.value - 1)
    finally:
        engine.primelayout_free(answer, size)
    if kind == b"E":
        error = json.loads(body)["error"]
        raise ReportError(
            error["message"], error["stage"], error.get("line"), error.get("issues", ())
        )
    return body


@lru_cache(maxsize=None)
def _engine() -> ctypes.CDLL:
    name = {
        "win32": "primelayout_engine.dll",
        "darwin": "libprimelayout_engine.dylib",
    }.get(sys.platform, "libprimelayout_engine.so")
    engine = ctypes.CDLL(str(Path(__file__).with_name(name)))
    engine.primelayout_call.argtypes = [
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.POINTER(ctypes.c_size_t),
    ]
    engine.primelayout_call.restype = ctypes.c_void_p
    engine.primelayout_free.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    engine.primelayout_free.restype = None
    return engine
