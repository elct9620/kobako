# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/registry"

# Every attribution tool's rows, each step and its minus step run once. The
# tools drive kobako's internals, which nothing else here runs, so a renamed
# internal would otherwise leave a tool broken until a maintainer reaches for
# it.
class KobakoBenchV2ToolsTest < Minitest::Test
  include GuestGuard

  def setup
    require_guest_binary(TestPaths.data("kobako.wasm"), build: "rake wasm:build")
  end

  Dir[File.join(Kobako::Bench::V2::TOOLS, "*.rb")].each do |file|
    name = File.basename(file, ".rb")

    define_method("test_#{name}_runs_every_step") do
      require file
      ids = Kobako::Bench::V2.tool_rows(name)

      refute_empty ids, "rake bench:tool[#{name}] must have rows to measure"
      ids.each { |id| run_once(Kobako::Bench::V2.fetch_row(id)) }
    end
  end

  def test_an_unknown_tool_is_refused
    error = assert_raises(ArgumentError) { Kobako::Bench::V2.tool("missing") }

    assert_match(/no tool named missing/, error.message,
                 "rake bench:tool[missing] must refuse a name with no tool rather than measure nothing")
  end

  private

  def run_once(row)
    [row, row.minus].compact.each do |side|
      side.step.call(side.sandbox.call(0))
    rescue StandardError => e
      flunk "rake bench:tool row #{row.id} must run a step on this kobako, but raised #{e.class}: #{e.message}"
    end
  end
end
