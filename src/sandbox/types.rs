use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

/// Sandbox lifecycle states matching the OpenSandbox spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SandboxState {
    Pending,
    Running,
    Pausing,
    Paused,
    Stopping,
    Terminated,
    Failed,
}

impl std::fmt::Display for SandboxState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SandboxState::Pending => write!(f, "pending"),
            SandboxState::Running => write!(f, "running"),
            SandboxState::Pausing => write!(f, "pausing"),
            SandboxState::Paused => write!(f, "paused"),
            SandboxState::Stopping => write!(f, "stopping"),
            SandboxState::Terminated => write!(f, "terminated"),
            SandboxState::Failed => write!(f, "failed"),
        }
    }
}

impl SandboxState {
    /// Check if a transition from this state to the target is valid.
    pub fn can_transition_to(&self, target: SandboxState) -> bool {
        // Any state can transition to Failed
        if target == SandboxState::Failed {
            return true;
        }

        matches!(
            (self, target),
            (SandboxState::Pending, SandboxState::Running)
                | (SandboxState::Running, SandboxState::Pausing)
                | (SandboxState::Running, SandboxState::Stopping)
                | (SandboxState::Pausing, SandboxState::Paused)
                | (SandboxState::Paused, SandboxState::Running)
                | (SandboxState::Stopping, SandboxState::Terminated)
        )
    }

    /// Returns whether the sandbox is in a terminal state.
    pub fn is_terminal(&self) -> bool {
        matches!(self, SandboxState::Terminated | SandboxState::Failed)
    }

    /// Returns whether commands can be executed in this state.
    pub fn is_executable(&self) -> bool {
        matches!(self, SandboxState::Running)
    }
}

/// Status of a sandbox including state, reason, and message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxStatus {
    pub state: SandboxState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub last_transition_at: DateTime<Utc>,
}

/// Resource limits for a sandbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceLimits {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            cpu: None,
            memory: None,
        }
    }
}

/// Request to create a new sandbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSandboxRequest {
    /// Entrypoint command (optional for process-based sandboxes).
    #[serde(default)]
    pub entrypoint: Vec<String>,

    /// Sandbox timeout in seconds (0 or None = use server default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,

    /// Environment variables.
    #[serde(default)]
    pub env: HashMap<String, String>,

    /// Custom metadata key-value pairs.
    #[serde(default)]
    pub metadata: HashMap<String, String>,

    /// Resource limits.
    #[serde(default)]
    pub resource_limits: ResourceLimits,

    /// Working directory within the sandbox.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
}

/// Full sandbox representation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sandbox {
    pub id: Uuid,
    pub status: SandboxStatus,
    pub metadata: HashMap<String, String>,
    pub env: HashMap<String, String>,
    pub resource_limits: ResourceLimits,
    pub entrypoint: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    /// Internal: path to the sandbox working directory.
    #[serde(skip)]
    pub work_dir: PathBuf,
}

/// Response when creating a sandbox (subset of Sandbox fields).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSandboxResponse {
    pub id: Uuid,
    pub status: SandboxStatus,
    pub metadata: HashMap<String, String>,
    pub entrypoint: Vec<String>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
}

impl From<&Sandbox> for CreateSandboxResponse {
    fn from(s: &Sandbox) -> Self {
        Self {
            id: s.id,
            status: s.status.clone(),
            metadata: s.metadata.clone(),
            entrypoint: s.entrypoint.clone(),
            created_at: s.created_at,
            expires_at: s.expires_at,
        }
    }
}

/// Request to renew sandbox expiration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenewExpirationRequest {
    /// New timeout in seconds from now.
    pub timeout: u64,
}

/// Query parameters for listing sandboxes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListSandboxesQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_value: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default)]
    pub offset: usize,
}

fn default_limit() -> usize {
    50
}

/// Request to execute a command in a sandbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunCommandRequest {
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default)]
    pub background: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub envs: HashMap<String, String>,
}

/// Result of a command execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandResult {
    pub id: Uuid,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
}

/// Server-Sent Event for streaming output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamEvent {
    #[serde(rename = "type")]
    pub event_type: StreamEventType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamEventType {
    Init,
    Stdout,
    Stderr,
    Status,
    Result,
    Error,
    ExecutionComplete,
    Ping,
}

/// Request to execute code in the interpreter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunCodeRequest {
    pub code: String,
    pub language: CodeLanguage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeLanguage {
    Python,
    Node,
    Shell,
}

impl std::fmt::Display for CodeLanguage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodeLanguage::Python => write!(f, "python"),
            CodeLanguage::Node => write!(f, "node"),
            CodeLanguage::Shell => write!(f, "shell"),
        }
    }
}

