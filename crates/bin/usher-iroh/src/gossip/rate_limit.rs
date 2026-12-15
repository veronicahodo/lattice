use std::collections::{HashMap, VecDeque};

use lattice::Rhex;

use crate::config::ScopeRateLimitConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitBlock {
    pub scope: String,
    pub reason: String,
    pub cooldown_until: u64,
    pub remaining_micromarks: u64,
    pub avg_delta_micromarks: Option<u64>,
    pub consecutive_trips: u32,
    pub newly_tripped: bool,
}

#[derive(Debug, Clone)]
pub struct ScopeRateLimitStatus {
    pub scope: String,
    pub cooling_down: bool,
    pub remaining_micromarks: u64,
    pub last_avg_delta_micromarks: Option<u64>,
    pub consecutive_trips: u32,
    pub total_trips: u64,
}

#[derive(Debug, Clone)]
struct EffectivePolicy {
    enabled: bool,
    min_delta_micromarks: u64,
    sample_window: usize,
    max_records_per_sync: usize,
    cooldown_micromarks: u64,
    cooldown_backoff_multiplier: u32,
    max_cooldown_micromarks: u64,
}

#[derive(Debug, Default, Clone)]
struct ScopeWindowState {
    samples: VecDeque<(Option<[u8; 32]>, u64)>,
    cooldown_until: Option<u64>,
    consecutive_trips: u32,
    last_tripped_at: Option<u64>,
    last_avg_delta_micromarks: Option<u64>,
    total_trips: u64,
}

/// Tracks per-scope append velocity (`delta(context.at) / record`) and enforces
/// cooldowns when a scope exceeds configured thresholds so the node refuses to
/// sync runaway scopes until they cool down.
#[derive(Debug)]
pub struct ScopeRateLimiter {
    config: ScopeRateLimitConfig,
    scopes: HashMap<String, ScopeWindowState>,
}

impl ScopeRateLimiter {
    pub fn new(config: ScopeRateLimitConfig) -> Self {
        Self {
            config,
            scopes: HashMap::new(),
        }
    }

    fn effective_policy(&self, scope: &str) -> EffectivePolicy {
        let is_exempt = self.config.exempt_scopes.iter().any(|s| s == scope);
        if !self.config.enabled || is_exempt {
            return EffectivePolicy {
                enabled: false,
                min_delta_micromarks: self.config.min_delta_micromarks,
                sample_window: self.config.sample_window.max(2),
                max_records_per_sync: self.config.max_records_per_sync.max(1),
                cooldown_micromarks: self.config.cooldown_micromarks,
                cooldown_backoff_multiplier: self.config.cooldown_backoff_multiplier.max(1),
                max_cooldown_micromarks: self.config.max_cooldown_micromarks,
            };
        }

        let ov = self.config.per_scope.get(scope);
        let enabled = ov.and_then(|o| o.enabled).unwrap_or(self.config.enabled);
        let min_delta_micromarks = ov
            .and_then(|o| o.min_delta_micromarks)
            .unwrap_or(self.config.min_delta_micromarks);
        let sample_window = ov
            .and_then(|o| o.sample_window)
            .unwrap_or(self.config.sample_window)
            .max(2);
        let max_records_per_sync = ov
            .and_then(|o| o.max_records_per_sync)
            .unwrap_or(self.config.max_records_per_sync)
            .max(1);
        let cooldown_micromarks = ov
            .and_then(|o| o.cooldown_micromarks)
            .unwrap_or(self.config.cooldown_micromarks);

        EffectivePolicy {
            enabled,
            min_delta_micromarks,
            sample_window,
            max_records_per_sync,
            cooldown_micromarks,
            cooldown_backoff_multiplier: self.config.cooldown_backoff_multiplier.max(1),
            max_cooldown_micromarks: self
                .config
                .max_cooldown_micromarks
                .max(cooldown_micromarks),
        }
    }

