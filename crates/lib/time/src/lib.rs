use std::sync::OnceLock;

/// The Global Reference Epoch (Unix MS)
static GLOBAL_ZERO_MS: OnceLock<i64> = OnceLock::new();

/// Numerator/denominator derived from the exact sidereal day (86,164,090.5308 ms)
/// scaled by 10^4 so integer division yields 1,000,000,000 micromarks per Turn:
/// (delta_ms * 10^13) / 861,640,905,308.
const SIDEREAL_SCALE_NUMERATOR: u128 = 10_000_000_000_000;
const SIDEREAL_SCALE_DENOMINATOR: u128 = 861_640_905_308;

pub fn set_global_genesis(ms: i64) -> Result<(), i64> {
    GLOBAL_ZERO_MS.set(ms)
}

pub fn get_global_genesis() -> i64 {
    *GLOBAL_ZERO_MS.get().unwrap_or(&0)
}

pub trait MicroMarks {
    /// Returns the number of micromarks (1/1,000,000,000th of a turn)
    /// since the globally configured zero point.
    fn as_micromarks(&self) -> u64;
}

impl MicroMarks for i64 {
    fn as_micromarks(&self) -> u64 {
        let epoch = get_global_genesis();

        // Make sure we are moving forward from genesis
        if *self < epoch {
            return 0;
        }

        let delta_ms = (*self - epoch) as u128;

        // Formula: (delta_ms * 10^13) / 861,640,905,308
        // Yields exactly 1,000,000,000 micromarks per 86,164,090.5308 ms.
        let micromarks = (delta_ms * SIDEREAL_SCALE_NUMERATOR) / SIDEREAL_SCALE_DENOMINATOR;

        micromarks as u64
    }
}

pub fn get_current_time() -> u64 {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let time = time.as_micromarks();
    time
}

pub fn print_gt(time: &u64) -> String {
    // Periods:
    //  Micromarks: 1/1,000,000,000th of a Turn
    //  Submarks: 1/1,000,000th of a Turn
    //  Marks: 1/1,000th of a Turn
    //  Turn: 1 sidereal day
    //  Luna: 28 Turns
    //  Sol: 13 Luna + 1 Turn
    // GT Format: GT[Sol.Luna.Turn@Mark.Submark.Micromarks]
    // Constants for time conversion
    const MICROMARKS_PER_MARK: u64 = 1_000_000;
    const MICROMARKS_PER_SUBMARK: u64 = 1_000;
    const MICROMARKS_PER_TURN: u64 = 1_000_000_000;
    const TURNS_PER_LUNA: u64 = 28;
    const TURNS_PER_SOL: u64 = (13 * 28) + 1; // 365 Turns

    // Extract Turn and sub-turn fractions
    let total_turns = time / MICROMARKS_PER_TURN;
    let turn_remainder = time % MICROMARKS_PER_TURN;

    let mark = turn_remainder / MICROMARKS_PER_MARK;
    let submark = (turn_remainder % MICROMARKS_PER_MARK) / MICROMARKS_PER_SUBMARK;
    let micromarks = turn_remainder % MICROMARKS_PER_SUBMARK;

    // Extract Sol, Luna, and Turn
    let sol = total_turns / TURNS_PER_SOL;
    let sol_remainder = total_turns % TURNS_PER_SOL;
    let luna = sol_remainder / TURNS_PER_LUNA;
    let turn = sol_remainder % TURNS_PER_LUNA;

    // Format according to GT[Sol.Luna.Turn@Mark.Submark.Micromarks]
    format!(
        "GT[{}.{luna:02}.{turn:02}@{mark:03}.{submark:03}.{micromarks:03}]",
        sol
    )
}

/// External physics-aligned time source trait (e.g., stellar observation,
/// GNSS PPS/NMEA, or hardware atomic clock). Implement and pass to
/// `get_disciplined_time_ms` / `check_clock_drift_ms` when hardware is attached.
pub trait TimePulseSource {
    fn source_name(&self) -> &'static str;
    fn current_unix_ms(&self) -> Option<i64>;
}

/// Default local OS wall-clock pulse source.
pub struct SystemClockPulse;

impl TimePulseSource for SystemClockPulse {
    fn source_name(&self) -> &'static str {
        "system-clock"
    }

    fn current_unix_ms(&self) -> Option<i64> {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_millis() as i64)
    }
}

/// Stub GNSS fallback pulse source for future hardware / NMEA integration.
/// Currently returns `None` so callers fall back to `SystemClockPulse`.
pub struct GnssFallbackPulse;

impl TimePulseSource for GnssFallbackPulse {
    fn source_name(&self) -> &'static str {
        "gnss-fallback-stub"
    }

    fn current_unix_ms(&self) -> Option<i64> {
        None
    }
}

/// Returns Unix ms from `external` if available, otherwise falls back to
/// `SystemClockPulse`.
pub fn get_disciplined_time_ms(external: Option<&dyn TimePulseSource>) -> i64 {
    if let Some(src) = external
        && let Some(ms) = src.current_unix_ms()
    {
        return ms;
    }
    SystemClockPulse.current_unix_ms().unwrap_or(0)
}

/// Computes signed drift (in ms) between local `SystemClockPulse` and an
/// external `TimePulseSource`, returning `None` if the external stub is unattached.
pub fn check_clock_drift_ms(external: &dyn TimePulseSource) -> Option<i64> {
    let ext = external.current_unix_ms()?;
    let sys = SystemClockPulse.current_unix_ms()?;
    Some(sys - ext)
}
