"""PDF and HTML reports from a template and JSON data, through the PrimeLayout API."""

from __future__ import annotations

import json
from collections.abc import Mapping
from datetime import date, time
from decimal import Decimal
from http.client import HTTPException
from typing import Any, NamedTuple
from urllib.error import HTTPError
from urllib.request import Request, urlopen

__all__ = ["Issue", "PrimeLayoutClient", "PrimeLayoutError"]
__version__ = "0.1.0"

_SERVICE = "https://api.primelayout.adeploy.it"


class Issue(NamedTuple):
    """A problem that ``strict`` found in the finished report."""

    page: int | None
    message: str


class PrimeLayoutError(Exception):
    """Why there is no report."""

    stage: str
    """What went wrong: ``template``, ``params``, ``layout``, ``limits``
    and so on, as in the API's guide, or ``connection`` when the service did not
    answer."""
    status: int | None
    """The HTTP status, if there was an answer."""
    line: int | None
    """The line of the template, when the problem is on one."""
    issues: list[Issue]
    """What ``strict`` found."""
    retry_after: int | None
    """Seconds to wait before trying again, when the service says so."""

    def __init__(
        self,
        stage: str,
        message: str,
        *,
        status: int | None = None,
        line: int | None = None,
        issues: list[Issue] | None = None,
        retry_after: int | None = None,
    ) -> None:
        super().__init__(message)
        self.stage = stage
        self.status = status
        self.line = line
        self.issues = issues or []
        self.retry_after = retry_after


class PrimeLayoutClient:
    """Makes reports through the PrimeLayout API.

    ``url`` is the address of the service, when it is one of your own;
    ``timeout`` the seconds to wait for it.
    """

    def __init__(self, *, url: str = _SERVICE, timeout: float = 60) -> None:
        self._address = url.rstrip("/") + "/v1/render"
        self._timeout = timeout
        self._headers = {
            "Content-Type": "application/json",
            "User-Agent": f"primelayout-client-python/{__version__}",
        }

    def render_pdf(
        self,
        template: str,
        data: Any = None,
        *,
        params: Mapping[str, Any] | None = None,
        strict: bool = False,
    ) -> bytes:
        """The report as a PDF.

        ``template`` is the text of a ``.plyt`` file. ``data`` is what
        ``json.dumps`` takes, and dates, times and ``Decimal`` too. Raises
        :class:`PrimeLayoutError`.
        """
        return self._render("pdf", "application/pdf", template, data, params, strict)

    def render_html(
        self,
        template: str,
        data: Any = None,
        *,
        params: Mapping[str, Any] | None = None,
        strict: bool = False,
    ) -> str:
        """The same report as a web page, whole in one text."""
        page = self._render("html", "text/html", template, data, params, strict)
        return page.decode("utf-8")

    def _render(
        self,
        format: str,
        kind: str,
        template: str,
        data: Any,
        params: Mapping[str, Any] | None,
        strict: bool,
    ) -> bytes:
        request: dict[str, Any] = {"template": template, "format": format}
        if data is not None:
            request["data"] = data
        if params is not None:
            request["params"] = dict(params)
        if strict:
            request["strict"] = True
        body = json.dumps(request, default=_plain, allow_nan=False).encode()
        try:
            with urlopen(
                Request(self._address, body, self._headers), timeout=self._timeout
            ) as answer:
                report: bytes = answer.read()
                status: int = answer.status
                if answer.headers.get_content_type() == kind:
                    return report
        except HTTPError as e:
            with e:
                raise _refusal(e) from None
        except (OSError, HTTPException) as e:
            raise PrimeLayoutError(
                "connection", f"no answer from {self._address}: {e}"
            ) from e
        raise _unexpected(status)


def _plain(value: Any) -> Any:
    if isinstance(value, Decimal):
        return float(value)
    if isinstance(value, (date, time)):
        return value.isoformat()
    raise TypeError(f"{type(value).__name__} is not JSON data")


def _refusal(answer: HTTPError) -> PrimeLayoutError:
    wait = answer.headers.get("Retry-After", "")
    retry_after = int(wait) if wait.isdecimal() else None
    try:
        error = json.loads(answer.read())["error"]
        line = error.get("line")
        return PrimeLayoutError(
            error["stage"],
            f"line {line}: {error['message']}" if line else error["message"],
            status=answer.code,
            line=line,
            issues=[Issue(i["page"], i["message"]) for i in error.get("issues", [])],
            retry_after=retry_after,
        )
    except (OSError, HTTPException, ValueError, LookupError, TypeError, AttributeError):
        # Not the service's: a proxy's page, or another site.
        return _unexpected(answer.code, retry_after)


def _unexpected(status: int, retry_after: int | None = None) -> PrimeLayoutError:
    return PrimeLayoutError(
        "connection",
        f"unexpected answer, with status {status}",
        status=status,
        retry_after=retry_after,
    )
