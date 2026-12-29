//! The contract versions that judge a candidate always move together
//! (`docs/plans/gate-v2-v1.md` §4.4). A run config pins `gate` and
//! `randomEntry`; the versions of the records follow from them.
//! TypeScript twin: `src/services/judgeVersions.ts`.

use super::gate::{GATE_CONTRACT_VERSION, GATE_V2_CONTRACT_VERSION};
use super::random_entry::RANDOM_ENTRY_CONTRACT_VERSION;
use super::random_entry_v2::RANDOM_ENTRY_V2_CONTRACT_VERSION;

#[derive(Debug, Eq, PartialEq)]
pub struct JudgeVersions {
    pub gate: &'static str,
    pub random_entry: &'static str,
    pub benchmark_record: &'static str,
    pub validation_record: &'static str,
}

/// Runs recorded before 2026-12-23. They stay resumable and reproducible.
pub const JUDGE_V1: JudgeVersions = JudgeVersions {
    gate: GATE_CONTRACT_VERSION,
    random_entry: RANDOM_ENTRY_CONTRACT_VERSION,
    benchmark_record: "bench-record-v1",
    validation_record: "validation-record-v2",
};

/// Every new run.
pub const JUDGE_V2: JudgeVersions = JudgeVersions {
    gate: GATE_V2_CONTRACT_VERSION,
    random_entry: RANDOM_ENTRY_V2_CONTRACT_VERSION,
    benchmark_record: "bench-record-v2",
    validation_record: "validation-record-v3",
};

pub static JUDGES: [JudgeVersions; 2] = [JUDGE_V1, JUDGE_V2];
