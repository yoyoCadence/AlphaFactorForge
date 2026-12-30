//! Release-build runner for a `yearly-acceptance-v1` declaration
//! (docs/yearly-validation-core-v1.md §6).
//!
//! ```text
//! cargo run --release --locked --no-default-features --example yearly_acceptance -- [--timing-only N] [--cell ID] <declaration.json>
//! ```
//!
//! Prints the reports as JSON; progress goes to stderr. Simulations are shared
//! out over all processors, which does not change a report. `--timing-only N`
//! runs the first N simulations of every cell and prints how long they took and
//! nothing about their outcome.
//!
//! Not a product path: nothing in the desktop or the service calls this.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use alpha_factor_forge::discovery_core::yearly_acceptance::{
    cell_report, simulate_cell, AcceptanceDeclaration, AcceptanceError, Cell, Tally,
};
use serde_json::json;

const CHUNK: u64 = 50;

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let usage = "usage: yearly_acceptance [--timing-only N] [--cell ID] <declaration.json>";
    let (mut path, mut timing, mut only) = (None, None, None);
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--timing-only" => {
                let count = arguments.next().and_then(|count| count.parse::<u64>().ok());
                timing = Some(count.filter(|count| *count > 0).ok_or(usage)?);
            }
            "--cell" => only = Some(arguments.next().ok_or(usage)?),
            _ if path.is_none() => path = Some(argument),
            _ => return Err(usage.into()),
        }
    }
    let path = path.ok_or(usage)?;
    let text = std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
    let declaration = AcceptanceDeclaration::parse(&text).map_err(|error| error.to_string())?;
    let cells: Vec<&Cell> = declaration
        .cells
        .iter()
        .filter(|cell| only.as_ref().is_none_or(|only| *only == cell.id))
        .collect();
    if cells.is_empty() {
        return Err("no such cell".into());
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut reports = Vec::new();
    for cell in cells {
        let count = timing.unwrap_or(cell.simulations).min(cell.simulations);
        let clock = Instant::now();
        let tally = share_out(&declaration, cell, count, threads)?;
        let seconds = clock.elapsed().as_secs_f64();
        eprintln!(
            "{}: {count} simulations in {seconds:.1} s, {:.2} ms each on one of {threads} threads",
            cell.id,
            seconds * threads as f64 * 1000.0 / count as f64
        );
        if timing.is_none() {
            reports
                .push(cell_report(&declaration, cell, &tally).map_err(|error| error.to_string())?);
        }
    }
    if timing.is_none() {
        let accepted = reports.iter().all(|report| report.accepted != Some(false));
        let document = json!({ "accepted": accepted, "cells": reports });
        println!(
            "{}",
            serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?
        );
    }
    Ok(())
}

fn share_out(
    declaration: &AcceptanceDeclaration,
    cell: &Cell,
    count: u64,
    threads: usize,
) -> Result<Tally, String> {
    let next = AtomicU64::new(0);
    let total: Mutex<Result<Tally, AcceptanceError>> = Mutex::new(Ok(Tally::default()));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let start = next.fetch_add(CHUNK, Ordering::Relaxed);
                if start >= count {
                    break;
                }
                let part = simulate_cell(declaration, cell, start..(start + CHUNK).min(count));
                let mut total = total.lock().expect("no thread panics");
                match (&mut *total, part) {
                    (Ok(total), Ok(part)) => total.add(&part),
                    (total @ Ok(_), Err(error)) => *total = Err(error),
                    (Err(_), _) => break,
                }
            });
        }
    });
    let total = total.into_inner().expect("no thread panics");
    total.map_err(|error| error.to_string())
}
