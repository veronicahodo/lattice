use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use iroh::PublicKey;
use tokio::sync::RwLock;

const EWMA_ALPHA: f64 = 0.25;
const CIRCUIT_BREAKER_THRESHOLD: u32 = 3;
const CIRCUIT_BASE_BACKOFF_SECS: u64 = 5;
const CIRCUIT_MAX_BACKOFF_SECS: u64 = 60;

#[derive(Debug, Clone)]
struct UsherHealth {
    ewma_ms: f64,
    in_flight: usize,
    consecutive_failures: u32,
    open_until: Option<Instant>,
}

impl Default for UsherHealth {
    fn default() -> Self {
        Self {
            ewma_ms: 25.0,
            in_flight: 0,
            consecutive_failures: 0,
            open_until: None,
        }
    }
}

impl UsherHealth {
    fn is_healthy(&self, now: Instant) -> bool {
        self.open_until.is_none_or(|until| now >= until)
    }

    fn score(&self) -> f64 {
        self.ewma_ms * (1.0 + 0.5 * self.in_flight as f64)
    }
}

/// Adaptive client-side usher pool with EWMA latency scoring, Power-of-Two-Choices
/// selection, and exponential-backoff circuit breaking.
#[derive(Clone, Default)]
pub struct UsherPool {
    stats: Arc<RwLock<HashMap<PublicKey, UsherHealth>>>,
    scope_ushers: Arc<RwLock<HashMap<String, Vec<PublicKey>>>>,
}

impl UsherPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all known usher endpoint IDs across scopes and stats, starting with `fallback`.
    pub async fn known_ushers(&self, fallback: PublicKey) -> Vec<PublicKey> {
        let mut out = vec![fallback];
        {
            let map = self.scope_ushers.read().await;
            for list in map.values() {
                for pk in list {
                    if !out.contains(pk) {
                        out.push(*pk);
                    }
                }
            }
        }
        {
            let stats = self.stats.read().await;
            for pk in stats.keys() {
                if !out.contains(pk) {
                    out.push(*pk);
                }
            }
        }
        out
    }

    /// Updates the known usher list for `scope`.
    pub async fn set_scope_ushers(&self, scope: &str, ushers: Vec<PublicKey>) {
        if ushers.is_empty() {
            return;
        }
        self.scope_ushers
            .write()
            .await
            .insert(scope.to_string(), ushers);
    }

    /// Returns candidate ushers for `scope`, always ensuring `fallback` is included.
    pub async fn candidates_for(&self, scope: &str, fallback: PublicKey) -> Vec<PublicKey> {
        let mut out = self
            .scope_ushers
            .read()
            .await
            .get(scope)
            .cloned()
            .unwrap_or_default();
        if !out.contains(&fallback) {
            out.push(fallback);
        }
        out
    }

    /// Picks the best healthy usher from `candidates` using Power-of-Two-Choices over EWMA score,
    /// falling back to the least-unhealthy candidate if all circuits are open.
    pub async fn pick(&self, candidates: &[PublicKey], fallback: PublicKey) -> PublicKey {
        if candidates.is_empty() {
            return fallback;
        }
        if candidates.len() == 1 {
            return candidates[0];
        }

        let now = Instant::now();
        let mut guard = self.stats.write().await;

        let healthy: Vec<(PublicKey, f64)> = candidates
            .iter()
            .filter_map(|pk| {
                let h = guard.entry(*pk).or_default();
                h.is_healthy(now).then(|| (*pk, h.score()))
            })
            .collect();

        let chosen = if healthy.len() >= 2 {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(0);
            let i = seed % healthy.len();
            let mut j = seed.wrapping_mul(2654435761) % healthy.len();
            if j == i {
                j = (i + 1) % healthy.len();
            }
            if healthy[i].1 <= healthy[j].1 {
                healthy[i].0
            } else {
                healthy[j].0
            }
        } else if let Some((pk, _)) = healthy.first() {
            *pk
        } else {
            // All circuits open: pick the one whose backoff expires soonest
            candidates
                .iter()
                .min_by_key(|pk| guard.get(*pk).and_then(|h| h.open_until))
                .copied()
                .unwrap_or(fallback)
        };

        if let Some(h) = guard.get_mut(&chosen) {
            h.in_flight = h.in_flight.saturating_add(1);
        }
        chosen
    }

    /// Convenience helper combining `candidates_for` + `pick`.
    pub async fn pick_for_scope(&self, scope: &str, fallback: PublicKey) -> PublicKey {
        let cands = self.candidates_for(scope, fallback).await;
        self.pick(&cands, fallback).await
    }

    pub async fn record_success(&self, pk: &PublicKey, latency: Duration) {
        let ms = latency.as_secs_f64() * 1000.0;
        let mut guard = self.stats.write().await;
        let h = guard.entry(*pk).or_default();
        h.in_flight = h.in_flight.saturating_sub(1);
        h.consecutive_failures = 0;
        h.open_until = None;
        h.ewma_ms = (1.0 - EWMA_ALPHA) * h.ewma_ms + EWMA_ALPHA * ms.max(0.5);
    }

    pub async fn record_failure(&self, pk: &PublicKey) {
        let mut guard = self.stats.write().await;
        let h = guard.entry(*pk).or_default();
        h.in_flight = h.in_flight.saturating_sub(1);
        h.consecutive_failures = h.consecutive_failures.saturating_add(1);
        if h.consecutive_failures >= CIRCUIT_BREAKER_THRESHOLD {
            let exp = (h.consecutive_failures - CIRCUIT_BREAKER_THRESHOLD).min(4);
            let secs = (CIRCUIT_BASE_BACKOFF_SECS << exp).min(CIRCUIT_MAX_BACKOFF_SECS);
            h.open_until = Some(Instant::now() + Duration::from_secs(secs));
        }
    }
}
