# OpenSandbox Study Notes

## Original Project
- **Repository**: https://github.com/alibaba/OpenSandbox
- **Stars**: ~9.7K
- **Language**: Python (FastAPI server) + Go (execd daemon)
- **License**: Apache 2.0
- **Released**: March 2026

## What OpenSandbox Does

OpenSandbox is a general-purpose sandbox platform for AI applications. It provides:
1. Multi-language SDKs (Python, Java/Kotlin, TypeScript, C#/.NET)
2. Unified sandbox APIs for lifecycle management + code execution
3. Docker and Kubernetes runtimes
4. Use cases: Coding Agents, GUI Agents, Agent Evaluation, AI Code Execution, RL Training

## Architecture (4 Layers)

### 1. SDK Layer
Client libraries providing high-level abstractions:
- **Sandbox**: Lifecycle management (create, destroy, pause, resume, renew TTL)
- **Filesystem**: File operations (upload, download, search, permissions)
- **Commands**: Shell command execution with streaming output
- **CodeInterpreter**: Stateful multi-language code execution

### 2. Specs Layer
OpenAPI specifications:
- `sandbox-lifecycle.yml` — Sandbox provisioning and management
- `execd-api.yaml` — In-sandbox operations (code exec, commands, filesystem)
- `egress-api.yaml` — Network egress control

### 3. Runtime Layer (Server)
FastAPI-based server (Python) implementing lifecycle management:
- Pluggable runtimes: Docker and Kubernetes
- TOML-based configuration
- API key authentication
- Layered design: API → Service → Middleware → Runtime

### 4. Sandbox Instances (execd)
Go-based HTTP daemon injected into each container:
- Manages Jupyter kernel sessions for code execution
- Executes shell commands with output streaming (SSE)
- Provides filesystem API
- Collects and reports system metrics

## Sandbox Lifecycle States (7 states)

```
Pending → Running → Pausing → Paused → Running → Stopping → Terminated
                                                              ↓
Any state ──────────────────────────────────────────────→ Failed
```

| State | Description |
|-------|-------------|
| Pending | Being provisioned |
| Running | Active and ready |
| Pausing | Transitioning to paused |
| Paused | Suspended, state retained |
| Stopping | Transitioning to terminated |
| Terminated | Successfully stopped |
| Failed | Critical error |

## Lifecycle API Endpoints

| Method | Path | Description |
|--------|------|-------------|
| POST | /sandboxes | Create sandbox |
| GET | /sandboxes | List sandboxes (filter by state, metadata) |
| GET | /sandboxes/{id} | Get sandbox details |
| DELETE | /sandboxes/{id} | Terminate and delete |
| POST | /sandboxes/{id}/pause | Pause sandbox |
| POST | /sandboxes/{id}/resume | Resume sandbox |
| POST | /sandboxes/{id}/renew-expiration | Extend TTL |
| GET | /sandboxes/{id}/endpoints/{port} | Access sandbox port |
| GET | /health | Health check |

## Execution API (execd) Endpoints

### Code Execution
- POST /code/context — Create execution environment
- GET /code/contexts — List active contexts
- POST /code — Execute code (SSE streaming output)
- DELETE /code — Interrupt execution

### Command Execution
- POST /command — Run shell command (foreground/background, SSE)
- DELETE /command — Interrupt command
- GET /command/status/{id} — Poll completion
- GET /command/{id}/logs — Get background output

### Session Management
- POST /session — Create bash session
- POST /session/{id}/run — Execute in session (SSE)
- DELETE /session/{id} — Terminate session

### File Operations
- GET /files/info — File metadata
- GET /files/download — Download file
- POST /files/upload — Upload (multipart)
- DELETE /files — Remove file
- POST /files/permissions — Change permissions
- POST /files/mv — Move/rename
- POST /files/replace — Batch text replacement
- GET /files/search — Glob-based search

### Directories
- POST /directories — Create directory
- DELETE /directories — Remove directory

### Metrics
- GET /ping — Health
- GET /metrics — CPU/memory snapshot
- GET /metrics/watch — Real-time streaming (SSE)

## Data Models

### CreateSandboxRequest
- image (ImageSpec: uri + optional auth)
- resourceLimits (cpu, memory, gpu)
- entrypoint (command array)
- timeout (seconds, optional)
- env (environment variables)
- metadata (key-value pairs)
- networkPolicy (egress rules)
- volumes (host, PVC, OSSFS)

### SandboxStatus
- state (SandboxState enum)
- reason (machine-readable)
- message (human-readable)
- lastTransitionAt (timestamp)

### ServerStreamEvent (SSE)
Types: init, status, error, stdout, stderr, result, execution_complete, execution_count, ping

### Metrics
- cpu_count, cpu_used_pct
- mem_total_mib, mem_used_mib
- timestamp

## Key Design Decisions

1. **Protocol-first**: All interactions defined by OpenAPI specs
2. **Separation of concerns**: Server manages lifecycle, execd handles in-sandbox ops
3. **Pluggable runtimes**: Docker and K8s are interchangeable
4. **SSE for streaming**: Real-time output from commands and code execution
5. **TTL-based lifecycle**: Sandboxes auto-expire unless renewed

## What We Reimplement

Our Rust version focuses on the **server + execd combined** as a single binary:
- Sandbox lifecycle management (process-based, not container-based)
- Command execution with streaming output
- File operations within sandbox directories
- Code interpretation (Python, Node, Shell)
- REST API (axum) matching the original's API surface
- Metrics and health monitoring
- TOML configuration

## Competitive Advantages of Rust Reimplementation

1. **Single binary** (~5MB) vs Python server + Go daemon + pip/go deps
2. **Lower memory** per sandbox manager process
3. **Faster API response** with axum async runtime
4. **Memory safety** for security-critical isolation code
5. **No GC pauses** — consistent latency
6. **Cross-platform** — Windows + Linux without containers
