# Build the API as a static-ish release binary on Debian, then ship it on a slim
# runtime image. The build context is `apps/api`, so paths below are relative to
# this directory.
FROM rust:1-slim-bookworm AS builder

WORKDIR /build

# Compile the dependency tree separately from the application source so that a
# source-only change does not re-build every crate.
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src && \
    printf 'fn main() {}\n' > src/main.rs && \
    cargo build --release --locked && \
    rm -rf src

COPY migrations ./migrations
COPY src ./src

# Queries are checked at compile time; the checked cache in `.sqlx` means the
# build does not need a live database.
ENV SQLX_OFFLINE=true
RUN touch src/main.rs && cargo build --release --locked

FROM debian:bookworm-slim AS runtime

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl && \
    rm -rf /var/lib/apt/lists/* && \
    useradd --system --uid 10001 --create-home stryde

WORKDIR /app
COPY --from=builder /build/target/release/stryde-api /usr/local/bin/stryde-api
COPY --from=builder /build/migrations ./migrations

USER stryde
EXPOSE 8080

ENV ENVIRONMENT=production
# Railway sets PORT; API_PORT is the fallback for other hosts.
EXPOSE 8080

HEALTHCHECK --interval=15s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT:-8080}/ready" || exit 1

ENTRYPOINT ["/usr/local/bin/stryde-api"]
CMD ["serve"]
