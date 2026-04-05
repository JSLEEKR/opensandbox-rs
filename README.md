[![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=for-the-badge)](LICENSE)
[![Tests](https://img.shields.io/badge/Tests-202%20passing-success?style=for-the-badge)](https://github.com/JSLEEKR/opensandbox-rs)
[![Version](https://img.shields.io/badge/Version-1.0.0-informational?style=for-the-badge)](https://github.com/JSLEEKR/opensandbox-rs/releases)

# opensandbox-rs

**Rust reimplementation of [Alibaba OpenSandbox](https://github.com/alibaba/OpenSandbox)** — a secure, fast sandbox runtime for AI agents.

Single binary. No runtime dependencies. Cross-platform.

## Why This Exists

[Alibaba OpenSandbox](https://github.com/alibaba/OpenSandbox) (9.7K stars) is a production-grade sandbox platform for AI applications, providing multi-language SDKs, unified APIs, and Docker/Kubernetes runtimes. It is written in Python (FastAPI server) + Go (execd daemon).

**opensandbox-rs** reimplements the core sandbox management and code execution functionality as a single Rust binary, delivering:

- **Single binary deployment** — no Python, no Go, no pip, no Docker required
- **Lower memory usage** — Rust's zero-cost abstractions vs Python's interpreter overhead
- **Faster API response times** — native async with tokio/axum vs FastAPI
- **Memory safety** — Rust's ownership model prevents the class of bugs that sandbox isolation code is most vulnerable to
- **Cross-platform** — works on Windows and Linux without containers
- **Process-based isolation** — sandboxes use process groups and filesystem boundaries instead of containers, making it lightweight for development and testing

## Features

### Sandbox Lifecycle Management
- **Create** sandboxes with configurable timeout, environment variables, metadata, and resource limits
- **List** sandboxes with filtering by state and metadata
- **Get** sandbox details
- **Pause/Resume** sandboxes with full state machine transitions (7 states)
- **Delete** sandboxes with automatic filesystem cleanup
- **Renew** sandbox expiration (TTL management)
- **Automatic expiration** — background task cleans up expired sandboxes

### Command Execution
- Execute shell commands within sandboxes
- **Streaming output** via Server-Sent Events (SSE)
- Configurable timeouts per command
- Environment variable injection per command
- Custom working directory support
- Process isolation via OS-level process groups

### Code Interpretation
- **Python** code execution
- **Node.js** code execution
- **Shell** script execution
- Automatic temp file management (write, execute, cleanup)
- Per-execution timeout support
- Execution time measurement

### File Operations
- **Upload** files via multipart form-data
- **Download** files with proper content headers
- **List** directory contents
- **Search** files with glob patterns (recursive)
- **Move/Rename** files and directories
- **Delete** files and directories
- **Replace** text in files (batch substitution)
- **Info** — get file metadata (size, timestamps, permissions)
- **Path validation** — all operations verify paths stay within sandbox boundary

### REST API
Full REST API matching the OpenSandbox specification:

| Method | Endpoint | Description |
|--------|----------|-------------|
| GET | `/ping` | Simple health ping |
| GET | `/health` | Health check with version and uptime |
| GET | `/metrics` | System metrics (CPU, memory, sandbox count) |
| POST | `/v1/sandboxes` | Create sandbox |
| GET | `/v1/sandboxes` | List sandboxes (filter by state, metadata) |
| GET | `/v1/sandboxes/{id}` | Get sandbox details |
| DELETE | `/v1/sandboxes/{id}` | Delete sandbox |
| POST | `/v1/sandboxes/{id}/pause` | Pause sandbox |
| POST | `/v1/sandboxes/{id}/resume` | Resume sandbox |
| POST | `/v1/sandboxes/{id}/renew-expiration` | Renew TTL |
| POST | `/v1/sandboxes/{id}/command` | Execute command |
| POST | `/v1/sandboxes/{id}/command/stream` | Execute command (SSE) |
| POST | `/v1/sandboxes/{id}/code` | Execute code |
| GET | `/v1/sandboxes/{id}/files/info` | Get file info |
| GET | `/v1/sandboxes/{id}/files/download` | Download file |
| POST | `/v1/sandboxes/{id}/files/upload` | Upload file |
| DELETE | `/v1/sandboxes/{id}/files` | Delete file |
| POST | `/v1/sandboxes/{id}/files/mv` | Move/rename file |
| POST | `/v1/sandboxes/{id}/files/replace` | Replace text in file |
| GET | `/v1/sandboxes/{id}/files/search` | Search files (glob) |
| GET | `/v1/sandboxes/{id}/files/list` | List directory |
| POST | `/v1/sandboxes/{id}/directories` | Create directory |
| DELETE | `/v1/sandboxes/{id}/directories` | Delete directory |

### Security
- **Path traversal prevention** — all file operations validate paths against sandbox boundary
- **Process isolation** — each sandbox uses separate process groups
- **Environment isolation** — commands run with clean, controlled environment
- **API key authentication** — configurable via TOML config
- **No unsafe code** — entire codebase is safe Rust

### Configuration
TOML-based configuration with sensible defaults:

```toml
[server]
host = "0.0.0.0"
port = 8080
log_level = "info"
log_format = "text"  # or "json"

[sandbox]
base_dir = "/tmp/opensandbox"
default_timeout_secs = 600
max_sandboxes = 100
command_timeout_secs = 300

[sandbox.resource_limits]
max_cpu_percent = 0   # 0 = unlimited
max_memory_mib = 0    # 0 = unlimited

[interpreter]
python_path = "python3"
node_path = "node"
shell_path = "/bin/sh"

[auth]
enabled = false
api_key = ""
```

Environment variable override: `OPENSANDBOX_CONFIG_PATH=path/to/config.toml`

## Installation

### From Source

```bash
git clone https://github.com/JSLEEKR/opensandbox-rs.git
cd opensandbox-rs
cargo build --release
# Binary at target/release/opensandbox
```

### Run

```bash
# With defaults
./opensandbox

# With custom config
OPENSANDBOX_CONFIG_PATH=my-config.toml ./opensandbox

# With debug logging
RUST_LOG=debug ./opensandbox
```

## Quick Start

```bash
# Start the server
./opensandbox &

# Create a sandbox
curl -X POST http://localhost:8080/v1/sandboxes \
  -H "Content-Type: application/json" \
  -d '{"timeout": 300, "metadata": {"project": "demo"}}'

# Execute a command (replace SANDBOX_ID with the returned id)
curl -X POST http://localhost:8080/v1/sandboxes/SANDBOX_ID/command \
  -H "Content-Type: application/json" \
  -d '{"command": "echo Hello from sandbox!"}'

# Execute Python code
curl -X POST http://localhost:8080/v1/sandboxes/SANDBOX_ID/code \
  -H "Content-Type: application/json" \
  -d '{"code": "print(sum(range(100)))", "language": "python"}'

# Upload a file
curl -X POST http://localhost:8080/v1/sandboxes/SANDBOX_ID/files/upload \
  -F "path=workspace/script.py" \
  -F "file=@local_script.py"

# List files
curl http://localhost:8080/v1/sandboxes/SANDBOX_ID/files/list?path=workspace

# Pause the sandbox
curl -X POST http://localhost:8080/v1/sandboxes/SANDBOX_ID/pause

# Resume
curl -X POST http://localhost:8080/v1/sandboxes/SANDBOX_ID/resume

# Delete
curl -X DELETE http://localhost:8080/v1/sandboxes/SANDBOX_ID
```

## Sandbox State Machine

```
  Pending ──→ Running ──→ Pausing ──→ Paused
                 │              │         │
                 │              └──→ Failed
                 │                    ↑
                 └──→ Stopping ──→ Terminated
                         │
                         └──→ Failed
```

All states can transition to `Failed`. Terminal states are `Terminated` and `Failed`.

## Architecture

```
src/
  main.rs           — Entry point, server startup, expiration cleanup task
  config.rs         — TOML configuration loading with defaults
  error.rs          — Error types with HTTP status mapping
  metrics.rs        — System metrics collection (CPU, memory)
  api/
    mod.rs          — Router construction with CORS and tracing
    sandbox.rs      — Sandbox CRUD endpoints
    execution.rs    — Command and code execution endpoints
    files.rs        — File operation endpoints
    health.rs       — Health check and metrics endpoints
  sandbox/
    mod.rs          — Module exports
    manager.rs      — Sandbox lifecycle management (DashMap-based)
    types.rs        — All data types, state machine, request/response models
    isolation.rs    — Process isolation, path validation, sandbox directory setup
    executor.rs     — Command execution with streaming and timeout
    filesystem.rs   — File operations (CRUD, search, replace)
  interpreter/
    mod.rs          — Code interpreter dispatcher
    python.rs       — Python code execution
    node.rs         — Node.js code execution
    shell.rs        — Shell script execution
```

## Testing

```bash
# Run all tests
cargo test

# Run with output
cargo test -- --nocapture

# Run specific test
cargo test test_create_sandbox
```

202 tests covering:
- Sandbox lifecycle (create, pause, resume, delete, expire)
- State machine transitions (valid and invalid)
- Command execution (echo, exit codes, stderr, env vars, timeouts, streaming)
- File operations (read, write, delete, move, search, replace, directories)
- Path validation (traversal prevention, nested paths, absolute paths)
- Code interpretation (Python, Node.js, Shell)
- API endpoints (all CRUD operations, error responses)
- Configuration (TOML parsing, defaults, serialization)
- Error handling (all error types, HTTP status codes)
- Metrics collection

## Comparison with Original

| Aspect | Original (Python + Go) | opensandbox-rs (Rust) |
|--------|----------------------|---------------------|
| **Binary Size** | ~100MB+ (Python + deps + Go daemon) | ~5MB single binary |
| **Memory** | ~50-100MB (Python interpreter) | ~5-10MB |
| **Startup** | 2-5 seconds | <100ms |
| **Dependencies** | Python 3.10+, pip, Docker | None (single binary) |
| **Container Required** | Yes (Docker or K8s) | No (process-based) |
| **Language** | Python (FastAPI) + Go (execd) | Rust (axum + tokio) |
| **Concurrency** | asyncio + goroutines | tokio async runtime |
| **Memory Safety** | GC (Python) + GC (Go) | Ownership system (no GC) |
| **Unsafe Code** | N/A | Zero unsafe blocks |
| **Tests** | Unknown | 202 |
| **API Compatibility** | Native | Compatible subset |

See [comparison-report.md](comparison-report.md) for detailed benchmarks.

## License

MIT
