#!/usr/bin/env bash
# The tests of the client libraries, against the API built from this
# repository and a stub for the answers it does not give on demand.
#
#   clients/test.sh                 all four
#   clients/test.sh python php      only these
set -euo pipefail
cd "$(dirname "$0")"

api_port=18080
stub_port=18081
cargo build --locked -p primelayout-api
../target/debug/primelayout-api --listen "127.0.0.1:$api_port" \
  --per-minute 1000 --at-once 16 &
api=$!
python3 stub.py "$stub_port" &
stub=$!
trap 'kill "$api" "$stub" 2>/dev/null || true' EXIT
curl -sSf -o /dev/null --retry 20 --retry-delay 1 --retry-connrefused \
  "http://127.0.0.1:$api_port/health" "http://127.0.0.1:$stub_port/"
export PRIMELAYOUT_TEST_API="http://127.0.0.1:$api_port"
export PRIMELAYOUT_TEST_STUB="http://127.0.0.1:$stub_port"

[ $# -gt 0 ] || set -- javascript python php dotnet
for client in "$@"; do
  echo "== $client"
  case "$client" in
    javascript) (cd javascript && npm ci && npm test) ;;
    python) (cd python && PYTHONPATH=src python3 -m unittest discover -s tests) ;;
    php) php php/tests/run.php ;;
    dotnet) dotnet run --project dotnet/tests ;;
    # What .NET Framework gets.
    dotnet-standard) dotnet run --project dotnet/tests -p:Library=netstandard2.0 ;;
    *) echo "no client called $client" >&2; exit 2 ;;
  esac
done
