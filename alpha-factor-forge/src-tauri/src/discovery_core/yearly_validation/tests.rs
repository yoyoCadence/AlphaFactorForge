use serde::Deserialize;

use super::*;

/// Enters after `days` sessions that add up to at most `fall`, leaves after
/// `hold` sessions. The same rules as in the authored fixture.
#[derive(Clone, Copy, Debug)]
struct AfterFall {
    days: usize,
    fall: f64,
    hold: usize,
}

impl TimingRule<SessionReturn> for AfterFall {
    fn holds(&self, past: &[SessionReturn], entered: Option<usize>) -> bool {
        match entered {
            Some(entered) => past.len() - entered < self.hold,
            None => {
                past.len() >= self.days
                    && past[past.len() - self.days..]
                        .iter()
                        .map(|part| part.whole())
                        .sum::<f64>()
                        <= self.fall
            }
        }
    }
}

const FREE: Costs = Costs {
    buy: 0.0,
    sell: 0.0,
};

fn day(text: &str) -> SessionDay {
    let part = |range: Range<usize>| text[range].parse::<u16>().unwrap();
    SessionDay {
        year: part(0..4).into(),
        month: part(5..7) as u8,
        day: part(8..10) as u8,
    }
}

/// Deterministic returns of a few percent, different for every `seed`.
fn returns(seed: u64, count: usize) -> Vec<SessionReturn> {
    let mut state = seed;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) % 401) as f64 / 10_000.0 - 0.02
    };
    (0..count)
        .map(|_| SessionReturn {
            overnight: next() / 4.0,
            intraday: next(),
        })
        .collect()
}

/// `years` years of 100 sessions from 2004 on.
fn calendar(years: usize) -> Vec<SessionDay> {
    (0..years * 100)
        .map(|session| SessionDay {
            year: 2004 + (session / 100) as i32,
            month: (session % 100 / 10 + 1) as u8,
            day: (session % 10 + 1) as u8,
        })
        .collect()
}

fn fund(first: usize, join: usize, returns: &[SessionReturn]) -> Fund<'_, SessionReturn> {
    Fund {
        first,
        join,
        rows: returns,
        returns,
    }
}