/// Result of code execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    pub execution_time_ms: u64,
}

/// File information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub modified_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
}

/// File upload metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct FileUploadMeta {
    pub path: String,
    #[serde(default = "default_file_mode")]
    pub mode: u32,
}

#[allow(dead_code)]
fn default_file_mode() -> u32 {
    0o644
}

/// Request to move/rename files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoveFileRequest {
    pub src: String,
    pub dest: String,
}

/// Request to search files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchFilesRequest {
    pub pattern: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Session for persistent shell sessions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct Session {
    pub session_id: Uuid,
    pub sandbox_id: Uuid,
    pub created_at: DateTime<Utc>,
}

/// Create session request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct CreateSessionRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// Run command in session request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct RunInSessionRequest {
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}

/// System metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemMetrics {
    pub cpu_count: u32,
    pub cpu_used_pct: f64,
    pub mem_total_mib: f64,
    pub mem_used_mib: f64,
    pub sandbox_count: usize,
    pub timestamp: i64,
}

/// Health check response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub uptime_secs: u64,
    pub sandbox_count: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_state_display() {
        assert_eq!(SandboxState::Pending.to_string(), "pending");
        assert_eq!(SandboxState::Running.to_string(), "running");
        assert_eq!(SandboxState::Paused.to_string(), "paused");
        assert_eq!(SandboxState::Terminated.to_string(), "terminated");
        assert_eq!(SandboxState::Failed.to_string(), "failed");
    }

    #[test]
    fn test_valid_transitions() {
        assert!(SandboxState::Pending.can_transition_to(SandboxState::Running));
        assert!(SandboxState::Running.can_transition_to(SandboxState::Pausing));
        assert!(SandboxState::Running.can_transition_to(SandboxState::Stopping));
        assert!(SandboxState::Pausing.can_transition_to(SandboxState::Paused));
        assert!(SandboxState::Paused.can_transition_to(SandboxState::Running));
        assert!(SandboxState::Stopping.can_transition_to(SandboxState::Terminated));
    }

    #[test]
    fn test_invalid_transitions() {
        assert!(!SandboxState::Pending.can_transition_to(SandboxState::Paused));
        assert!(!SandboxState::Terminated.can_transition_to(SandboxState::Running));
        assert!(!SandboxState::Failed.can_transition_to(SandboxState::Running));
        assert!(!SandboxState::Paused.can_transition_to(SandboxState::Terminated));
    }

    #[test]
    fn test_any_state_can_fail() {
        for state in [
            SandboxState::Pending,
            SandboxState::Running,
            SandboxState::Pausing,
            SandboxState::Paused,
            SandboxState::Stopping,
        ] {
            assert!(state.can_transition_to(SandboxState::Failed));
        }
    }

    #[test]
    fn test_terminal_states() {
        assert!(SandboxState::Terminated.is_terminal());
        assert!(SandboxState::Failed.is_terminal());
        assert!(!SandboxState::Running.is_terminal());
        assert!(!SandboxState::Pending.is_terminal());
    }

    #[test]
    fn test_executable_states() {
        assert!(SandboxState::Running.is_executable());
        assert!(!SandboxState::Pending.is_executable());
        assert!(!SandboxState::Paused.is_executable());
        assert!(!SandboxState::Terminated.is_executable());
    }

    #[test]
    fn test_state_serialization() {
        let state = SandboxState::Running;
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(json, "\"running\"");
    }

    #[test]
    fn test_state_deserialization() {
        let state: SandboxState = serde_json::from_str("\"paused\"").unwrap();
        assert_eq!(state, SandboxState::Paused);
    }

    #[test]
    fn test_create_sandbox_request_defaults() {
        let json = r#"{"command": "echo hello"}"#;
        let req: CreateSandboxRequest = serde_json::from_str(json).unwrap();
        assert!(req.entrypoint.is_empty());
        assert!(req.env.is_empty());
        assert!(req.metadata.is_empty());
    }

    #[test]
    fn test_create_sandbox_request_full() {
        let json = r#"{
            "entrypoint": ["python3", "-c", "print('hello')"],
            "timeout": 300,
            "env": {"FOO": "bar"},
            "metadata": {"project": "test"},
            "resource_limits": {"cpu": "500m", "memory": "256Mi"}
        }"#;
        let req: CreateSandboxRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.entrypoint.len(), 3);
        assert_eq!(req.timeout, Some(300));
        assert_eq!(req.env.get("FOO").unwrap(), "bar");
        assert_eq!(req.resource_limits.cpu, Some("500m".to_string()));
    }

    #[test]
    fn test_sandbox_status_serialization() {
        let status = SandboxStatus {
            state: SandboxState::Running,
            reason: None,
            message: Some("sandbox is running".to_string()),
            last_transition_at: Utc::now(),
        };
        let json = serde_json::to_string(&status).unwrap();
        assert!(json.contains("\"running\""));
        assert!(json.contains("sandbox is running"));
        assert!(!json.contains("reason"));
    }

    #[test]
    fn test_code_language_display() {
        assert_eq!(CodeLanguage::Python.to_string(), "python");
        assert_eq!(CodeLanguage::Node.to_string(), "node");
        assert_eq!(CodeLanguage::Shell.to_string(), "shell");
    }

    #[test]
    fn test_run_command_request() {
        let json = r#"{
            "command": "ls -la",
            "cwd": "/tmp",
            "background": false,
            "timeout": 30
        }"#;
        let req: RunCommandRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.command, "ls -la");
        assert_eq!(req.cwd, Some("/tmp".to_string()));
        assert!(!req.background);
        assert_eq!(req.timeout, Some(30));
    }

    #[test]
    fn test_stream_event_serialization() {
        let event = StreamEvent {
            event_type: StreamEventType::Stdout,
            text: Some("hello world\n".to_string()),
            exit_code: None,
            error: None,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("\"stdout\""));
        assert!(json.contains("hello world"));
    }

    #[test]
    fn test_file_info() {
        let info = FileInfo {
            path: "/sandbox/test.txt".to_string(),
            size: 1024,
            is_dir: false,
            modified_at: Utc::now(),
            created_at: Utc::now(),
            mode: Some(0o644),
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.contains("test.txt"));
    }

    #[test]
    fn test_health_response() {
        let health = HealthResponse {
            status: "ok".to_string(),
            version: "1.0.0".to_string(),
            uptime_secs: 3600,
            sandbox_count: 5,
        };
        let json = serde_json::to_string(&health).unwrap();
        assert!(json.contains("\"ok\""));
        assert!(json.contains("1.0.0"));
    }

    #[test]
    fn test_metrics() {
        let metrics = SystemMetrics {
            cpu_count: 8,
            cpu_used_pct: 45.5,
            mem_total_mib: 16384.0,
            mem_used_mib: 8192.0,
            sandbox_count: 3,
            timestamp: 1234567890,
        };
        let json = serde_json::to_string(&metrics).unwrap();
        assert!(json.contains("45.5"));
    }

    #[test]
    fn test_list_sandboxes_query_defaults() {
        let query = ListSandboxesQuery::default();
        assert_eq!(query.limit, 0); // serde default for usize
        assert_eq!(query.offset, 0);
        assert!(query.state.is_none());
    }

    #[test]
    fn test_renew_expiration_request() {
        let json = r#"{"timeout": 600}"#;
        let req: RenewExpirationRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.timeout, 600);
    }

    #[test]
    fn test_create_sandbox_response_from_sandbox() {
        let now = Utc::now();
        let sandbox = Sandbox {
            id: Uuid::new_v4(),
            status: SandboxStatus {
                state: SandboxState::Running,
                reason: None,
                message: None,
                last_transition_at: now,
            },
            metadata: HashMap::new(),
            env: HashMap::new(),
            resource_limits: ResourceLimits::default(),
            entrypoint: vec!["echo".to_string()],
            created_at: now,
            updated_at: now,
            expires_at: None,
            work_dir: PathBuf::new(),
        };
        let response = CreateSandboxResponse::from(&sandbox);
        assert_eq!(response.id, sandbox.id);
        assert_eq!(response.status.state, SandboxState::Running);
    }

    #[test]
    fn test_pausing_state_display() {
        assert_eq!(SandboxState::Pausing.to_string(), "pausing");
        assert_eq!(SandboxState::Stopping.to_string(), "stopping");
    }

    #[test]
    fn test_stopping_transitions() {
        assert!(SandboxState::Stopping.can_transition_to(SandboxState::Terminated));
        assert!(!SandboxState::Stopping.can_transition_to(SandboxState::Running));
        assert!(SandboxState::Stopping.can_transition_to(SandboxState::Failed));
    }

    #[test]
    fn test_pausing_transitions() {
        assert!(SandboxState::Pausing.can_transition_to(SandboxState::Paused));
        assert!(!SandboxState::Pausing.can_transition_to(SandboxState::Running));
    }

    #[test]
    fn test_failed_is_not_executable() {
        assert!(!SandboxState::Failed.is_executable());
        assert!(!SandboxState::Terminated.is_executable());
        assert!(!SandboxState::Stopping.is_executable());
    }

    #[test]
    fn test_resource_limits_default() {
        let limits = ResourceLimits::default();
        assert!(limits.cpu.is_none());
        assert!(limits.memory.is_none());
    }

    #[test]
    fn test_resource_limits_serialization() {
        let limits = ResourceLimits {
            cpu: Some("500m".to_string()),
            memory: Some("256Mi".to_string()),
        };
        let json = serde_json::to_string(&limits).unwrap();
        assert!(json.contains("500m"));
        assert!(json.contains("256Mi"));
    }

    #[test]
    fn test_code_language_serialization() {
        let lang = CodeLanguage::Python;
        let json = serde_json::to_string(&lang).unwrap();
        assert_eq!(json, "\"python\"");
    }

    #[test]
    fn test_code_language_deserialization() {
        let lang: CodeLanguage = serde_json::from_str("\"node\"").unwrap();
        assert_eq!(lang, CodeLanguage::Node);
    }

    #[test]
    fn test_code_result_serialization() {
        let result = CodeResult {
            stdout: "output".to_string(),
            stderr: "".to_string(),
            exit_code: 0,
            result: Some("42".to_string()),
            execution_time_ms: 150,
        };
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("\"output\""));
        assert!(json.contains("150"));
    }

    #[test]
    fn test_stream_event_error() {
        let event = StreamEvent {
            event_type: StreamEventType::Error,
            text: None,
            exit_code: None,
            error: Some("command failed".to_string()),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("error"));
        assert!(json.contains("command failed"));
    }

    #[test]
    fn test_stream_event_execution_complete() {
        let event = StreamEvent {
            event_type: StreamEventType::ExecutionComplete,
            text: None,
            exit_code: Some(0),
            error: None,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("execution_complete"));
    }

    #[test]
    fn test_run_code_request_deserialization() {
        let json = r#"{
            "code": "print('hello')",
            "language": "python",
            "timeout": 30
        }"#;
        let req: RunCodeRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.code, "print('hello')");
        assert_eq!(req.language, CodeLanguage::Python);
        assert_eq!(req.timeout, Some(30));
        assert!(req.context_id.is_none());
    }

    #[test]
    fn test_move_file_request() {
        let json = r#"{"src": "old.txt", "dest": "new.txt"}"#;
        let req: MoveFileRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.src, "old.txt");
        assert_eq!(req.dest, "new.txt");
    }

    #[test]
    fn test_search_files_request() {
        let json = r#"{"pattern": "*.txt", "path": "workspace"}"#;
        let req: SearchFilesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.pattern, "*.txt");
        assert_eq!(req.path, Some("workspace".to_string()));
    }

    #[test]
    fn test_search_files_request_no_path() {
        let json = r#"{"pattern": "*.rs"}"#;
        let req: SearchFilesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.pattern, "*.rs");
        assert!(req.path.is_none());
    }

    #[test]
    fn test_command_result_serialization() {
        let result = CommandResult {
            id: Uuid::new_v4(),
            exit_code: 0,
            stdout: "output".to_string(),
            stderr: "".to_string(),
            started_at: Utc::now(),
            finished_at: Utc::now(),
        };
        let json = serde_json::to_string(&result).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["exit_code"], 0);
        assert_eq!(parsed["stdout"], "output");
    }

    #[test]
    fn test_file_info_directory() {
        let info = FileInfo {
            path: "workspace".to_string(),
            size: 0,
            is_dir: true,
            modified_at: Utc::now(),
            created_at: Utc::now(),
            mode: None,
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(!json.contains("mode"));
        assert!(json.contains("true"));
    }

    #[test]
    fn test_run_command_request_minimal() {
        let json = r#"{"command": "ls"}"#;
        let req: RunCommandRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.command, "ls");
        assert!(!req.background);
        assert!(req.cwd.is_none());
        assert!(req.timeout.is_none());
        assert!(req.envs.is_empty());
    }

    #[test]
    fn test_sandbox_serialization_round_trip() {
        let now = Utc::now();
        let sandbox = Sandbox {
            id: Uuid::new_v4(),
            status: SandboxStatus {
                state: SandboxState::Paused,
                reason: Some("user requested".to_string()),
                message: Some("sandbox paused by user".to_string()),
                last_transition_at: now,
            },
            metadata: {
                let mut m = HashMap::new();
                m.insert("project".to_string(), "test".to_string());
                m
            },
            env: HashMap::new(),
            resource_limits: ResourceLimits {
                cpu: Some("1000m".to_string()),
                memory: None,
            },
            entrypoint: vec!["python3".to_string(), "-c".to_string()],
            created_at: now,
            updated_at: now,
            expires_at: Some(now),
            work_dir: PathBuf::new(),
        };

        let json = serde_json::to_string(&sandbox).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["status"]["state"], "paused");
        assert_eq!(parsed["metadata"]["project"], "test");
    }
}
