# One image recipe for every Rust service. Build from the repo root:
#   docker build -f services/Dockerfile --build-arg SERVICE=relay .
# On Railway, SERVICE and GIT_SHA are service variables (set by the
# deploy workflow); Railway passes variables to ARGs of the same name.
FROM rust:1-slim-bookworm AS build
ARG SERVICE
ARG GIT_SHA=dev
WORKDIR /src
COPY services services
COPY db db
RUN test -n "$SERVICE" \
 && cd services \
 && GIT_SHA=$GIT_SHA cargo build --release --locked -p "$SERVICE" \
 && cp "target/release/$SERVICE" /app

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 app
COPY --from=build /app /usr/local/bin/app
USER app
ENV LOG_FORMAT=json
CMD ["/usr/local/bin/app"]