fn rules() -> Vec<AfterFall> {
    [(3, -0.01), (3, -0.02), (5, -0.02), (8, -0.03)]
        .into_iter()
        .flat_map(|(days, fall)| [2, 5, 12].map(|hold| AfterFall { days, fall, hold }))
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    calendar: Vec<String>,
    first_year: i32,
    last_year: i32,
    costs: [f64; 2],
    rules: Vec<(usize, f64, usize)>,
    funds: Vec<FixtureFund>,
    expected: Expected,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureFund {
    listed: String,
    ten_thousandths: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    joins: Vec<usize>,
    folds: Vec<(i32, usize, usize)>,
    choices: Vec<Option<usize>>,
    scores: Vec<Vec<(usize, Option<f64>)>>,
    final_rule: Option<usize>,
    holders: Vec<Vec<Option<usize>>>,
    entries: Vec<Vec<usize>>,
    events: Vec<usize>,
    shares: Vec<f64>,
    net: Vec<f64>,
    benchmark: Vec<f64>,
    fold_gains: Vec<f64>,
}

fn close(left: f64, right: f64) {
    assert!((left - right).abs() <= 1e-12, "{left} is not {right}");
}

/// The expected values come from scripts/author-yearly-validation-fixture.py,
/// which shares no code with this module.
#[test]
fn matches_the_independent_reference() {
    let fixture: Fixture = serde_json::from_str(include_str!(
        "../../../../fixtures/rs-core/yearly-validation-v1.json"
    ))
    .unwrap();
    let expected = fixture.expected;
    let calendar: Vec<SessionDay> = fixture.calendar.iter().map(|text| day(text)).collect();
    let folds = yearly_folds(&calendar, fixture.first_year, fixture.last_year).unwrap();
    let found: Vec<_> = folds
        .iter()
        .map(|fold| (fold.year, fold.sessions.start, fold.sessions.end))
        .collect();
    assert_eq!(found, expected.folds);

    let data: Vec<Vec<SessionReturn>> = fixture
        .funds
        .iter()
        .map(|fund| {
            let parts = fund.ten_thousandths.iter();
            parts
                .map(|[overnight, intraday]| SessionReturn {
                    overnight: overnight / 10_000.0,
                    intraday: intraday / 10_000.0,
                })
                .collect()
        })
        .collect();
    let funds: Vec<_> = fixture
        .funds
        .iter()
        .zip(&data)
        .map(|(of, data)| {
            let join = join_session(&calendar, day(&of.listed)).unwrap();
            fund(calendar.len() - data.len(), join, data)
        })
        .collect();
    let joins: Vec<_> = funds.iter().map(|fund| fund.join).collect();
    assert_eq!(joins, expected.joins);

    let rules: Vec<AfterFall> = fixture
        .rules
        .iter()
        .map(|&(days, fall, hold)| AfterFall {
            days,
            // Sums of whole ten thousandths: a hair more hides rounding.
            fall: fall / 10_000.0 + 1e-12,
            hold,
        })
        .collect();
    let [buy, sell] = fixture.costs;
    let result = reselect_yearly(&funds, &rules, Costs { buy, sell }, &folds).unwrap();
    let choices: Vec<_> = result.choices.iter().map(|choice| choice.rule).collect();
    assert_eq!(choices, expected.choices);
    assert_eq!(result.final_choice.rule, expected.final_rule);
    for (choice, scores) in result.choices.iter().zip(&expected.scores) {
        for (score, (events, t_value)) in choice.scores.iter().zip(scores) {
            assert_eq!(score.events, *events);
            assert_eq!(score.t_value.is_some(), t_value.is_some());
            close(score.t_value.unwrap_or(0.0), t_value.unwrap_or(0.0));
        }
    }
    for (index, account) in result.accounts.iter().enumerate() {
        assert_eq!(account.holder, expected.holders[index]);
        assert_eq!(account.entries, expected.entries[index]);
    }
    let window = folds[0].sessions.start..calendar.len();
    assert_eq!(
        independent_events(&result.accounts, window.clone()),
        expected.events
    );
    let series = timing_series(&funds, &result.accounts, window).unwrap();
    assert_eq!(series.net.len(), expected.net.len());
    for (left, right) in [
        (&series.net, &expected.net),
        (&series.benchmark, &expected.benchmark),
    ] {
        left.iter().zip(right).for_each(|(l, r)| close(*l, *r));
    }
    for (share, right) in series.shares.iter().zip(&expected.shares) {
        close(share.unwrap(), *right);
    }
    let effects = fold_effects(&series, &result.accounts, &folds).unwrap();
    for (effect, right) in effects.iter().zip(&expected.fold_gains) {
        close(effect.gain, *right);
    }
}

/// Whatever happens from a session on, the choices made by then, and every
/// position and return before it, stay the same bit for bit. The position in
/// that session is also the same: it is decided before the session.
#[test]
fn later_data_changes_no_earlier_choice_or_position() {
    let calendar = calendar(9);
    let folds = yearly_folds(&calendar, 2008, 2012).unwrap();
    let rules = rules();
    let run = |first: &[SessionReturn], second: &[SessionReturn]| {
        let funds = [fund(0, 100, first), fund(300, 400, second)];
        reselect_yearly(
            &funds,
            &rules,
            Costs {
                buy: 0.001,
                sell: 0.002,
            },
            &folds,
        )
        .unwrap()
    };
    let (first, second) = (returns(11, 900), returns(12, 600));
    let base = run(&first, &second);
    let mut later_choices_changed = 0;
    // Every fold's first session, its last one, and one in the middle.
    for cut in folds.iter().flat_map(|fold| {
        [
            fold.sessions.start,
            fold.sessions.start + 37,
            fold.sessions.end - 1,
        ]
    }) {
        let (mut other_first, mut other_second) = (first.clone(), second.clone());
        other_first[cut..].copy_from_slice(&returns(21, 900)[cut..]);
        other_second[cut - 300..].copy_from_slice(&returns(22, 600)[cut - 300..]);
        let other = run(&other_first, &other_second);
        for (left, right) in base.choices.iter().zip(&other.choices) {
            if left.from <= cut {
                assert_eq!(left, right, "cut {cut}");
            } else if left != right {
                later_choices_changed += 1;
            }
        }
        for (left, right) in base.accounts.iter().zip(&other.accounts) {
            assert_eq!(left.holder[..=cut], right.holder[..=cut], "cut {cut}");
            let bits = |net: &[f64]| net.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&left.net[..cut]), bits(&right.net[..cut]), "cut {cut}");
        }
    }
    // The changed data did reach the choices after it.
    assert!(later_choices_changed > 0);
}

