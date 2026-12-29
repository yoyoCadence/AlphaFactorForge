import { describe, expect, it } from 'vitest';
import { DEFAULT_GATE_CONFIG } from './gate';
import { JUDGES } from './judgeVersions';
import { DEFAULT_SCORE_CONFIG } from './score';
import { defaultStrategy } from './strategy';
import { MAX_RANDOM_ENTRY_RUNS } from './randomEntry';
import {
  DISCOVERY_AXIS_KEYS,
  DISCOVERY_CONFIG_VERSION,
  DISCOVERY_CONFIG_VERSION_V2,
  DISCOVERY_CONFIG_VERSION_V3,
  DISCOVERY_CONTRACT_VERSIONS,
  DISCOVERY_CONTRACT_VERSIONS_V2,
  DISCOVERY_CONTRACT_VERSIONS_V3,
  DISCOVERY_DEFAULT_CANDIDATE_CAP,
  DISCOVERY_HARD_CANDIDATE_CAP,
  DISCOVERY_MAX_AXIS_VALUES,
  DISCOVERY_PRESET_VERSION,
  DISCOVERY_DSL_PRESET_VERSION,
  axisGrid,
  axisValues,
  decimal15,
  enumerationVersionForAxes,
  parseDiscoveryConfig,
  resolveConcurrency,
} from './discoveryConfig';
import { STRATEGY_DSL_VERSION, STRATEGY_DSL_VERSION_V2 } from '../core/strategy-dsl/schema';

const DATASET_HASH = `dataset-content-v2:${'a'.repeat(64)}`;

/** A minimal valid envelope; tests mutate a deep clone of it. */
function validConfig(): Record<string, unknown> {
  return {
    envelopeVersion: DISCOVERY_CONFIG_VERSION,
    contracts: { ...DISCOVERY_CONTRACT_VERSIONS },
    dataset: { id: 7, contentHash: DATASET_HASH },
    bases: [
      {
        id: 'ma-cross',
        presetVersion: DISCOVERY_PRESET_VERSION,
        strategy: { ...defaultStrategy() },
        axes: [{ key: 'fastMA', min: 5, max: 11, step: 3 }],
      },
    ],
    embargo: { holdingAllowanceBars: 10 },
    execution: { startEquity: 10000 },
    benchmarkCosts: { feePct: 0.05, slipPct: 0.02 },
    randomEntry: { runs: 200 },
    gateConfig: { ...DEFAULT_GATE_CONFIG },
    scoreConfig: {
      caps: { ...DEFAULT_SCORE_CONFIG.caps },
      weights: { ...DEFAULT_SCORE_CONFIG.weights },
    },
    rootSeed: 123456789,
    caps: { candidates: DISCOVERY_DEFAULT_CANDIDATE_CAP },
    maxConcurrency: null,
  };
}

function parse(mutate: (config: Record<string, unknown>) => void = () => {}, cores = 8) {
  const config = JSON.parse(JSON.stringify(validConfig())) as Record<string, unknown>;
  mutate(config);
  return parseDiscoveryConfig(config, { logicalCores: cores });
}

