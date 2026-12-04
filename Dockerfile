# syntax=docker/dockerfile:1.7

FROM rust:1.95-bookworm AS builder
WORKDIR /src

# Cache crate downloads separately from workspace sources
COPY Cargo.toml Cargo.lock ./
COPY crates/homemanager-core/Cargo.toml crates/homemanager-core/Cargo.toml
COPY crates/homemanager-db/Cargo.toml crates/homemanager-db/Cargo.toml
COPY crates/homemanager-bridges/Cargo.toml crates/homemanager-bridges/Cargo.toml
COPY crates/homemanager-server/Cargo.toml crates/homemanager-server/Cargo.toml
RUN cargo fetch --locked

COPY migrations migrations
COPY crates crates
RUN cargo build --release --locked --bin homemanager

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=builder /src/target/release/homemanager /usr/local/bin/homemanager
USER 65532:65532
EXPOSE 8123
ENTRYPOINT ["/usr/local/bin/homemanager"]
CMD ["serve", "--config-dir", "/etc/homemanager"]
