# frozen_string_literal: true

# Layer-3 unit test for Kobako::Context#lookup — the per-invocation path
# resolver the dispatch handler routes each guest→host String target through.
# Pure Ruby; does NOT require the native extension. #lookup never touches the
# Runtime, so a bare placeholder stands in for that unused collaborator.
#
# A provider-backed path's positive resolution — a callable backend's fresh
# per-invocation object reaching the guest — is driven end-to-end in
# test/e2e/test_install.rb through a real guest. This file pins the host-side
# invariants that live on #lookup: it layers the per-eval ctx.bind overrides
# and this run's provider results over the static base bindings, delegates an
# unresolved key to the base, and never makes an unbound path reachable.

require "test_helper"

module Kobako
  class ContextLookupTest < Minitest::Test
    def setup
      @services = Kobako::Catalog::Services.new
      @snippets = Kobako::Catalog::Snippets.new
      @extensions = Kobako::Catalog::Extensions.new
    end

    def context
      Kobako::Context.new(runtime: Object.new, services: @services, extensions: @extensions,
                          grants: Kobako::Catalog::Grants.new,
                          preamble: Kobako::Runtime::SealedPreamble.new([@services.paths, @snippets.entries, []]))
    end

    # @behavior SV-001
    def test_lookup_resolves_a_bound_path_to_its_base_object
      kv = Object.new
      @services.bind("Store::KV", kv)

      assert_same kv, context.lookup("Store::KV").object,
                  "lookup through a Context must resolve a statically-bound path to its base object"
    end

    def test_lookup_raises_key_error_for_a_never_bound_path
      @services.bind("Store::KV", Object.new)

      assert_raises(KeyError,
                    "lookup on a never-bound path must raise, so per-invocation resolution layers over the " \
                    "static base bindings and never makes an unbound path reachable — the key set sealed at " \
                    "the first invocation cannot grow") do
        context.lookup("Store::Missing")
      end
    end

    # @behavior SV-016
    # A fillable declared with bind(path) is backed by the shared
    # Kobako::Unresolved sentinel; lookup reports it as unresolvable (KeyError)
    # so the dispatch fails closed as an undefined target rather than
    # dispatching to the sentinel itself.
    def test_lookup_reports_an_unfilled_fillable_as_unresolvable
      @services.bind("Store", Kobako::Unresolved)

      assert_raises(KeyError,
                    "lookup on a fillable left unfilled must raise, so an unresolved capability fails " \
                    "closed as an undefined target instead of dispatching to Kobako::Unresolved") do
        context.lookup("Store")
      end
    end

    # @behavior SV-021
    def test_lookup_prefers_a_ctx_bind_override_over_the_base_binding
      base = Object.new
      override = Object.new
      @services.bind("Store", base)
      ctx = context
      ctx.bind("Store", override)

      assert_same override, ctx.lookup("Store").object,
                  "a ctx.bind override must shadow the base binding in lookup priority"
    end

    # @behavior SV-022
    # ctx.bind fills a fillable, so lookup returns the override instead of
    # reporting the Unresolved sentinel as unresolvable.
    def test_ctx_bind_fills_a_fillable_so_lookup_returns_the_override
      @services.bind("Store", Kobako::Unresolved)
      ctx = context
      override = Object.new
      ctx.bind("Store", override)

      assert_same override, ctx.lookup("Store").object,
                  "ctx.bind must fill a fillable so lookup returns the override, not KeyError"
    end

    # @behavior SV-023
    # ctx.bind on an undeclared path raises, so a per-eval override can never
    # grow the bound paths sealed at the first invocation.
    def test_ctx_bind_rejects_an_undeclared_path
      @services.bind("Store", Object.new)
      ctx = context

      assert_raises(ArgumentError,
                    "ctx.bind on an undeclared path must raise so the bound paths stay fixed") do
        ctx.bind("Undeclared", Object.new)
      end
    end
  end
end