describe('discovery-config-v1 parsing', () => {
  it('resolves a valid envelope and echoes the pinned contract versions', () => {
    const resolved = parse();
    expect(resolved.envelopeVersion).toBe('discovery-config-v1');
    expect(resolved.contracts).toEqual(DISCOVERY_CONTRACT_VERSIONS);
    expect(resolved.dataset).toEqual({ id: 7, contentHash: DATASET_HASH });
    expect(resolved.bases).toHaveLength(1);
    expect(resolved.bases[0].strategy.mode).toBe('params');
    expect(resolved.gateConfig).toEqual(DEFAULT_GATE_CONFIG);
    expect(resolved.scoreConfig).toEqual(DEFAULT_SCORE_CONFIG);
    expect(resolved.caps.candidates).toBe(DISCOVERY_DEFAULT_CANDIDATE_CAP);
    expect(resolved.concurrency).toEqual({ requested: null, resolved: 7, logicalCores: 8 });
  });

  it('accepts the owning modules current defaults (drift canary)', () => {
    // If gate.ts or score.ts ever ships a default its own validator would
    // reject, this fails here instead of at run time.
    expect(() => parse((config) => {
      config.gateConfig = { ...DEFAULT_GATE_CONFIG };
      config.scoreConfig = {
        caps: { ...DEFAULT_SCORE_CONFIG.caps },
        weights: { ...DEFAULT_SCORE_CONFIG.weights },
      };
    })).not.toThrow();
  });

  it('rejects unknown keys, missing keys, and a version mismatch', () => {
    expect(() => parse((config) => { (config as Record<string, unknown>).extra = 1; }))
      .toThrow(/has unknown key "extra"/);
    expect(() => parse((config) => { delete config.rootSeed; }))
      .toThrow(/is missing key "rootSeed"/);
    expect(() => parse((config) => { config.envelopeVersion = 'discovery-config-v4'; }))
      .toThrow(/envelopeVersion must be one of discovery-config-v1, discovery-config-v2, discovery-config-v3/);
    expect(() => parse((config) => {
      (config.contracts as Record<string, string>).metrics = 'metrics-v1';
    })).toThrow(/contracts\.metrics must be "metrics-v2"/);
    expect(() => parse((config) => {
      (config.bases as Record<string, unknown>[])[0].presetVersion = 'preset-v9';
    })).toThrow(/presetVersion must be "discovery-preset-v1"/);
  });

  it('accepts the Gate and the random benchmark only as one of the two pairs', () => {
    const pin = (gate: string, randomEntry: string) => parse((config) => {
      Object.assign(config.contracts as Record<string, string>, { gate, randomEntry });
    });
    for (const judge of JUDGES) {
      expect(pin(judge.gate, judge.randomEntry).contracts).toMatchObject({ gate: judge.gate, randomEntry: judge.randomEntry });
    }
    expect(() => pin('gate-v2', 'random-entry-v1')).toThrow(/contracts\.gate "gate-v2" needs contracts\.randomEntry "random-entry-v2" \(recorded "random-entry-v1"\)/);
    expect(() => pin('gate-v1', 'random-entry-v2')).toThrow(/contracts\.gate "gate-v1" needs contracts\.randomEntry "random-entry-v1"/);
    expect(() => pin('gate-v3', 'random-entry-v2')).toThrow(/contracts\.gate must be one of gate-v1, gate-v2 \(recorded "gate-v3"\)/);
    expect(() => pin('gate-v2', 'random-entry-v3')).toThrow(/contracts\.randomEntry must be one of random-entry-v1, random-entry-v2/);
  });

  it('rejects non-params candidate modes here, not deeper in the engine', () => {
    for (const mode of ['blocks', 'code']) {
      expect(() => parse((config) => {
        ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>).mode =
          mode;
      })).toThrow(/mode must be "params"/);
    }
  });

  it('bounds percent units at 100 so the engine cannot reject an admitted run', () => {
    // backtestRunner divides these by 100 and core/backtest rejects any
    // normalized fraction above 1, so >100 here would queue a run that is
    // guaranteed to throw after its jobs already exist.
    for (const key of ['feePct', 'slipPct', 'slPct', 'tpPct'] as const) {
      for (const bad of [101, -1]) {
        expect(() => parse((config) => {
          ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>)[key] =
            bad;
        })).toThrow(new RegExp(`bases\\[0]\\.strategy\\.${key} must be in \\[0, 100]`));
      }
    }
    // The resolved benchmark costs carry their OWN domain check. Bases are
    // parsed FIRST, so a case that also breaks the base strategy would never
    // reach this branch — the base preset stays valid here on purpose.
    for (const [key, bad] of [['feePct', 101], ['slipPct', -1]] as const) {
      expect(() => parse((config) => {
        (config.benchmarkCosts as Record<string, number>)[key] = bad;
      })).toThrow(new RegExp(`benchmarkCosts\\.${key} must be in \\[0, 100]`));
    }
    // The inclusive endpoint stays legal: 100 -> 1.0 is exactly the engine cap.
    expect(() => parse((config) => {
      ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>).slPct =
        100;
    })).not.toThrow();
    expect(() => parse((config) => {
      (config.bases as Record<string, unknown>[])[0].axes = [
        { key: 'tpPct', min: 90, max: 110, step: 10 },
      ];
    })).toThrow(/generates an invalid value: tpPct must be in \[0, 100]/);
  });

  it('requires a full lowercase hex digest on the dataset identity', () => {
    for (const bad of [
      'dataset-content-v2:',
      'dataset-content-v2:abc',
      `dataset-content-v2:${'A'.repeat(64)}`,
      `dataset-content-v2:${'g'.repeat(64)}`,
      `dataset-content-v2:${'a'.repeat(63)}`,
    ]) {
      expect(() => parse((config) => {
        (config.dataset as Record<string, unknown>).contentHash = bad;
      })).toThrow(/must be a durable dataset-content-v2 identity/);
    }
  });

  it('names unknown keys in UTF-8 byte order so Rust reports the same one', () => {
    // "\u{1F600}" sorts FIRST under JavaScript's default UTF-16 sort and LAST
    // under UTF-8 bytes, which is what Rust's String: Ord uses.
    expect(() => parse((config) => {
      config['\u{1F600}'] = 1;
      config['＀'] = 1;
    })).toThrow('discoveryConfig has unknown key "＀"');
  });

  it('decouples the resolved config from the caller input object', () => {
    const input = validConfig();
    const entryRules = [{ l: 'maFast', op: 'crossUp', r: 'maSlow' }];
    const exitRules = [{ l: 'maFast', op: 'crossDown', r: 'maSlow' }];
    const strategy = (input.bases as Record<string, unknown>[])[0].strategy as
      Record<string, unknown>;
    strategy.entryRules = entryRules;
    strategy.exitRules = exitRules;

    const resolved = parseDiscoveryConfig(input, { logicalCores: 4 });

    // Append to the arrays AND mutate a nested rule object in place: a shallow
    // copy would survive the first check but not the second.
    entryRules.push({ l: 'rsi', op: '>', r: '70' });
    entryRules[0].r = 'mutated';
    exitRules.push({ l: 'rsi', op: '<', r: '30' });
    exitRules[0].r = 'mutated';

    expect(resolved.bases[0].strategy.entryRules).toHaveLength(1);
    expect(resolved.bases[0].strategy.exitRules).toHaveLength(1);
    expect(resolved.bases[0].strategy.entryRules[0].r).toBe('maSlow');
    expect(resolved.bases[0].strategy.exitRules[0].r).toBe('maSlow');
    expect(resolved.bases[0].strategy.entryRules[0]).not.toBe(entryRules[0]);
    expect(resolved.bases[0].strategy.exitRules[0]).not.toBe(exitRules[0]);
  });

  it('rejects unsupported signal ids and out-of-domain preset numbers', () => {
    expect(() => parse((config) => {
      ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>).entrySig =
        'stochOversold';
    })).toThrow(/entrySig must be one of/);
    expect(() => parse((config) => {
      ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>).fastMA =
        0;
    })).toThrow(/fastMA must be an integer >= 1/);
    expect(() => parse((config) => {
      ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>).bbMult =
        0;
    })).toThrow(/bbMult must be > 0/);
    expect(() => parse((config) => {
      ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>).sizePct =
        0;
    })).toThrow(/sizePct must be in \(0, 100]/);
  });

  it('keeps cost and sizing fields off the axis whitelist', () => {
    expect(DISCOVERY_AXIS_KEYS).not.toContain('feePct');
    expect(DISCOVERY_AXIS_KEYS).not.toContain('slipPct');
    expect(DISCOVERY_AXIS_KEYS).not.toContain('sizePct');
    expect(() => parse((config) => {
      (config.bases as Record<string, unknown>[])[0].axes = [
        { key: 'feePct', min: 0, max: 0.1, step: 0.05 },
      ];
    })).toThrow(/key must be one of/);
  });

  it('rejects malformed, repeated, and over-cap axes', () => {
    const withAxes = (axes: unknown[]) => parse((config) => {
      (config.bases as Record<string, unknown>[])[0].axes = axes;
    });
    expect(() => withAxes([{ key: 'fastMA', min: 5, max: 11, step: 0 }])).toThrow(/step must be > 0/);
    expect(() => withAxes([{ key: 'fastMA', min: 11, max: 5, step: 1 }]))
      .toThrow(/max must be >= min/);
    expect(() => withAxes([{ key: 'fastMA', min: 5, max: 11, step: 0.5 }]))
      .toThrow(/must be an integer for the integer axis "fastMA"/);
    expect(() => withAxes([
      { key: 'fastMA', min: 5, max: 11, step: 3 },
      { key: 'fastMA', min: 5, max: 11, step: 3 },
    ])).toThrow(/repeats axis key "fastMA"/);
    expect(() => withAxes([{ key: 'fastMA', min: 1, max: 1000, step: 1 }]))
      .toThrow(new RegExp(`more than ${DISCOVERY_MAX_AXIS_VALUES} values`));
    expect(() => withAxes([{ key: 'rsiBuy', min: 90, max: 110, step: 10 }]))
      .toThrow(/generates an invalid value: rsiBuy must be in \[0, 100]/);
  });

  it('generates inclusive axis values by multiplication', () => {
    expect(axisValues({ key: 'fastMA', min: 5, max: 11, step: 3 })).toEqual([5, 8, 11]);
    expect(axisValues({ key: 'fastMA', min: 5, max: 12, step: 3 })).toEqual([5, 8, 11]);
    expect(axisValues({ key: 'fastMA', min: 9, max: 9, step: 1 })).toEqual([9]);
    expect(axisValues({ key: 'bbMult', min: 1.5, max: 2.5, step: 0.5 })).toEqual([1.5, 2, 2.5]);
  });

  // NUMERIC-SWEEP-001. The expected decimal is written from integers, so this
  // does not repeat the implementation's own arithmetic. The Rust twin is
  // `discovery_core/config.rs`.
  it('gives v3 grids the exact decimals the axis describes, maximum included', () => {
    let differ = 0;
    for (const digits of [1, 2, 3]) {
      const scale = 10 ** digits;
      for (let min = 0; min < 60; min++) {
        for (let step = 1; step < 40; step++) {
          for (const last of [1, 4, 9, 19]) {
            const decimal = (i: number) => Number(`${min + i * step}e-${digits}`);
            const axis = { key: 'slPct' as const, min: min / scale, max: decimal(last), step: step / scale };
            const grid = axisGrid(axis, 'discovery-enumeration-v3');
            expect(grid).toEqual(Array.from({ length: last + 1 }, (_, i) => decimal(i)));
            const legacy = axisValues(axis);
            if (legacy.join() !== grid.join()) differ++;
            expect(enumerationVersionForAxes([axis], 'discovery-enumeration-v1')).toBe(
              legacy.join() === grid.join() ? 'discovery-enumeration-v1' : 'discovery-enumeration-v3',
            );
          }
        }
      }
    }
    expect(differ).toBeGreaterThan(1000);
  });

  it('keeps the current enumeration version unless v3 changes the grid', () => {
    const pin = (...axes: Parameters<typeof enumerationVersionForAxes>[0][number][]) =>
      enumerationVersionForAxes(axes, 'discovery-enumeration-v2');
    const drifting = { key: 'slPct' as const, min: 0.5, max: 2, step: 0.1 };
    expect(pin()).toBe('discovery-enumeration-v2');
    expect(pin({ key: 'fastMA', min: 5, max: 60, step: 1 })).toBe('discovery-enumeration-v2');
    expect(pin({ key: 'fastMA', min: 1, max: 500, step: 1 })).toBe('discovery-enumeration-v2');
    expect(pin({ key: 'bbMult', min: 1.5, max: 2.5, step: 0.5 })).toBe('discovery-enumeration-v2');
    expect(pin(drifting)).toBe('discovery-enumeration-v3');
    // One changed axis is enough, wherever it stands.
    expect(pin({ key: 'fastMA', min: 5, max: 9, step: 2 }, drifting)).toBe('discovery-enumeration-v3');
    // v3 would refuse this bound, so the config keeps the version that runs it.
    expect(pin(drifting, { key: 'tpPct', min: 0.30000000000000004, max: 1, step: 0.1 })).toBe('discovery-enumeration-v2');
    // The maximum the old grid skipped is the 65th value: v3, whose limit
    // error is reported, instead of silently dropping it again.
    const overLimit = { key: 'slPct' as const, min: 0.1, max: 25.7, step: 0.4 };
    expect(axisValues(overLimit)).toHaveLength(DISCOVERY_MAX_AXIS_VALUES);
    expect(pin(overLimit)).toBe('discovery-enumeration-v3');
    expect(() => axisGrid(overLimit, 'discovery-enumeration-v3')).toThrow(/more than 64 values/);
  });

  it('rounds to 15 significant digits, ties away from zero, and leaves integers alone', () => {
    expect(decimal15(1.9000000000000001)).toBe(1.9);
    expect(decimal15(100000000000000.5)).toBe(100000000000001);
    expect(decimal15(-100000000000000.5)).toBe(-100000000000001);
    expect(decimal15(Number.MAX_SAFE_INTEGER)).toBe(Number.MAX_SAFE_INTEGER);
    expect(decimal15(Number.NaN)).toBeNaN();
  });

  it('admits v3 in every envelope and records the pinned version', () => {
    const v3 = parse((config) => {
      (config.contracts as Record<string, unknown>).enumeration = 'discovery-enumeration-v3';
    });
    expect(v3.contracts.enumeration).toBe('discovery-enumeration-v3');
    expect(() => parse((config) => {
      (config.contracts as Record<string, unknown>).enumeration = 'discovery-enumeration-v2';
    })).toThrow(/enumeration must be one of discovery-enumeration-v1, discovery-enumeration-v3/);
    expect(parse(() => {}).contracts.enumeration).toBe('discovery-enumeration-v1');
    for (const [bound, axis] of [
      ['min', { key: 'slPct', min: 0.30000000000000004, max: 1, step: 0.1 }],
      ['max', { key: 'slPct', min: 0.1, max: 0.30000000000000004, step: 0.1 }],
      ['step', { key: 'slPct', min: 0.1, max: 1, step: 0.30000000000000004 }],
    ] as const) {
      const run = (enumeration: string) => parse((config) => {
        (config.contracts as Record<string, unknown>).enumeration = enumeration;
        (config.bases as { axes: unknown[] }[])[0].axes = [axis];
      });
      expect(() => run('discovery-enumeration-v3'))
        .toThrow(`axes[0].${bound} must have at most 15 significant digits`);
      expect(() => run('discovery-enumeration-v1')).not.toThrow();
    }
  });

  it('requires resolved benchmark costs to match every base preset', () => {
    expect(() => parse((config) => {
      config.benchmarkCosts = { feePct: 0.01, slipPct: 0.02 };
    })).toThrow(/benchmarkCosts must match bases\[0] costs/);
  });

  it('bounds dataset identity, seeds, runs, allowance, equity, and caps', () => {
    expect(() => parse((config) => {
      (config.dataset as Record<string, unknown>).contentHash = 'legacy-unversioned';
    })).toThrow(/must be a durable dataset-content-v2 identity/);
    expect(() => parse((config) => { config.rootSeed = -1; }))
      .toThrow(/rootSeed must be an integer in \[0, 4294967295]/);
    expect(() => parse((config) => { config.rootSeed = 4294967296; }))
      .toThrow(/rootSeed must be an integer in \[0, 4294967295]/);
    expect(() => parse((config) => {
      (config.randomEntry as Record<string, unknown>).runs = MAX_RANDOM_ENTRY_RUNS + 1;
    })).toThrow(/runs must be an integer in \[1, 1000]/);
    expect(() => parse((config) => {
      (config.embargo as Record<string, unknown>).holdingAllowanceBars = -1;
    })).toThrow(/holdingAllowanceBars must be an integer in \[0,/);
    expect(() => parse((config) => {
      (config.execution as Record<string, unknown>).startEquity = 0;
    })).toThrow(/startEquity must be > 0/);
    expect(() => parse((config) => {
      (config.caps as Record<string, unknown>).candidates = DISCOVERY_HARD_CANDIDATE_CAP + 1;
    })).toThrow(new RegExp(`candidates must be an integer in \\[1, ${DISCOVERY_HARD_CANDIDATE_CAP}]`));
  });

  it('rejects non-finite numbers everywhere they can appear', () => {
    // JSON has no Infinity/NaN literal, so these arrive only from an in-memory
    // caller — the parser must still fail closed instead of trusting them.
    const config = validConfig();
    (config.execution as Record<string, unknown>).startEquity = Infinity;
    expect(() => parseDiscoveryConfig(config, { logicalCores: 4 }))
      .toThrow(/startEquity must be a finite number/);
  });

  it('propagates the gate and score validator messages verbatim', () => {
    expect(() => parse((config) => {
      (config.gateConfig as Record<string, unknown>).minTrades = 0;
    })).toThrow('minTrades must be a positive integer');
    expect(() => parse((config) => {
      (config.gateConfig as Record<string, unknown>).maxDrawdown = 1.5;
    })).toThrow('maxDrawdown must be a fraction in (0, 1]');
    expect(() => parse((config) => {
      (config.gateConfig as Record<string, unknown>).minRandomEntryPercentile = 101;
    })).toThrow('minRandomEntryPercentile must be in [0, 100]');
    expect(() => parse((config) => {
      ((config.scoreConfig as Record<string, unknown>).caps as Record<string, unknown>).cagr = 0;
    })).toThrow('cap cagr must be finite and > 0');
    expect(() => parse((config) => {
      ((config.scoreConfig as Record<string, unknown>).caps as Record<string, unknown>)
        .profitFactor = 1;
    })).toThrow('cap profitFactor must be > 1 (1 is the break-even floor)');
    expect(() => parse((config) => {
      ((config.scoreConfig as Record<string, unknown>).weights as Record<string, unknown>).cagr =
        -1;
    })).toThrow('weight cagr must be finite and >= 0');
    expect(() => parse((config) => {
      ((config.scoreConfig as Record<string, unknown>).weights as Record<string, unknown>).regime =
        0.1;
    })).toThrow('regime weight must stay 0 until REGIME-001 implements the regime classifier');
  });

  it('resolves concurrency from logical cores and bounds an override', () => {
    expect(resolveConcurrency(null, 1)).toBe(1);
    expect(resolveConcurrency(null, 2)).toBe(1);
    expect(resolveConcurrency(null, 16)).toBe(15);
    expect(resolveConcurrency(1, 4)).toBe(1);
    expect(resolveConcurrency(4, 4)).toBe(4);
    expect(() => resolveConcurrency(0, 4)).toThrow(/maxConcurrency must be an integer in \[1, 4]/);
    expect(() => resolveConcurrency(5, 4)).toThrow(/maxConcurrency must be an integer in \[1, 4]/);
    expect(() => resolveConcurrency(null, 0)).toThrow(/logicalCores must be an integer >= 1/);
    expect(parse((config) => { config.maxConcurrency = 3; }, 4).concurrency)
      .toEqual({ requested: 3, resolved: 3, logicalCores: 4 });
    expect(() => parse((config) => { config.maxConcurrency = 'auto'; }))
      .toThrow(/maxConcurrency must be a number or null/);
  });

  it('rejects duplicate base ids and an empty base list', () => {
    expect(() => parse((config) => { config.bases = []; }))
      .toThrow(/bases must contain at least one base preset/);
    expect(() => parse((config) => {
      const base = (config.bases as unknown[])[0];
      config.bases = [base, JSON.parse(JSON.stringify(base))];
    })).toThrow(/repeats base id "ma-cross"/);
    expect(() => parse((config) => {
      (config.bases as Record<string, unknown>[])[0].id = 'MA Cross';
    })).toThrow(/id must match/);
  });
});

