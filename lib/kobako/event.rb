# frozen_string_literal: true

module Kobako
  # One point a sampled run recorded: the +:entry+ or the +:exit+ of a span
  # named +name+, such as <tt>"sandbox:guest"</tt>, or an +:instant+ of its
  # own, such as <tt>"net:deny_access"</tt>. An entry and its exit share
  # +id+, which an instant shares with nothing. +parent_id+ is the span an
  # entry or an instant stands under, +nil+ for the run's root and for an
  # exit. +time+ is Float seconds since the run's +started_at+. +payload+ is
  # a frozen Hash: an exit carries <tt>exception: [class, message]</tt> for a
  # failure, <tt>forced: true</tt> for a span closed before its call answered,
  # <tt>aborted: "throw"</tt> on the root for a run a +throw+ left,
  # <tt>aborted: "fatal"</tt> on the root for a run whose +Thread+ was killed, and
  # <tt>dropped_fields: n</tt> for a guest span that left +n+ fields out.
  class Event < Data.define(:name, :phase, :id, :parent_id, :time, :payload)
  end
end
