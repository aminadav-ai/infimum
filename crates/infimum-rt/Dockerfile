# Multi-stage zero-curl distroless image for `infimum-rt-serve` and `infimum-rt-exec`.
# Build from repository root:
#   docker build -f crates/infimum-rt/Dockerfile -t infimum-rt-serve:latest .
# Run:
#   docker run --rm -p 8080:8080 -v $(pwd)/capsules:/capsules:ro infimum-rt-serve:latest

FROM rust:1.85-bookworm AS builder
WORKDIR /src
COPY . .
RUN cargo build --release -p infimum-rt --bin infimum-rt-serve --bin infimum-rt-exec

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /src/target/release/infimum-rt-serve /usr/local/bin/infimum-rt-serve
COPY --from=builder /src/target/release/infimum-rt-exec /usr/local/bin/infimum-rt-exec
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/infimum-rt-serve"]
CMD ["--capsules-dir", "/capsules", "--bind", "0.0.0.0:8080"]
