# syntax=docker/dockerfile:1.7
# Standard Kronos server image (identical in every app except APP; source: KronosUI/template).
ARG APP=homemanager

FROM rust:1.100-bookworm AS build
ARG APP
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin ${APP} \
 && install -D target/release/${APP} /out/app

FROM gcr.io/distroless/cc-debian12:nonroot
ARG APP
COPY --from=build /out/app /usr/local/bin/app
ENV HOMEMANAGER_CONFIG=/etc/homemanager/homemanager.yaml
USER 65532:65532
EXPOSE 8080 9090
ENTRYPOINT ["/usr/local/bin/app"]
CMD ["serve"]
