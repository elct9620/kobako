# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/features"

# The feature rows hold their time against a fair reference: each script
# answers in the guest what CRuby answers, and each Sandbox reaches the
# part of kobako its row names.
class KobakoBenchFeaturesTest < Minitest::Test
  include GuestGuard

  FEATURES = Kobako::Bench::Features
  WORKLOADS = Kobako::Bench::Workloads
  DATA = File.expand_path("../../data", __dir__)

  def setup
    require_guest_binary(File.join(DATA, "kobako.wasm"), build: "rake wasm:build")
  end

  def test_a_preloaded_entry_point_counts_the_words_of_the_text_it_is_run_with
    run = FEATURES.counting_sandbox(0).run(:Count, WORKLOADS::WebFetch::PAGE).value

    assert_equal WORKLOADS::WebFetch::PAGE.split.size, run,
                 "running the entry point with a page must do the work its row names: count the page's words"
  end

  def test_every_preloaded_snippet_is_defined_beside_the_entry_point
    value = FEATURES.snippet_sandbox(0, 3).eval("[Snippet0, Snippet2, Noop.call]").value

    assert_equal [0, 2, nil], value, "the snippets a row counts must all be preloaded with the entry point"
  end

  def test_the_rescued_error_answers_in_the_sandbox_what_cruby_answers
    assert_equal WORKLOADS.in_cruby(FEATURES::RESCUE, {}), Kobako::Sandbox.new.eval(FEATURES::RESCUE).value,
                 "the rescue script must answer the same in the sandbox as in CRuby, or its reference is unfair"
  end

  def test_a_failing_step_answers_the_error_the_host_rescued
    error = FEATURES.failing_step(WORKLOADS.code_mode_sandbox(0))

    assert_kind_of Kobako::SandboxError, error, "a failing step must leave the host a Kobako::SandboxError to report"
  end

  def test_the_regexp_and_json_scripts_answer_in_the_full_variant_what_cruby_answers
    require_guest_binary(File.join(DATA, "kobako+full.wasm"), build: "rake wasm:build:full")
    sandbox = FEATURES.full_sandbox(0)

    [FEATURES::MATCH, FEATURES::GENERATE, FEATURES::PARSE].each do |script|
      assert_equal WORKLOADS.in_cruby(script, {}), sandbox.eval(script).value,
                   "#{script[0, 30]}... must answer in the full variant what CRuby answers, or its reference is unfair"
    end
  end
end