describe('discovery-config-v3 walk-forward declaration', () => {
  function v3Config() {
    const config = validConfig();
    config.envelopeVersion = DISCOVERY_CONFIG_VERSION_V3;
    config.contracts = { ...DISCOVERY_CONTRACT_VERSIONS_V3 };
    config.walkForward = { minimumTrainBars: 20, foldValidationBars: 8, foldCount: 3 };
    return config as { envelopeVersion: typeof DISCOVERY_CONFIG_VERSION_V3 } & Record<string, unknown>;
  }

  it('pins a strict fold declaration without changing v1/v2', () => {
    const resolved = parseDiscoveryConfig(v3Config(), { logicalCores: 8 });
    expect(resolved.walkForward).toEqual({ minimumTrainBars: 20, foldValidationBars: 8, foldCount: 3 });
    expect(resolved.contracts.walkForward).toBe('research-walk-forward-v1');
    expect(resolved.contracts.walkForwardEvidence).toBe('walk-forward-evidence-v1');
    expect(parse().envelopeVersion).toBe(DISCOVERY_CONFIG_VERSION);
  });

  it('rejects missing, unversioned and out-of-range declarations', () => {
    const missing = v3Config();
    delete missing.walkForward;
    expect(() => parseDiscoveryConfig(missing, { logicalCores: 8 })).toThrow(/missing key "walkForward"/);
    const badVersion = v3Config();
    (badVersion.contracts as Record<string, string>).walkForward = 'research-walk-forward-v0';
    expect(() => parseDiscoveryConfig(badVersion, { logicalCores: 8 })).toThrow(/contracts.walkForward/);
    const tooFew = v3Config();
    (tooFew.walkForward as Record<string, number>).foldCount = 1;
    expect(() => parseDiscoveryConfig(tooFew, { logicalCores: 8 })).toThrow(/foldCount must be an integer in \[2, 128\]/);
    const old = validConfig();
    old.walkForward = v3Config().walkForward;
    expect(() => parseDiscoveryConfig(old, { logicalCores: 8 })).toThrow(/unknown key "walkForward"/);
  });
});