    fn check_active_cooldown(
        scope: &str,
        state: &mut ScopeWindowState,
        policy: &EffectivePolicy,
        now: u64,
    ) -> Result<(), RateLimitBlock> {
        if let Some(until) = state.cooldown_until {
            if now < until {
                return Err(RateLimitBlock {
                    scope: scope.to_string(),
                    reason: format!(
                        "scope in cooldown ({} consecutive trip(s))",
                        state.consecutive_trips
                    ),
                    cooldown_until: until,
                    remaining_micromarks: until - now,
                    avg_delta_micromarks: state.last_avg_delta_micromarks,
                    consecutive_trips: state.consecutive_trips,
                    newly_tripped: false,
                });
            }
            // Cooldown expired: clear stale window so the scope gets a fresh sample.
            state.cooldown_until = None;
            state.samples.clear();
        }

        // Decay consecutive trip count after a full max-cooldown quiet period.
        if let Some(last_trip) = state.last_tripped_at
            && now.saturating_sub(last_trip) > policy.max_cooldown_micromarks
        {
            state.consecutive_trips = 0;
        }
        Ok(())
    }

    fn trip_scope(
        scope: &str,
        state: &mut ScopeWindowState,
        policy: &EffectivePolicy,
        now: u64,
        avg_delta_micromarks: Option<u64>,
        reason: String,
    ) -> RateLimitBlock {
        state.consecutive_trips = state.consecutive_trips.saturating_add(1);
        state.total_trips = state.total_trips.saturating_add(1);
        let exp = state.consecutive_trips.saturating_sub(1).min(10);
        let mult = (policy.cooldown_backoff_multiplier as u64).saturating_pow(exp);
        let duration = policy
            .cooldown_micromarks
            .saturating_mul(mult)
            .min(policy.max_cooldown_micromarks);
        let until = now.saturating_add(duration);

        state.cooldown_until = Some(until);
        state.last_tripped_at = Some(now);
        state.last_avg_delta_micromarks = avg_delta_micromarks;
        state.samples.clear();

        RateLimitBlock {
            scope: scope.to_string(),
            reason,
            cooldown_until: until,
            remaining_micromarks: duration,
            avg_delta_micromarks,
            consecutive_trips: state.consecutive_trips,
            newly_tripped: true,
        }
    }

    /// Checks whether `scope` is currently permitted to sync (not in cooldown).
    pub fn check_sync_allowed(&mut self, scope: &str, now: u64) -> Result<(), RateLimitBlock> {
        let policy = self.effective_policy(scope);
        if !policy.enabled {
            return Ok(());
        }
        let state = self.scopes.entry(scope.to_string()).or_default();
        Self::check_active_cooldown(scope, state, &policy, now)
    }

    /// Records a `HeadAnnouncement` timestamp and trips cooldown if the rolling
    /// `delta(at) / record` across `sample_window` announcements falls below
    /// `min_delta_micromarks`.
    pub fn record_announcement_and_check(
        &mut self,
        scope: &str,
        curr_hash: [u8; 32],
        at: u64,
        now: u64,
    ) -> Result<(), RateLimitBlock> {
        let policy = self.effective_policy(scope);
        if !policy.enabled {
            return Ok(());
        }
        let state = self.scopes.entry(scope.to_string()).or_default();
        Self::check_active_cooldown(scope, state, &policy, now)?;

        // Synthetic discovery announcements carry `at == 0`; skip velocity sampling for them.
        if at == 0 {
            return Ok(());
        }

        if state
            .samples
            .iter()
            .any(|(h, _)| h.as_ref() == Some(&curr_hash))
        {
            return Ok(());
        }

        state.samples.push_back((Some(curr_hash), at));
        while state.samples.len() > policy.sample_window {
            state.samples.pop_front();
        }

        if state.samples.len() >= policy.sample_window {
            let timestamps: Vec<u64> = state.samples.iter().map(|(_, ts)| *ts).collect();
            if let Some(avg_delta) = avg_delta_per_record(&timestamps)
                && avg_delta < policy.min_delta_micromarks
            {
                return Err(Self::trip_scope(
                    scope,
                    state,
                    &policy,
                    now,
                    Some(avg_delta),
                    format!(
                        "gossip append rate {avg_delta} µm/rec < threshold {} µm/rec over {} records",
                        policy.min_delta_micromarks,
                        timestamps.len()
                    ),
                ));
            }
        }

        Ok(())
    }

