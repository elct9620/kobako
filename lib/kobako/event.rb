# frozen_string_literal: true

module Kobako
  # One point a sampled run recorded: the +:entry+ or the +:exit+ of a span
  # named +name+, such as <tt>"sandbox:guest"</tt>. An entry and its exit
  # share +id+; only an entry names its +parent_id+, +nil+ for the run's
  # root. +time+ is Float seconds since the run's +started_at+. +payload+ is
  # a frozen Hash: an exit carries <tt>exception: [class, message]</tt> for a
  # failure, <tt>forced: true</tt> for a span the run ended before it closed,
  # and <tt>aborted: "throw"</tt> for a run a +throw+ left.
  class Event < Data.define(:name, :phase, :id, :parent_id, :time, :payload)
  end
end
