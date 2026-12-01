# One image recipe for every Rust service. Build from the repo root:
#   docker build -f services/Dockerfile --build-arg SERVICE=relay .
# On Railway, SERVICE and GIT_SHA are service variables (set by the
# deploy workflow); Railway passes variables to ARGs of the same name.
ARG SERVICE

FROM rust:1-slim-bookworm AS build
ARG SERVICE
ARG GIT_SHA=dev
WORKDIR /src
COPY services services
COPY db db
# togeda-wire (the relay protocol, shared with the Rust client) is a path
# dependency of services/ at ../crates/wire. Only this crate is copied, not
# the root Cargo.toml: its manifest has no `workspace = true` keys, so cargo
# finds no enclosing workspace here and builds it as a plain path dependency.
COPY crates/wire crates/wire
RUN test -n "$SERVICE" \
 && cd services \
 && GIT_SHA=$GIT_SHA cargo build --release --locked -p "$SERVICE" \
 && cp "target/release/$SERVICE" /app

# media-jobs also needs the native media tool (native/tools/daw_media.cpp).
# Other services get an empty stage, so they do not build it.
FROM debian:bookworm-slim AS tool-media-jobs
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates cmake ninja-build g++ gcc xz-utils \
 && rm -rf /var/lib/apt/lists/*
# libFLAC's release tarball has UTF-8 file names.
ENV LANG=C.UTF-8 LC_ALL=C.UTF-8
WORKDIR /src
# Only the engine part of native/ (TOGEDA_ENGINE_ONLY): nothing of the app is copied or configured.
COPY native/CMakeLists.txt native/CMakeLists.txt
COPY native/rt native/rt
COPY native/media native/media
COPY native/include native/include
COPY native/third_party native/third_party
COPY native/tools/daw_media.cpp native/tools/daw_media.cpp
RUN cmake -S native -DTOGEDA_ENGINE_ONLY=ON -DTOGEDA_TESTS=OFF -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
 && cmake --build build --target daw-media \
 && mkdir /out && cp build/daw-media /out/

FROM debian:bookworm-slim AS tool-relay
RUN mkdir /out
FROM debian:bookworm-slim AS tool-api
RUN mkdir /out
FROM tool-${SERVICE} AS tool

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 app
COPY --from=build /app /usr/local/bin/app
COPY --from=tool /out/ /usr/local/bin/
USER app
ENV LOG_FORMAT=json
CMD ["/usr/local/bin/app"]