    /// Evaluates a fetched `Rhex` sync batch's `context.at` deltas and batch size.
    /// Trips cooldown and rejects the batch if it exceeds `max_records_per_sync`
    /// or its average `delta(context.at) / record` is below `min_delta_micromarks`.
    pub fn evaluate_batch_and_check(
        &mut self,
        scope: &str,
        records: &[Rhex],
        prev_at: Option<u64>,
        now: u64,
    ) -> Result<(), RateLimitBlock> {
        let policy = self.effective_policy(scope);
        if !policy.enabled || records.is_empty() {
            return Ok(());
        }
        let state = self.scopes.entry(scope.to_string()).or_default();
        Self::check_active_cooldown(scope, state, &policy, now)?;

        if records.len() > policy.max_records_per_sync {
            return Err(Self::trip_scope(
                scope,
                state,
                &policy,
                now,
                None,
                format!(
                    "sync batch of {} records exceeds max_records_per_sync ({})",
                    records.len(),
                    policy.max_records_per_sync
                ),
            ));
        }

        let mut timestamps: Vec<u64> = Vec::with_capacity(records.len() + 1);
        if let Some(p_at) = prev_at
            && p_at > 0
        {
            timestamps.push(p_at);
        }
        for r in records {
            if let Some(ctx) = &r.context {
                timestamps.push(ctx.at);
            }
        }

        if timestamps.len() >= policy.sample_window
            && let Some(avg_delta) = avg_delta_per_record(&timestamps)
            && avg_delta < policy.min_delta_micromarks
        {
            return Err(Self::trip_scope(
                scope,
                state,
                &policy,
                now,
                Some(avg_delta),
                format!(
                    "batch append rate {avg_delta} µm/rec < threshold {} µm/rec over {} samples",
                    policy.min_delta_micromarks,
                    timestamps.len()
                ),
            ));
        }

        Ok(())
    }

    pub fn status_snapshot(&self, now: u64) -> Vec<ScopeRateLimitStatus> {
        self.scopes
            .iter()
            .map(|(scope, st)| {
                let remaining = st
                    .cooldown_until
                    .filter(|&until| until > now)
                    .map(|until| until - now)
                    .unwrap_or(0);
                ScopeRateLimitStatus {
                    scope: scope.clone(),
                    cooling_down: remaining > 0,
                    remaining_micromarks: remaining,
                    last_avg_delta_micromarks: st.last_avg_delta_micromarks,
                    consecutive_trips: st.consecutive_trips,
                    total_trips: st.total_trips,
                }
            })
            .collect()
    }
}

