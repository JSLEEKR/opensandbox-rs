use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

/// Top-level server configuration loaded from TOML.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_server")]
    pub server: ServerConfig,

    #[serde(default)]
    pub sandbox: SandboxConfig,

    #[serde(default)]
    pub interpreter: InterpreterConfig,

    #[serde(default)]
    pub auth: AuthConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,

    #[serde(default = "default_port")]
    pub port: u16,

    #[serde(default = "default_log_level")]
    pub log_level: String,

    #[serde(default = "default_log_format")]
    pub log_format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxConfig {
    /// Base directory for sandbox working directories.
    #[serde(default = "default_sandbox_base_dir")]
    pub base_dir: PathBuf,

    /// Default timeout in seconds for new sandboxes (0 = no timeout).
    #[serde(default = "default_timeout")]
    pub default_timeout_secs: u64,

    /// Maximum number of concurrent sandboxes.
    #[serde(default = "default_max_sandboxes")]
    pub max_sandboxes: usize,

    /// Default resource limits.
    #[serde(default)]
    pub resource_limits: ResourceLimitsConfig,

    /// Maximum command execution time in seconds.
    #[serde(default = "default_command_timeout")]
    pub command_timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceLimitsConfig {
    /// Max CPU percentage per sandbox (0 = unlimited).
    #[serde(default)]
    pub max_cpu_percent: u32,

    /// Max memory in MiB per sandbox (0 = unlimited).
    #[serde(default)]
    pub max_memory_mib: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterpreterConfig {
    /// Path to Python binary.
    #[serde(default = "default_python")]
    pub python_path: String,

    /// Path to Node.js binary.
    #[serde(default = "default_node")]
    pub node_path: String,

    /// Path to shell binary.
    #[serde(default = "default_shell")]
    pub shell_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Enable API key authentication.
    #[serde(default)]
    pub enabled: bool,

    /// API key (if auth is enabled).
    #[serde(default)]
    pub api_key: String,
}

// Default functions
fn default_server() -> ServerConfig {
    ServerConfig {
        host: default_host(),
        port: default_port(),
        log_level: default_log_level(),
        log_format: default_log_format(),
    }
}

fn default_host() -> String {
    "0.0.0.0".to_string()
}

fn default_port() -> u16 {
    8080
}

fn default_log_level() -> String {
    "info".to_string()
}

fn default_log_format() -> String {
    "text".to_string()
}

fn default_sandbox_base_dir() -> PathBuf {
    std::env::temp_dir().join("opensandbox")
}

fn default_timeout() -> u64 {
    600
}

fn default_max_sandboxes() -> usize {
    100
}

fn default_command_timeout() -> u64 {
    300
}

fn default_python() -> String {
    "python3".to_string()
}

fn default_node() -> String {
    "node".to_string()
}

fn default_shell() -> String {
    if cfg!(windows) {
        "cmd".to_string()
    } else {
        "/bin/sh".to_string()
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: default_server(),
            sandbox: SandboxConfig::default(),
            interpreter: InterpreterConfig::default(),
            auth: AuthConfig::default(),
        }
    }
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            base_dir: default_sandbox_base_dir(),
            default_timeout_secs: default_timeout(),
            max_sandboxes: default_max_sandboxes(),
            resource_limits: ResourceLimitsConfig::default(),
            command_timeout_secs: default_command_timeout(),
        }
    }
}

impl Default for ResourceLimitsConfig {
    fn default() -> Self {
        Self {
            max_cpu_percent: 0,
            max_memory_mib: 0,
        }
    }
}

impl Default for InterpreterConfig {
    fn default() -> Self {
        Self {
            python_path: default_python(),
            node_path: default_node(),
            shell_path: default_shell(),
        }
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            api_key: String::new(),
        }
    }
}

