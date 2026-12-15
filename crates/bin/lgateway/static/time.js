/**
 * LGateway Genesis Time (`static/time.js`)
 * Mirrors `crates/lib/time/src/lib.rs` using BigInt for exact 64-bit micromark math.
 *
 * Units:
 *   1 Turn      = 1 sidereal day (86,164,090.5308 ms) = 1,000,000,000 micromarks
 *   1 Mark      = 1/1,000th Turn                       = 1,000,000 micromarks
 *   1 SubMark   = 1/1,000,000th Turn                   = 1,000 micromarks
 *   1 MicroMark = 1/1,000,000,000th Turn
 *   1 Luna      = 28 Turns
 *   1 Sol       = 13 Luna + 1 Turn = 365 Turns
 *
 * Format: GT[Sol.LL.TT@MMM.SSS.UUU]
 */
(function (global) {
  const MICROMARKS_PER_SUBMARK = 1000n;
  const MICROMARKS_PER_MARK = 1000000n;
  const MICROMARKS_PER_TURN = 1000000000n;
  const TURNS_PER_LUNA = 28n;
  const TURNS_PER_SOL = 365n; // 13 * 28 + 1

  const SIDEREAL_NUMERATOR = 10000000000000n;
  const SIDEREAL_DENOMINATOR = 861640905308n;

  let genesisEpochMs = 0;
  try {
    const saved = Number(localStorage.getItem("lg_genesis_ms") || 0);
    if (Number.isFinite(saved) && saved > 0) genesisEpochMs = Math.trunc(saved);
  } catch (_) {}

  function setGenesisMs(ms) {
    const n = Number(ms);
    if (Number.isFinite(n) && n > 0) {
      genesisEpochMs = Math.trunc(n);
      try { localStorage.setItem("lg_genesis_ms", String(genesisEpochMs)); } catch (_) {}
    }
  }

  function getGenesisMs() {
    return genesisEpochMs;
  }

  function toBigInt(val) {
    if (typeof val === "bigint") return val < 0n ? 0n : val;
    if (typeof val === "number") {
      if (!Number.isFinite(val) || val < 0) return 0n;
      return BigInt(Math.trunc(val));
    }
    if (typeof val === "string" && /^\d+$/.test(val.trim())) {
      return BigInt(val.trim());
    }
    return 0n;
  }

  function pad(n, width) {
    return n.toString().padStart(width, "0");
  }

  function formatGT(micromarks) {
    const t = toBigInt(micromarks);
    const totalTurns = t / MICROMARKS_PER_TURN;
    const rem = t % MICROMARKS_PER_TURN;

    const mark = rem / MICROMARKS_PER_MARK;
    const submark = (rem % MICROMARKS_PER_MARK) / MICROMARKS_PER_SUBMARK;
    const micromark = rem % MICROMARKS_PER_SUBMARK;

    const sol = totalTurns / TURNS_PER_SOL;
    const solRem = totalTurns % TURNS_PER_SOL;
    const luna = solRem / TURNS_PER_LUNA;
    const turn = solRem % TURNS_PER_LUNA;

    return `GT[${sol.toString()}.${pad(luna, 2)}.${pad(turn, 2)}@${pad(mark, 3)}.${pad(submark, 3)}.${pad(micromark, 3)}]`;
  }


  function formatGTShort(micromarks) {
    const t = toBigInt(micromarks);
    const totalTurns = t / MICROMARKS_PER_TURN;
    const rem = t % MICROMARKS_PER_TURN;

    const mark = rem / MICROMARKS_PER_MARK;

    const sol = totalTurns / TURNS_PER_SOL;
    const solRem = totalTurns % TURNS_PER_SOL;
    const luna = solRem / TURNS_PER_LUNA;
    const turn = solRem % TURNS_PER_LUNA;

    return `GT[${sol.toString()}.${pad(luna, 2)}.${pad(turn, 2)}@${pad(mark, 3)}]`;
  }

  function msToMicromarks(unixMs, epochMs = genesisEpochMs) {
    const delta = Math.trunc(Number(unixMs)) - Math.trunc(Number(epochMs || 0));
    if (!Number.isFinite(delta) || delta <= 0) return 0;
    return Number((BigInt(delta) * SIDEREAL_NUMERATOR) / SIDEREAL_DENOMINATOR);
  }

  function micromarksToMs(micromarks, epochMs = genesisEpochMs) {
    const t = toBigInt(micromarks);
    const deltaMs = (t * SIDEREAL_DENOMINATOR) / SIDEREAL_NUMERATOR;
    return Math.trunc(Number(epochMs || 0)) + Number(deltaMs);
  }


  function formatGTHover(micromarks) {
    if (!genesisEpochMs) return "Genesis time unknown (open root scope to sync)";
    const d = new Date(micromarksToMs(micromarks, genesisEpochMs));
    if (Number.isNaN(d.getTime())) return formatGT(micromarks);
    return d.toLocaleString();
  }

  global.LGatewayTime = {
    setGenesisMs,
    getGenesisMs,
    formatGT,
    formatGTShort,
    formatGTHover,
    msToMicromarks,
    micromarksToMs,
  };
})(window);
