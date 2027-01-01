# primelayout-client

PDF and HTML reports from a template and JSON data, in Python. It calls the
[PrimeLayout](https://primelayout.adeploy.it)
[API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md), so
there is no engine to install. It has no dependencies, and needs Python 3.10 or
newer.

```sh
pip install primelayout-client
```

```python
from pathlib import Path
from primelayout_client import PrimeLayoutClient

client = PrimeLayoutClient()
template = Path("invoice.plyt").read_text("utf-8")
data = {"number": "7/2026", "lines": [{"desc": "Hosting", "qty": 2, "amount": 80}]}

Path("invoice.pdf").write_bytes(client.render_pdf(template, data))
page = client.render_html(template, data)
```

The template is a text file: draw it in the
[designer](https://primelayout.adeploy.it/designer), or
[write it](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).
The data is what `json.dumps` takes, and dates, times and `Decimal` too.

## Options

```python
client = PrimeLayoutClient(url="https://reports.example.com", timeout=30)
client.render_pdf(template, data, params={"year": 2026}, strict=True)
```

- `url`: your own copy of the service; ours when absent.
- `timeout`: seconds to wait for the service, 60 when absent.
- `params`: the values of the report's `@param`s.
- `strict`: fail if a reader would see problems, such as cut text.

## Errors

When there is no report, the call raises `PrimeLayoutError`:

```python
from primelayout_client import PrimeLayoutError

try:
    client.render_pdf(template, data)
except PrimeLayoutError as e:
    print(e.stage, e)  # template line 12: …
```

`stage` says what went wrong, [as in the API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#errors),
or is `connection` when the service did not answer. There are also `status`,
`line`, `issues` (what `strict` found) and `retry_after`, the seconds to wait when you
have asked too much: our service makes 30 reports a minute for each address.
The client does not try again by itself.

The template and the data travel to the service, which does not keep them:
[privacy](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#privacy).

## License

[MIT](https://opensource.org/license/mit), in closed products too. The engine behind the service has
[a licence of its own](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