#[test]
fn copies_of_one_fund_add_no_evidence() {
    let calendar = calendar(9);
    let folds = yearly_folds(&calendar, 2008, 2012).unwrap();
    let data = returns(31, 900);
    let window = folds[0].sessions.start..900;
    let run = |copies: usize| {
        let funds = vec![fund(0, 100, &data); copies];
        let result = reselect_yearly(&funds, &rules(), FREE, &folds).unwrap();
        let series = timing_series(&funds, &result.accounts, window.clone()).unwrap();
        let bits = |values: &[f64]| values.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        (
            result.choices.clone(),
            independent_events(&result.accounts, window.clone()),
            bits(&series.net),
            bits(&series.benchmark),
            timing_test(&series, 199, 5).unwrap(),
        )
    };
    let one = run(1);
    assert!(one.1.len() > 10);
    for copies in [2, 3, 5, 7] {
        assert_eq!(run(copies), one, "{copies} copies");
    }
}

#[test]
fn folds_are_calendar_years_with_history_before_them() {
    let days: Vec<SessionDay> = [
        "2007-12-31",
        "2008-01-02",
        "2008-12-31",
        "2009-01-05",
        "2010-01-04",
        "2010-06-01",
    ]
    .map(day)
    .to_vec();
    let folds = yearly_folds(&days, 2008, 2010).unwrap();
    let ranges: Vec<_> = folds.iter().map(|fold| fold.sessions.clone()).collect();
    assert_eq!(ranges, [1..3, 3..4, 4..6]);
    let error = |days: &[SessionDay], first, last| yearly_folds(days, first, last).unwrap_err().0;
    assert!(error(&days, 2007, 2010).contains("no session before 2007"));
    assert!(error(&days, 2008, 2011).contains("no session in 2011"));
    assert!(error(&days, 2010, 2009).contains("after the last"));
    let mut wrong = days.clone();
    wrong.swap(1, 2);
    assert!(error(&wrong, 2009, 2010).contains("does not ascend"));
}

#[test]
fn a_fund_joins_a_year_after_its_listing() {
    let days = ["2005-02-28", "2005-03-01", "2005-03-02", "2006-03-01"].map(day);
    assert_eq!(join_session(&days, day("2004-02-28")), Some(0));
    assert_eq!(join_session(&days, day("2004-02-29")), Some(1));
    assert_eq!(join_session(&days, day("2004-03-02")), Some(2));
    assert_eq!(join_session(&days, day("2004-03-03")), Some(3));
    assert_eq!(join_session(&days, day("2005-03-02")), None);
}

