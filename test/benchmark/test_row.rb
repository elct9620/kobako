# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/row"

# What a row's registration accepts, and what it makes of the fields left
# out.
class KobakoBenchV2RowTest < Minitest::Test
  ROW = Kobako::Bench::V2::Row

  def build(**fields) = ROW.build(id: "test/row", title: "Row", unit: "per step", step: ->(_) {}, **fields)

  def reporting = { size: { reading: :median, unit: :bytes } }

  def test_a_row_reporting_quantities_is_not_counted
    refute build(quantities: reporting).instructions,
           "a row whose step reports its own quantities must not be gated on counts"
  end

  def test_a_row_reporting_quantities_refuses_to_be_counted
    error = assert_raises(ArgumentError) { build(quantities: reporting, instructions: true) }

    assert_match(/cannot be counted/, error.message, "a reporting row asked to be counted must be refused")
  end

  def test_a_quantity_with_an_unknown_reading_is_refused
    error = assert_raises(ArgumentError) { build(quantities: { size: { reading: :mean, unit: :bytes } }) }

    assert_match(/unknown reading :mean/, error.message, "a reading other than the median or the maximum must be named")
  end

  def test_a_reference_keeps_its_title_for_the_report
    reference = build(references: { cruby: { title: "CRuby", work: -> {} } }).references["cruby"]

    assert_equal "CRuby", reference.title, "a reference must carry the title the report shows its readers"
  end
end
