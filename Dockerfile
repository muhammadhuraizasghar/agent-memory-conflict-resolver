FROM rust:1-slim AS build
WORKDIR /app
COPY . .
RUN cargo build --release
FROM debian:bookworm-slim
COPY --from=build /app/target/release/agent-memory-conflict-resolver /usr/local/bin/
ENTRYPOINT ["agent-memory-conflict-resolver"]
CMD ["demo"]
