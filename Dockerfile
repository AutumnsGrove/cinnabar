# Cinnabar's image. The potato pulls a digest and compiles nothing (K27, DEPLOY.md); CI builds it
# multi-arch and publishes it by digest. This file builds locally the same way, to prove it works.
#
# Two stages. The build stage is the Rust toolchain on the same Debian release the runtime uses,
# because the binary links glibc: building on trixie and running on bookworm's cc-debian12 is how
# a binary ends up asking for a GLIBC_ symbol the image does not carry. The run stage is distroless
# `cc` — it has glibc, ca-certificates and a nonroot user, and no shell, no package manager and
# nothing writable, so there is nothing to curl or to run if something gets in.

FROM rust:1.100.1-slim-bookworm AS build
WORKDIR /src
# reqwest's rustls pulls aws-lc-sys, which is C and assembly built by cc and cmake (STACK.md):
# cmake is the one tool the slim image lacks. Nothing is installed in the stage that runs.
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake \
 && rm -rf /var/lib/apt/lists/*
# The manifest and the lock first, then the source, so a source-only change reuses the cached fetch.
COPY Cargo.toml Cargo.lock ./
COPY src/ ./src/
ARG VERSION=dev
# `option_env!` in src/version.rs reads this at compile time, so the stamp is baked into the binary
# and /healthz never reads an environment variable at run time.
ENV CINNABAR_VERSION=$VERSION
RUN cargo build --release --locked --bin cinnabar \
 && strip target/release/cinnabar

FROM gcr.io/distroless/cc-debian12:nonroot
ARG VERSION=dev
# The release identity, so `docker inspect` can say which build is running without asking the process.
LABEL org.opencontainers.image.title="Cinnabar" \
      org.opencontainers.image.description="A studio that makes game assets with a palette, a log and a gate" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.source="https://github.com/AutumnsGrove/cinnabar"
COPY --from=build /src/target/release/cinnabar /cinnabar
# Loopback only; `tailscale serve` on the potato is the way in (DEPLOY.md).
EXPOSE 8898
USER nonroot:nonroot
# A distroless image has no shell and no curl, so the binary asks itself: one GET to /healthz on
# the loopback bind, with a timeout. The default --bind is what serve listens on.
HEALTHCHECK --interval=30s --timeout=10s --start-period=15s --retries=3 \
  CMD ["/cinnabar", "doctor", "--probe"]
# ENTRYPOINT is the binary alone, so `docker run image doctor --probe` works; the default command
# is the viewer reading the mounts the compose file provides.
ENTRYPOINT ["/cinnabar"]
CMD ["serve", "--bind", "127.0.0.1:8898", "--assets", "/assets", "--logs", "/data", "--palette", "/palettes/dusk-salvage.json"]
