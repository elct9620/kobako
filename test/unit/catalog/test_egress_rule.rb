# frozen_string_literal: true

require "test_helper"

module Kobako
  # Unit tests for a rule of an +:http+ endpoint as Ruby builds one. What the
  # rules admit is covered at the Sandbox#egress boundary in test/e2e.
  class CatalogEgressRuleTest < Minitest::Test
    def test_a_rule_named_by_a_symbol_reads_back_as_its_text
      rule = Egress::HttpRule.new(allow: true, method: :get, path: :"/a")

      assert_equal %w[GET /a], [rule.method, rule.path],
                   "a Symbol given as a rule's method or path must read back as its text"
    end

    def test_a_rule_names_its_method_in_uppercase_or_nil_for_any
      rules = Egress::Rules.new.allow(:get, "/repos/**").deny(:any, "/admin").to_a

      assert_equal [[true, "GET", "/repos/**"], [false, nil, "/admin"]],
                   rules.map { |rule| [rule.allow?, rule.method, rule.path] },
                   "Rules#allow :get must read back as GET, and Rules#deny :any as nil, the rule for any method"
    end

    # @behavior NW-313
    def test_a_rule_reads_any_as_a_symbol_or_a_string_in_any_case
      methods = [:any, "any", "ANY", :Any].map do |method|
        Egress::HttpRule.new(allow: false, method:, path: "/admin").method
      end

      assert_equal [nil] * 4, methods,
                   "Kobako::Egress::HttpRule.new given any, in any case, must stand for every method"
    end

    UNMATCHABLE_RULES = [
      { method: :any, path: "admin" }, { method: :any, path: "" }, { method: "GET ", path: "/admin" },
      { method: "*", path: "/admin" }, { method: :any, path: "/admin?all=1" }, { method: :any, path: "/admin**" },
      { method: :any, path: "*" }
    ].freeze

    # @behavior NW-313
    def test_a_rule_no_request_could_match_is_refused
      UNMATCHABLE_RULES.each do |fields|
        assert_raises(ArgumentError, "Kobako::Egress::HttpRule.new(#{fields}) must be refused") do
          Egress::HttpRule.new(allow: false, **fields)
        end
      end
    end
  end
end