fn avg_delta_per_record(timestamps: &[u64]) -> Option<u64> {
    if timestamps.len() < 2 {
        return None;
    }
    let first = *timestamps.first()?;
    let last = *timestamps.last()?;
    let transitions = (timestamps.len() - 1) as u64;
    Some(last.saturating_sub(first) / transitions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ScopeRateLimitOverride;
    use lattice::rhex::{context::RhexContext, intent::RhexIntent};

    fn make_rhex_at(at: u64) -> Rhex {
        let intent = RhexIntent::new();
        let ctx = RhexContext::new(at, None);
        Rhex::build_with(&intent, &Some(ctx), &vec![], &None)
    }

    #[test]
    fn allows_normal_append_rate() {
        let mut limiter = ScopeRateLimiter::new(ScopeRateLimitConfig::default());
        // 2_000 µm spacing (> 1_161 µm baseline) across 10 records should pass.
        let batch: Vec<Rhex> = (0..10).map(|i| make_rhex_at(10_000 + i * 2_000)).collect();
        assert!(limiter.evaluate_batch_and_check("lab", &batch, None, 30_000).is_ok());
    }

    #[test]
    fn trips_on_rapid_batch_and_cools_down() {
        let mut limiter = ScopeRateLimiter::new(ScopeRateLimitConfig::default());
        // 100 µm spacing (< 1_161 µm baseline) across 8 records should trip cooldown.
        let batch: Vec<Rhex> = (0..8).map(|i| make_rhex_at(10_000 + i * 100)).collect();
        let err = limiter
            .evaluate_batch_and_check("spam", &batch, None, 50_000)
            .expect_err("rapid batch should trip rate limit");
        assert!(err.newly_tripped);
        assert!(err.remaining_micromarks > 0);

        // Immediately checking again should still be blocked (and not re-trip).
        let blocked = limiter
            .check_sync_allowed("spam", 50_100)
            .expect_err("scope should stay in cooldown");
        assert!(!blocked.newly_tripped);

        // Once `now >= cooldown_until`, sync is allowed again.
        assert!(limiter.check_sync_allowed("spam", err.cooldown_until).is_ok());
    }

    #[test]
    fn trips_on_rapid_gossip_announcements() {
        let mut limiter = ScopeRateLimiter::new(ScopeRateLimitConfig::default());
        for i in 0..7u64 {
            let mut h = [0u8; 32];
            h[0] = i as u8;
            assert!(
                limiter
                    .record_announcement_and_check("chat", h, 100_000 + i * 50, 100_500)
                    .is_ok()
            );
        }
        // 8th rapid announcement completes `sample_window = 8` and trips cooldown.
        let err = limiter
            .record_announcement_and_check("chat", [99u8; 32], 100_350, 100_500)
            .expect_err("8th rapid announcement should trip");
        assert!(err.newly_tripped);
        assert_eq!(err.avg_delta_micromarks, Some(50));
    }

    #[test]
    fn respects_exempt_and_per_scope_overrides() {
        let mut cfg = ScopeRateLimitConfig::default();
        cfg.per_scope.insert(
            "highfreq".to_string(),
            ScopeRateLimitOverride {
                enabled: Some(true),
                min_delta_micromarks: Some(10),
                sample_window: None,
                max_records_per_sync: None,
                cooldown_micromarks: Some(5_000),
            },
        );
        let mut limiter = ScopeRateLimiter::new(cfg);

        // Root "" is exempt by default even at 0 delta.
        let zero_delta: Vec<Rhex> = (0..10).map(|_| make_rhex_at(10_000)).collect();
        assert!(limiter.evaluate_batch_and_check("", &zero_delta, None, 20_000).is_ok());

        // Overridden scope allows 50 µm spacing.
        let fast_ok: Vec<Rhex> = (0..8).map(|i| make_rhex_at(10_000 + i * 50)).collect();
        assert!(limiter.evaluate_batch_and_check("highfreq", &fast_ok, None, 20_000).is_ok());
    }

    #[test]
    fn applies_exponential_backoff_capped_at_max() {
        let mut cfg = ScopeRateLimitConfig::default();
        cfg.cooldown_micromarks = 1_000;
        cfg.cooldown_backoff_multiplier = 2;
        cfg.max_cooldown_micromarks = 3_000;
        let mut limiter = ScopeRateLimiter::new(cfg);

        let spam: Vec<Rhex> = (0..8).map(|i| make_rhex_at(10_000 + i * 10)).collect();
        let e1 = limiter.evaluate_batch_and_check("s", &spam, None, 20_000).unwrap_err();
        assert_eq!(e1.remaining_micromarks, 1_000);

        let e2 = limiter.evaluate_batch_and_check("s", &spam, None, 21_000).unwrap_err();
        assert_eq!(e2.remaining_micromarks, 2_000);

        let e3 = limiter.evaluate_batch_and_check("s", &spam, None, 23_000).unwrap_err();
        assert_eq!(e3.remaining_micromarks, 3_000);
    }
}