impl Config {
    /// Load configuration from a TOML file. Falls back to defaults if file is missing.
    pub fn load(path: &Path) -> AppResult<Self> {
        if !path.exists() {
            tracing::info!("Config file not found at {:?}, using defaults", path);
            return Ok(Self::default());
        }

        let content = std::fs::read_to_string(path).map_err(|e| {
            AppError::ConfigError(format!("failed to read config file {:?}: {}", path, e))
        })?;

        let config: Config = toml::from_str(&content).map_err(|e| {
            AppError::ConfigError(format!("failed to parse config file {:?}: {}", path, e))
        })?;

        Ok(config)
    }

    /// Load from environment variable OPENSANDBOX_CONFIG_PATH, or default path.
    pub fn load_from_env() -> AppResult<Self> {
        let path = std::env::var("OPENSANDBOX_CONFIG_PATH")
            .unwrap_or_else(|_| "opensandbox.toml".to_string());
        Self::load(Path::new(&path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.server.host, "0.0.0.0");
        assert_eq!(config.server.port, 8080);
        assert_eq!(config.sandbox.default_timeout_secs, 600);
        assert_eq!(config.sandbox.max_sandboxes, 100);
        assert!(!config.auth.enabled);
    }

    #[test]
    fn test_parse_minimal_toml() {
        let toml_str = r#"
[server]
port = 9090
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.server.port, 9090);
        assert_eq!(config.server.host, "0.0.0.0");
    }

    #[test]
    fn test_parse_full_toml() {
        let toml_str = r#"
[server]
host = "127.0.0.1"
port = 3000
log_level = "debug"
log_format = "json"

[sandbox]
base_dir = "/tmp/test-sandbox"
default_timeout_secs = 120
max_sandboxes = 50
command_timeout_secs = 60

[sandbox.resource_limits]
max_cpu_percent = 80
max_memory_mib = 1024

[interpreter]
python_path = "/usr/bin/python3"
node_path = "/usr/bin/node"
shell_path = "/bin/bash"

[auth]
enabled = true
api_key = "test-key-123"
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.server.host, "127.0.0.1");
        assert_eq!(config.server.port, 3000);
        assert_eq!(config.sandbox.default_timeout_secs, 120);
        assert_eq!(config.sandbox.max_sandboxes, 50);
        assert_eq!(config.sandbox.resource_limits.max_cpu_percent, 80);
        assert_eq!(config.sandbox.resource_limits.max_memory_mib, 1024);
        assert!(config.auth.enabled);
        assert_eq!(config.auth.api_key, "test-key-123");
    }

    #[test]
    fn test_load_missing_file() {
        let config = Config::load(Path::new("/nonexistent/path.toml")).unwrap();
        assert_eq!(config.server.port, 8080);
    }

    #[test]
    fn test_default_shell_platform() {
        let shell = default_shell();
        if cfg!(windows) {
            assert_eq!(shell, "cmd");
        } else {
            assert_eq!(shell, "/bin/sh");
        }
    }

    #[test]
    fn test_serialize_config() {
        let config = Config::default();
        let serialized = toml::to_string(&config).unwrap();
        assert!(serialized.contains("[server]"));
        assert!(serialized.contains("port"));
    }

    #[test]
    fn test_load_valid_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let config_path = tmp.path().join("test.toml");
        std::fs::write(
            &config_path,
            r#"
[server]
port = 3333
"#,
        )
        .unwrap();
        let config = Config::load(&config_path).unwrap();
        assert_eq!(config.server.port, 3333);
    }

    #[test]
    fn test_interpreter_defaults() {
        let interp = InterpreterConfig::default();
        if cfg!(windows) {
            assert_eq!(interp.shell_path, "cmd");
        } else {
            assert_eq!(interp.shell_path, "/bin/sh");
        }
        assert_eq!(interp.node_path, "node");
    }

    #[test]
    fn test_resource_limits_default() {
        let limits = ResourceLimitsConfig::default();
        assert_eq!(limits.max_cpu_percent, 0);
        assert_eq!(limits.max_memory_mib, 0);
    }
}
