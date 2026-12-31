use serde::{Deserialize, Serialize};

/// Structured success envelope matching Python CLI `ApiResult` JSON output.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SuccessEnvelope<T> {
    pub request_id: Option<String>,
    pub data: T,
}

impl<T> SuccessEnvelope<T> {
    pub fn new(data: T) -> Self {
        Self {
            request_id: None,
            data,
        }
    }
}

/// Structured error detail matching Python `ConfluaClientError.error`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDetail {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
}

impl ErrorDetail {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            http_status: None,
            outcome: None,
        }
    }
}

/// Structured error envelope matching Python CLI stderr JSON output.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorEnvelope {
    pub request_id: Option<String>,
    pub error: ErrorDetail,
}

impl ErrorEnvelope {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            request_id: None,
            error: ErrorDetail::new(code, message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_envelope_serializes_python_compatible_shape() {
        let env = ErrorEnvelope::new("migration_config_invalid", "bad url");
        let val = serde_json::to_value(&env).expect("serialize");
        assert_eq!(
            val,
            serde_json::json!({
                "requestId": null,
                "error": {
                    "code": "migration_config_invalid",
                    "message": "bad url"
                }
            })
        );
    }

    #[test]
    fn success_envelope_serializes_request_id_null() {
        let env =
            SuccessEnvelope::new(serde_json::json!({"backend": "sqlite", "status": "migrated"}));
        let val = serde_json::to_value(&env).expect("serialize");
        assert_eq!(
            val,
            serde_json::json!({
                "requestId": null,
                "data": {
                    "backend": "sqlite",
                    "status": "migrated"
                }
            })
        );
    }
}
