# The public API (docs/API.md):
#
#   docker build -t primelayout-api .
#   docker run -p 127.0.0.1:8080:8080 primelayout-api

FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p primelayout-api

FROM debian:trixie-slim
COPY --from=build /src/target/release/primelayout-api /usr/local/bin/
COPY LICENSE THIRD-PARTY.txt /usr/share/doc/primelayout-api/
COPY ui/site/fonts/LICENSE.txt /usr/share/doc/primelayout-api/Inter-LICENSE.txt
USER nobody
EXPOSE 8080
ENTRYPOINT ["primelayout-api", "--listen", "0.0.0.0:8080"]
