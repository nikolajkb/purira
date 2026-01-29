# Build stage
FROM rust:1.91 AS builder

WORKDIR /app

# Copy manifests
COPY Cargo.toml ./

# Copy source code
COPY src ./src

# Build the application
RUN cargo build --release

# Runtime stage
FROM debian:bookworm-slim

WORKDIR /app

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Copy the binary from builder
COPY --from=builder /app/target/release/purira-server /app/purira-server

# Copy system prompt
COPY system_personality.txt /app/system_personality.txt
COPY system_response.txt /app/system_response.txt

# Create data directory
RUN mkdir -p /app/data/uploads

# Expose port
EXPOSE 3000

# Set environment variables
ENV PORT=3000
ENV DATA_DIR=/app/data
ENV SYSTEM_PROMPT_PATH=/app/system.txt
ENV RUST_LOG=info,purira_server=debug

# Run the binary
CMD ["/app/purira-server"]