describe('discovery-config-v2 DSL admission', () => {
  function dslConfig() {
    const config = validConfig();
    config.envelopeVersion = DISCOVERY_CONFIG_VERSION_V2;
    config.contracts = { ...DISCOVERY_CONTRACT_VERSIONS_V2 };
    config.bases = [{
      id: 'dsl-cross',
      presetVersion: DISCOVERY_DSL_PRESET_VERSION,
      strategy: {
        mode: 'dsl',
        dsl: {
          version: STRATEGY_DSL_VERSION,
          name: 'Fixed SMA cross',
          params: { fast: 2, slow: 3 },
          entry: { op: 'CROSS_UP', args: [
            { ind: 'SMA', src: 'CLOSE', len: '$fast' },
            { ind: 'SMA', src: 'CLOSE', len: '$slow' },
          ] },
          exit: { op: 'CROSS_DOWN', args: [
            { ind: 'SMA', src: 'CLOSE', len: '$fast' },
            { ind: 'SMA', src: 'CLOSE', len: '$slow' },
          ] },
        },
        slPct: 2,
        tpPct: 4,
        feePct: 0.05,
        slipPct: 0.02,
        sizePct: 100,
        fillMode: 'nextOpen',
        direction: 'long',
      },
      axes: [],
    }];
    return config as { envelopeVersion: typeof DISCOVERY_CONFIG_VERSION_V2 } & Record<string, unknown>;
  }

  it('admits one fixed validated DSL candidate with a pinned DSL contract', () => {
    const resolved = parseDiscoveryConfig(dslConfig(), { logicalCores: 8 });
    expect(resolved.contracts.strategyDsl).toBe(STRATEGY_DSL_VERSION);
    expect(resolved.bases[0].strategy.mode).toBe('dsl');
  });

  it('lets the DSL pin name either version and requires every DSL base to match it', () => {
    // DSL-WARMUP-NOT-001: v1 configs stay valid; a v2 document needs a v2 pin.
    const dslOf = (config: Record<string, unknown>) =>
      ((config.bases as Record<string, unknown>[])[0].strategy as Record<string, unknown>).dsl as Record<string, unknown>;
    const contractsOf = (config: Record<string, unknown>) => config.contracts as Record<string, unknown>;
    const v2 = dslConfig();
    contractsOf(v2).strategyDsl = STRATEGY_DSL_VERSION_V2;
    dslOf(v2).version = STRATEGY_DSL_VERSION_V2;
    expect(parseDiscoveryConfig(v2, { logicalCores: 8 }).contracts.strategyDsl).toBe(STRATEGY_DSL_VERSION_V2);

    const documentAhead = dslConfig();
    dslOf(documentAhead).version = STRATEGY_DSL_VERSION_V2;
    const pinAhead = dslConfig();
    contractsOf(pinAhead).strategyDsl = STRATEGY_DSL_VERSION_V2;
    for (const mismatched of [documentAhead, pinAhead]) {
      expect(() => parseDiscoveryConfig(mismatched, { logicalCores: 8 }))
        .toThrow(/must equal discoveryConfig\.contracts\.strategyDsl/);
    }
    const unknown = dslConfig();
    contractsOf(unknown).strategyDsl = 'strategy-dsl-v3';
    expect(() => parseDiscoveryConfig(unknown, { logicalCores: 8 })).toThrow(/strategyDsl must be one of/);
  });

  it('rejects an invalid tree and any attempt to sweep DSL/risk fields', () => {
    const invalid = dslConfig();
    const base = (invalid.bases as Record<string, unknown>[])[0];
    const strategy = base.strategy as Record<string, unknown>;
    const dsl = strategy.dsl as Record<string, unknown>;
    dsl.entry = { op: 'EXEC', args: [] };
    expect(() => parseDiscoveryConfig(invalid, { logicalCores: 8 })).toThrow(/dsl is invalid/);

    const swept = dslConfig();
    (swept.bases as Record<string, unknown>[])[0].axes = [{ key: 'slPct', min: 1, max: 2, step: 1 }];
    expect(() => parseDiscoveryConfig(swept, { logicalCores: 8 })).toThrow(/axes must be empty/);
  });
});
