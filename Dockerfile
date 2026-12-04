# syntax=docker/dockerfile:1.7

FROM rust:1.95-bookworm AS builder
WORKDIR /src

# Cache crate downloads separately from workspace sources
COPY Cargo.toml Cargo.lock ./
COPY crates/halcyon-core/Cargo.toml crates/halcyon-core/Cargo.toml
COPY crates/halcyon-db/Cargo.toml crates/halcyon-db/Cargo.toml
COPY crates/halcyon-bridges/Cargo.toml crates/halcyon-bridges/Cargo.toml
COPY crates/halcyon-server/Cargo.toml crates/halcyon-server/Cargo.toml
RUN cargo fetch --locked

COPY migrations migrations
COPY crates crates
RUN cargo build --release --locked --bin halcyon

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=builder /src/target/release/halcyon /usr/local/bin/halcyon
USER 65532:65532
EXPOSE 8123
ENTRYPOINT ["/usr/local/bin/halcyon"]
CMD ["serve", "--config-dir", "/etc/halcyon"]
