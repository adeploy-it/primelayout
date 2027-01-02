# The API

`primelayout-api` is the engine as an HTTP service: a template and its data
in, the finished PDF or HTML out. Ours is at
<https://api.primelayout.adeploy.it>, open to anyone, from a server or from a
web page, without a key; or [run your own](#running-your-own).

## Making a report

```
POST /v1/render
Content-Type: application/json
```

| Key        |          | What                                                       |
|------------|----------|------------------------------------------------------------|
| `template` | required | The template, the text of a `.plyt` file                   |
| `data`     |          | The data, as JSON: the object itself, not a text of it     |
| `params`   |          | The values of the report's `@param`s, by name              |
| `format`   |          | `"pdf"` (as when absent) or `"html"`                       |
| `strict`   |          | `true` to get an error instead of a report with problems a reader would see: missing glyphs, cut text, objects off the page |

The answer is the file itself, `application/pdf` or `text/html`. With the
[first example](../examples/first.plyt), in a shell with `jq`:

```sh
jq -n --rawfile template examples/first.plyt '{
  template: $template,
  data: { number: "7/2026", lines: [{ desc: "Hosting", qty: 2, amount: 80 }] }
}' | curl --fail-with-body -o invoice.pdf \
  -H 'Content-Type: application/json' -d @- https://api.primelayout.adeploy.it/v1/render
```

and in JavaScript:

```js
const answer = await fetch('https://api.primelayout.adeploy.it/v1/render', {
  method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ template, data, format: 'pdf' }),
});
if (!answer.ok) throw new Error((await answer.json()).error.message);
const pdf = await answer.blob();
```

**Every report is set in Inter**, whatever family the template names, as in the
designer on the web: the service does not read the fonts of its machine, and a
`file:` in a template is ignored. Pictures travel inside the template or the
data, as base64.

## Errors

```json
{ "error": { "stage": "template", "line": 12, "message": "…" } }
```

`line` is there when the problem is on a line of the template; `issues` lists
the problems when `strict` finds some.

| Status | `stage`                                   | What                                     |
|--------|-------------------------------------------|------------------------------------------|
| 400    | `request`                                 | The request is not the JSON above        |
| 404, 405 | `request`                               | No such address, or not with that method |
| 408    | `limits`                                  | The request took too long to arrive      |
| 413    | `limits`                                  | The request is too large                 |
| 422    | `template`, `params`, `layout`, `draw`, `check` | The report cannot be made as it is |
| 422    | `limits`                                  | It needs too much time or memory, or is too large |
| 429    | `limits`                                  | Too many requests from this address; `Retry-After` has the seconds to wait |
| 503    | `limits`                                  | The service is full; `Retry-After` again |
| 500    | `internal`                                | A defect of ours: [tell us](https://github.com/adeploy-it/primelayout/issues) |

`GET /health` answers `ok`, for whoever watches the service. `GET /` says its
version and where its source is.

## Limits

| What                                | As it comes  | To change it     |
|-------------------------------------|--------------|------------------|
| Request                             | 10 MiB       | `--max-body`     |
| Finished report                     | 50 MiB       |                  |
| Time for a report                   | 20 seconds   | `--timeout`      |
| Memory for a report (on Linux)      | 512 MiB      | `--memory`       |
| Reports a minute for an address     | 30           | `--per-minute`   |
| Reports at once for an address      | 2            | `--at-once`      |
| Reports at once in all              | one for each processor | `--workers` |

An IPv6 address counts as its whole /64. The limits of the engine
([SPEC.md §9](../SPEC.md#9-limits)) hold as well.

Ours has these limits, and makes two reports at once in all. It comes with no
promise that it is always there: what your work depends on is better on a
server of yours.

## Privacy

To make a report, the service reads the template and the data in memory, and
forgets them once it has answered: they are not saved, nor written in its logs,
and neither is the report. Our web server does log each request, to keep the
service working and safe from abuse: the IP address, the time, the address
asked for, technical headers such as the browser's name, and the outcome. These
logs are deleted within 30 days. If the service breaks down, the system's own
error logs may keep the IP address and the headers for longer.

We also count how much the service is used, and how: for each call when it was
made, whether it gave a PDF, an HTML page or an error, roughly how long it
took, and whether it came from a web page or from one of our libraries. This
goes to a statistics program of ours, Umami, on the same server. It holds no
addresses, nothing that tells one caller from another, and nothing of what was
sent.

Data about people is still sent to a server that is not yours. If you would
rather not, the designer on the web makes the same reports inside the browser,
and the service runs on your own machine too.

## Running your own

```sh
cargo run --release -p primelayout-api
# → http://127.0.0.1:8080
```

or, with Docker:

```sh
docker build -t primelayout-api .
docker run -d --restart unless-stopped --read-only --cap-drop ALL \
  --security-opt no-new-privileges -p 127.0.0.1:8080:8080 \
  primelayout-api --client-ip-header X-Forwarded-For
```

Give the machine the memory of `--workers` reports at once: 2 GiB for four.

To open it to the internet, put a reverse proxy in front: it brings HTTPS, and
keeps away callers that hold a connection open sending nothing. On a server
with Docker and a domain that points to it, this starts both, with
[Caddy](https://caddyserver.com) getting the certificate by itself:

```sh
API_DOMAIN=api.example.com docker compose -f deploy/compose.yaml up -d --build
```

If the server has a proxy already, start the service alone (`up -d --build api`)
and send the domain to `127.0.0.1:8080` from there.

Behind a proxy every request seems to come from the proxy, so
`--client-ip-header` must name the header where it writes the caller's address,
or all callers share one allowance. The last address in it counts. **Without a
proxy leave it out**: callers would write there whatever they like.

To know whether it is used, and how, start it with `--usage` and a folder it can
write to, then ask:

```sh
primelayout-api usage /var/lib/primelayout-api
```

```
                     today    7 days   30 days    always
report html              2         9        31        80
report pdf              13        71       270       870
from other               1         4        20       150
from python             10        60       220       640
from web-page            5        19        72       185
time under-0.1s         14        77       290       921
time under-1s            1         3        11        29
error 422                1         3        11        25
```

`from` is one of our libraries (`js`, `python`, `php`, `dotnet`), `curl`, a web
page or any other program; `error` is the status of the answer, or `hung-up` for
callers that did not wait for it. Days are UTC. The counts are written every
minute and when the service stops, in a JSON file for each day, and say nothing
about who called. Without `--usage` nothing is counted.

To see the same in charts, have the service tell an
[Umami](https://umami.is) of yours too, with the id of a website you add there:

```sh
primelayout-api --usage /var/lib/primelayout-api \
  --umami 127.0.0.1:3000 --umami-website 00000000-0000-0000-0000-000000000000
```

Each call is an event, under *Events* in Umami: `report-pdf`, `report-html` or
`error-` and the status, with `from` and `time` among its properties. There are
no page views, and all calls seem to come from one visitor, the service itself:
Umami is never told who called. Calls refused for being too many (429, 503) are
only in the counts above. If Umami is not there, events are lost and reports go
on. The connection is not encrypted, so keep Umami on the same machine or
network.

Each report is made in a process of its own, which is stopped when it goes past
its limits and takes nothing else down with it. That is what makes it fit for
templates written by strangers; the studio is not, and stays on your machine.

If you change PrimeLayout and open your version to others, the AGPL asks you to
offer them its source ([LICENSING.md](../LICENSING.md)): `GET /` says where it
is, from `repository` in `Cargo.toml`.
