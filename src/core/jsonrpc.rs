//! JSON-RPC 2.0 request/response correlator.
//!
//! Matches outbound requests (by `id`) with inbound responses so the
//! proxy can compute `duration_ms`, detect errors, and attribute
//! `tool_name` to each completed call. Phase 2 implementation.

use crate::models::PendingCall;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Thread-safe map of in-flight JSON-RPC calls keyed by their `id`.
/// Uses `Arc<Mutex<...>>` so the correlator can be cheaply cloned
/// into async tasks.
#[derive(Debug, Clone, Default)]
pub struct JsonRpcCorrelator {
    inner: Arc<Mutex<HashMap<String, PendingCall>>>,
}

impl JsonRpcCorrelator {
    /// Create a new empty correlator.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Register a new outbound call.
    pub fn register(&self, id: String, call: PendingCall) {
        self.inner.lock().unwrap().insert(id, call);
    }

    /// Remove and return the pending call matching `id`, if any.
    pub fn match_response(&self, id: &str) -> Option<PendingCall> {
        self.inner.lock().unwrap().remove(id)
    }

    /// Number of in-flight calls.
    pub fn pending_count(&self) -> usize {
        self.inner.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn register_and_match() {
        let c = JsonRpcCorrelator::new();
        c.register(
            "1".to_string(),
            PendingCall {
                started_at: Instant::now(),
                method: "tools/list".to_string(),
                tool_name: None,
                req_bytes: 10,
                req_tokens: 3,
                req_preview: None,
            },
        );
        assert_eq!(c.pending_count(), 1);

        let popped = c.match_response("1");
        assert!(popped.is_some());
        assert_eq!(popped.unwrap().method, "tools/list");

        // Already consumed
        assert!(c.match_response("1").is_none());
        assert_eq!(c.pending_count(), 0);
    }

    #[test]
    fn match_unknown_id_returns_none() {
        let c = JsonRpcCorrelator::new();
        assert!(c.match_response("nope").is_none());
    }

    #[test]
    fn correlator_is_cloneable() {
        let c1 = JsonRpcCorrelator::new();
        c1.register("1".to_string(), PendingCall::default());
        let c2 = c1.clone();
        assert_eq!(c2.pending_count(), 1);
        assert!(c2.match_response("1").is_some());
    }
}
