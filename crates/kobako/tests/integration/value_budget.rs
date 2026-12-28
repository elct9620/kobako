//! The most values one guest payload may make the host build, the codec's
//! own 262144 whatever the memory cap.

#![cfg(all(feature = "wasmtime", feature = "msgpack"))]

use crate::common::real_sandbox_with;
use kobako::msgpack::Value;
use kobako::{Error, Options};

// 1 + 512 arrays + 512 * 511 integers = 262145 values, one past the budget;
// popping one integer leaves exactly 262144.
const PAST_BUDGET: &str = "Array.new(512) { Array.new(511, 0) }";
const AT_BUDGET: &str = "a = Array.new(512) { Array.new(511, 0) }; a[0].pop; a";
const REFUSAL: &str = "malformed msgpack structure: payload holds more values than its budget";

fn answer_under(memory_limit: Option<usize>, script: &str) -> Option<Result<Value, Error>> {
    let mut options = Options::default();
    options.limits.memory_limit = memory_limit;
    let sandbox = real_sandbox_with(options)?;
    Some(sandbox.eval(script).and_then(|execution| execution.value()))
}

fn is_refused(answer: &Result<Value, Error>) -> bool {
    matches!(answer, Err(Error::Sandbox(failure))
        if failure.diagnostic.as_deref() == Some(REFUSAL))
}

// @behavior S-204
#[test]
fn an_answer_at_the_value_budget_reaches_the_host() {
    let Some(answer) = answer_under(Some(64 << 20), AT_BUDGET) else {
        return;
    };

    assert!(
        matches!(&answer, Ok(Value::Array(items)) if items.len() == 512),
        "an answer holding 262144 values through Execution::value must reach the Host App, \
         got {answer:?}"
    );
}

// @behavior S-204
#[test]
fn an_answer_past_the_value_budget_fails_whatever_the_memory_cap() {
    let answers: Option<Vec<_>> = [Some(64 << 20), None]
        .into_iter()
        .map(|memory_limit| answer_under(memory_limit, PAST_BUDGET))
        .collect();
    let Some(answers) = answers else {
        return;
    };

    assert!(
        answers.iter().all(is_refused),
        "an answer holding 262145 values through Execution::value under memory_limit 64 MiB or \
         none must fail as a Sandbox failure whose diagnostic names the budget, got {answers:?}"
    );
}

#[track_caller]
fn assert_map_reaches_the_host(script: &str, entries: usize, map: &str) {
    let Some(answer) = answer_under(Some(64 << 20), script) else {
        return;
    };
    assert!(
        matches!(&answer, Ok(Value::Map(pairs)) if pairs.len() == entries),
        "{map} through Execution::value must reach the Host App with {entries} entries, as the \
         SDK keeps a map in order and hashes no key, got {:?}",
        answer.err()
    );
}

// @behavior S-219
#[test]
fn keys_ruby_hashes_alike_cost_as_any_value() {
    assert_map_reaches_the_host(
        "h = {}; 1000.times { h[0.0 / 0.0] = 0 }; h",
        1000,
        "a Hash of 1000 NaN keys",
    );
    assert_map_reaches_the_host(
        "h = {}; 1000.times { |i| h[Array.new(10) { |b| (i >> b) & 1 == 1 ? 0.0 : false }] = 0 }; h",
        1000,
        "a Hash of 1000 Arrays of 0.0 and false",
    );
}

// @behavior S-346
#[test]
fn a_key_costs_what_it_holds_once() {
    assert_map_reaches_the_host(
        "{ Array.new(2) { Array.new(70_000, 0) } => 0 }",
        1,
        "a Hash whose key holds 140,000 Integers",
    );
}

// @behavior S-348
#[test]
fn a_key_costs_nothing_for_its_bytes_however_many_maps_it_is_nested_through() {
    assert_map_reaches_the_host(
        "k = ['x' * 1_000_000]; 20.times { k = { k => 0 } }; k",
        1,
        "a Hash keyed through 20 maps by a String of 1,000,000 bytes",
    );
}