/// Holds exactly the listed rows.
struct Listed(&'static [usize]);

impl TimingRule<()> for Listed {
    fn holds(&self, past: &[()], _entered: Option<usize>) -> bool {
        self.0.contains(&past.len())
    }
}

#[test]
fn orders_fill_at_the_open_and_pay_their_costs() {
    let part = SessionReturn {
        overnight: 0.10,
        intraday: 0.20,
    };
    let funds = [Fund {
        first: 0,
        join: 1,
        rows: &[(); 6],
        returns: &[part; 6],
    }];
    let costs = Costs {
        buy: 0.01,
        sell: 0.02,
    };
    let account = &single_rule_accounts(&funds, &Listed(&[0, 2, 3, 5]), costs).unwrap()[0];
    // Row 0 is before the fund joins.
    assert_eq!(
        account.holder,
        [None, None, Some(0), Some(0), None, Some(0)]
    );
    assert_eq!(account.entries, [2, 5]);
    let expected = [
        0.0,
        0.0,
        0.99 * 1.2 - 1.0,
        1.1 * 1.2 - 1.0,
        1.1 * 0.98 - 1.0,
        0.99 * 1.2 - 1.0,
    ];
    account
        .net
        .iter()
        .zip(expected)
        .for_each(|(net, value)| close(*net, value));
}

#[test]
fn an_open_position_stays_with_the_rule_that_opened_it() {
    let part = SessionReturn {
        overnight: 0.0,
        intraday: 0.01,
    };
    let fund = Fund {
        first: 0,
        join: 1,
        rows: &[(); 9],
        returns: &[part; 9],
    };
    let rules = [Listed(&[2, 3, 4]), Listed(&[3, 4, 5, 6, 7])];
    // Rule 1 is active from row 3 on and wants in, but waits until rule 0 has
    // left (row 5) and the account was flat for that session.
    let account = trade(&fund, &rules, FREE, |session| {
        Some(usize::from(session >= 3))
    });
    assert_eq!(
        account.holder,
        [
            None,
            None,
            Some(0),
            Some(0),
            Some(0),
            None,
            Some(1),
            Some(1),
            None
        ]
    );
}

#[test]
fn entries_near_each_other_are_one_event() {
    let account = |entries: &[usize]| Account {
        holder: Vec::new(),
        entries: entries.to_vec(),
        net: Vec::new(),
    };
    let accounts = [account(&[5, 24, 44, 90]), account(&[7, 25, 46])];
    // 24 is within 20 sessions of 5; 25 is not, and takes in 44 but not 46.
    assert_eq!(independent_events(&accounts, 0..100), [5, 25, 46, 90]);
    // Only entries inside the window count.
    assert_eq!(independent_events(&accounts, 6..90), [7, 44]);
}

#[test]
fn a_rule_needs_ten_events_and_the_first_wins_a_tie() {
    let data = returns(41, 700);
    let funds = [fund(0, 100, &data)];
    let often = AfterFall {
        days: 1,
        fall: 0.0,
        hold: 2,
    };
    let never = AfterFall {
        fall: -1.0,
        ..often
    };
    let accounts: Vec<_> = [never, often, often]
        .iter()
        .map(|rule| single_rule_accounts(&funds, rule, FREE).unwrap())
        .collect();
    let choice = choose_rule(&funds, &accounts, 700).unwrap();
    assert_eq!(choice.rule, Some(1));
    assert_eq!(
        choice.scores[0],
        RuleScore {
            events: 0,
            t_value: None
        }
    );
    // An event takes at least 20 sessions, so 180 sessions cannot hold ten.
    let early = choose_rule(&funds, &accounts, 280).unwrap();
    assert_eq!(early.rule, None);
    assert!(early.scores[1].events < MIN_EVENTS_TO_CHOOSE);

    // Without an eligible rule the year stays flat.
    let calendar = calendar(7);
    let folds = yearly_folds(&calendar, 2006, 2010).unwrap();
    let result = reselect_yearly(&funds, &[often], FREE, &folds).unwrap();
    assert_eq!(result.choices[0].rule, None);
    assert!(result.accounts[0].holder[200..300]
        .iter()
        .all(Option::is_none));
    assert_eq!(result.choices[4].rule, Some(0));
}

#[test]
fn unsound_inputs_are_refused() {
    let calendar = calendar(9);
    let folds = yearly_folds(&calendar, 2008, 2011).unwrap();
    let data = returns(51, 900);
    let error = |funds: &[Fund<'_, SessionReturn>], folds: &[YearFold]| {
        reselect_yearly(funds, &rules(), FREE, folds).unwrap_err().0
    };
    // 2012 is in the data but not in a fold: it would be the hidden test.
    assert!(error(&[fund(0, 100, &data)], &folds).contains("last fold does not end"));
    let folds = yearly_folds(&calendar, 2008, 2012).unwrap();
    let gap = [folds[0].clone(), folds[2].clone(), folds[4].clone()];
    assert!(error(&[fund(0, 100, &data)], &gap).contains("do not follow"));
    assert!(error(&[], &folds).contains("no funds"));
    assert!(error(&[fund(0, 0, &data)], &folds).contains("does not join"));
    assert!(error(&[fund(0, 100, &data), fund(0, 100, &data[1..])], &folds).contains("fund 1"));
    let mut broken = data.clone();
    broken[7].intraday = f64::NAN;
    assert!(error(&[fund(0, 100, &broken)], &folds).contains("not above -1"));
    let costs = Costs {
        buy: 0.0,
        sell: 1.0,
    };
    assert!(reselect_yearly(&[fund(0, 100, &data)], &rules(), costs, &folds).is_err());
}

#[test]
fn the_test_is_the_frozen_benchmark_excess() {
    let data = returns(61, 900);
    let funds = [fund(0, 100, &data)];
    let accounts = single_rule_accounts(&funds, &rules()[1], FREE).unwrap();
    let series = timing_series(&funds, &accounts, 100..900).unwrap();
    let test = timing_test(&series, 199, 7).unwrap();
    let declaration = ConfirmationDeclaration {
        alpha_ppm: 50_000,
        block_length: 9,
        bootstrap_samples: 199,
        seed: 7,
        block_length_rationale: "R3 of 800 sessions".into(),
    };
    let report = evaluate_confirmation_v2(
        &declaration,
        2,
        &[CandidateSeries {
            candidate_index: 0,
            returns: &series.net,
            benchmark_returns: &series.benchmark,
        }],
    )
    .unwrap();
    assert_eq!(test.p, report.tests[1].raw_p);
    assert_eq!(test.observations, 800);
    close(test.mean_gain, series.gains().sum::<f64>() / 800.0);

    let at = |numerator| TimingTest {
        p: Ratio {
            numerator,
            denominator: 3_200,
        },
        ..test
    };
    assert!(at(40).passes(12_500) && !at(41).passes(12_500));
    assert!(at(10).passes(3_125) && !at(11).passes(3_125));
}
