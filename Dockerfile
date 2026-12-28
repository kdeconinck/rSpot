FROM rust:1-alpine AS build
WORKDIR /build/app
COPY app/ .
COPY examples/ ../examples/
RUN cargo test --locked --workspace \
    && cargo build --locked --release -p rspot-cli

FROM scratch
LABEL org.opencontainers.image.title="rSpot"
LABEL org.opencontainers.image.source="https://github.com/kdeconinck/rSpot"
LABEL org.opencontainers.image.licenses="LicenseRef-PolyForm-Noncommercial-1.0.0"
COPY --from=build /build/app/target/release/rspot /usr/local/bin/rspot
COPY LICENSE /LICENSE
WORKDIR /work
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/rspot"]
CMD ["--help"]
