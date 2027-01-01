# frozen_string_literal: true

# Unit tests for the Kobako::Catalog::Extensions registry. Pure
# Ruby — does NOT require the native extension: it drives the registry
# against real Catalog::Snippets / Catalog::Services collaborators. The
# guest-observable end of the mechanism (File.join local, File.read
# dispatched) lives in the #install E2E; this file pins the host-side
# composition, provider resolution, and dependency contract.

require "test_helper"

module Kobako
  # Shared registry fixtures + Extension builders for the Extensions suites.
  module ExtensionTestSupport
    private

    def setup_registries
      @extensions = Kobako::Catalog::Extensions.new
      @snippets = Kobako::Catalog::Snippets.new
      @services = Kobako::Catalog::Services.new
    end

    def install(extension) = @extensions.install(extension, snippets: @snippets, services: @services)

    def extension(name:, source:, backend: nil, depends_on: [])
      Kobako::Extension.new(name:, source:, backend:, depends_on:)
    end

    def static_backend(path, object) = Kobako::Extension::Backend.new(path:, object:)

    def provider_backend(path, provider) = Kobako::Extension::Backend.new(path:, provider:)

    # A provider that appends a fresh object per call, so a test reads the
    # invocation count off +sink.size+ and object identity off +sink.last+.
    def counting_provider(sink)
      lambda do
        sink << Object.new
        sink.last
      end
    end

    # A provider that raises on its first call and yields a fresh object
    # thereafter, so a test can witness the transient-failure-then-recovery
    # path across two resolutions.
    def raise_once_provider
      raised = [false]
      lambda do
        next Object.new if raised[0]

        raised[0] = true
        raise "provider boom"
      end
    end

    def snippet_names = @snippets.entries.map { |entry| entry[1] }
  end

  # Composition, dependency presence, and malformed-shape refusal.
  class CatalogExtensionsTest < Minitest::Test
    include ExtensionTestSupport

    def setup = setup_registries

    # @behavior EX-001 EX-002
    def test_install_registers_source_as_a_snippet_and_binds_the_backend_path
      fs = Object.new
      install(extension(name: :File, source: "class File; extend Kobako::Proxy; end",
                        backend: static_backend("Storage", fs)))

      assert_equal ["File"], snippet_names,
                   "install must register the Extension source as a snippet named by #name"
      assert_same fs, @services.lookup("Storage").object,
                  "install must bind the backend at backend.path, independent of #name"
    end

    # @behavior EX-051
    def test_an_install_refused_for_its_path_leaves_no_snippet
      @services.bind("Taken", Object.new)
      assert_raises(ArgumentError) do
        install(extension(name: :File, source: "1", backend: static_backend("Taken", Object.new)))
      end

      assert_empty snippet_names, "an #install refused for a path already bound must leave no snippet behind"
    end

    # @behavior EX-051
    def test_an_install_refused_for_its_name_leaves_no_service
      @snippets.register(code: "1", name: :File)
      assert_raises(ArgumentError) do
        install(extension(name: :File, source: "1", backend: static_backend("Storage", Object.new)))
      end

      assert_empty @services.paths, "an #install refused for a snippet name already taken must leave no Service behind"
    end

    # @behavior EX-003
    def test_install_of_a_pure_guest_extension_binds_no_service
      install(extension(name: :Errno, source: "module Errno; end"))

      assert_equal ["Errno"], snippet_names
      assert_empty @services.paths,
                   "a pure-guest Extension (no backend) must bind no Service"
    end

    # @behavior EX-004
    def test_install_returns_self_for_chaining
      assert_same @extensions, install(extension(name: :A, source: "1"))
    end

    # @behavior EX-023
    def test_dependency_check_accepts_satisfied_dependencies
      install(extension(name: :Errno, source: "1"))
      install(extension(name: :File, source: "2", depends_on: [:Errno]))

      assert_same @extensions, @extensions.assert_dependencies
    end

    # @behavior EX-050
    def test_install_raises_type_error_for_a_dependency_list_of_another_class
      [42, [42]].each do |depends_on|
        assert_raises(TypeError, "#install of an Extension with depends_on: #{depends_on.inspect} must raise " \
                                 "TypeError before any invocation") do
          install(extension(name: :File, source: "1", depends_on:))
        end
      end
    end

    # @behavior EX-030
    # Naming only the missing half would leave a Host App with several
    # Extensions unable to tell which one asked for it.
    def test_dependency_check_raises_on_an_unmet_dependency_naming_it
      install(extension(name: :File, source: "1", depends_on: [:Errno]))

      err = assert_raises(ArgumentError) { @extensions.assert_dependencies }
      assert_match(/:File/, err.message)
      assert_match(/:Errno/, err.message,
                   "an unmet dependency assertion names the missing Extension")
    end

    # @behavior EX-024
    def test_dependency_check_matches_across_symbol_and_string_forms
      install(extension(name: :Errno, source: "1"))
      install(extension(name: "File", source: "2", depends_on: ["Errno"]))

      assert_same @extensions, @extensions.assert_dependencies,
                  "a depends_on entry and a name match by Symbol, so their String/Symbol forms interchange"
    end

    # @behavior EX-025
    def test_dependency_check_permits_cycles
      install(extension(name: :A, source: "1", depends_on: [:B]))
      install(extension(name: :B, source: "2", depends_on: [:A]))

      assert_same @extensions, @extensions.assert_dependencies,
                  "presence-only assertion permits dependency cycles"
    end

    # @behavior EX-026
    # The dependency assertion is a one-time gate at the first seal, not a
    # per-invocation check — every invocation calls it and relies on it
    # staying silent afterward. Drive the registry directly (the Sandbox
    # refuses install once sealed) to add an unmet dependency after the first
    # check: a second check must neither re-assert nor raise.
    def test_dependency_check_runs_once_then_is_a_silent_no_op
      install(extension(name: :A, source: "1"))
      assert_same @extensions, @extensions.assert_dependencies

      install(extension(name: :B, source: "2", depends_on: [:Missing]))
      assert_same @extensions, @extensions.assert_dependencies,
                  "the dependency check runs only until it first passes, so a dependency left " \
                  "unmet afterward does not raise on a later invocation"
    end

    # @behavior EX-031
    # The asserted flag flips only on a successful check, so a retry keeps
    # failing closed rather than passing a Sandbox whose dependency is
    # still missing.
    def test_dependency_check_re_runs_after_a_failure_so_a_retry_still_raises
      install(extension(name: :File, source: "1", depends_on: [:Errno]))

      assert_raises(ArgumentError) { @extensions.assert_dependencies }
      assert_raises(ArgumentError,
                    "a dependency check that failed on an unmet dependency must re-check on retry, " \
                    "not silently pass — the asserted flag flips only on a successful check") do
        @extensions.assert_dependencies
      end
    end

    # @behavior EX-032
    # The source is what becomes a guest snippet, so anything that is not
    # source has nothing to become.
    def test_install_rejects_a_non_string_source
      err = assert_raises(TypeError) { install(extension(name: :File, source: 123)) }
      assert_match(/source/, err.message, "a non-String source is a malformed Extension")
    end

    # @behavior EX-033
    # A backend declares its kind by keyword rather than by inference, so
    # one exposing none of the three says nothing install can act on.
    def test_install_rejects_a_backend_missing_path_object_or_provider
      err = assert_raises(TypeError) { install(extension(name: :File, source: "1", backend: Object.new)) }
      assert_match(/backend/, err.message,
                   "a backend that does not expose #path, #object, and #provider is malformed")
    end
  end

  # Backend provider resolution: fixed vs per-invocation, identity.
  class CatalogExtensionsProviderTest < Minitest::Test
    include ExtensionTestSupport

    def setup = setup_registries

    # @behavior EX-009 EX-010
    def test_fixed_backend_is_bound_at_install_and_stays_one_object
      fs = Object.new
      install(extension(name: :File, source: "1", backend: static_backend("File", fs)))

      assert_same fs, @services.lookup("File").object, "a fixed provider is bound directly at install"
      refute @extensions.resolve.key?("File"),
             "a fixed provider is never per-invocation resolved; it stays the install-bound object"
      assert_same fs, @services.lookup("File").object,
                  "a fixed provider stays the same object across invocations"
    end

    # @behavior EX-011 EX-012
    def test_provider_backend_resolves_a_fresh_object_each_invocation
      install(extension(name: :File, source: "1", backend: provider_backend("File", -> { Object.new })))
      assert_same Kobako::Unresolved, @services.lookup("File").object,
                  "a provider: backend reserves the base path with the Unresolved placeholder until resolve"

      first = @extensions.resolve.fetch("File")

      refute_same first, @extensions.resolve.fetch("File"),
                  "each invocation resolves a fresh backend object"
    end

    # @behavior EX-014 EX-015
    def test_fillable_backend_binds_the_unresolved_sentinel
      install(extension(name: :File, source: "1", backend: Kobako::Extension::Backend.new(path: "File")))

      assert_same Kobako::Unresolved, @services.lookup("File").object,
                  "a backend declaring neither object: nor provider: is fillable, binding Kobako::Unresolved"
      refute @extensions.resolve.key?("File"),
             "a fillable backend is never per-invocation resolved; it stays Unresolved until filled"
    end

    # The kind is read off the keyword, never off whether the value is
    # callable: a callable declared as the fixed object is bound as itself.
    # @behavior EX-044
    def test_a_callable_declared_as_the_fixed_object_is_bound_as_itself
      callable = -> {}
      install(extension(name: :File, source: "1", backend: static_backend("File", callable)))

      assert_same callable, @services.lookup("File").object,
                  "a callable declared with object: through #install must be bound as itself"
    end

    # @behavior EX-049
    def test_a_callable_declared_as_the_fixed_object_is_never_called
      called = false
      install(extension(name: :File, source: "1", backend: static_backend("File", -> { called = true })))

      @extensions.resolve

      refute called, "a callable declared with object: through #install must never be called on resolution"
    end

    # @behavior EX-045
    def test_a_name_that_is_not_a_constant_name_is_refused_as_a_snippet_name_is
      expected = assert_raises(ArgumentError) { Kobako::Catalog::Snippets.new.register(code: "1", name: :file) }

      err = assert_raises(ArgumentError) { install(extension(name: :file, source: "1")) }

      assert_equal expected.message, err.message,
                   "an Extension name that is not a constant name through #install must be refused as a snippet name is"
    end

    # @behavior EX-046
    def test_a_backend_path_segment_that_is_not_a_constant_name_is_refused_as_a_bind_is
      expected = assert_raises(ArgumentError) { Kobako::Catalog::Services.new.bind("Fs::file", Object.new) }

      err = assert_raises(ArgumentError) do
        install(extension(name: :Fs, source: "1", backend: static_backend("Fs::file", Object.new)))
      end

      assert_equal expected.message, err.message,
                   "a backend path segment that is not a constant name through #install must be refused as a bind is"
    end

    # @behavior EX-013
    def test_backend_rejects_object_and_provider_together
      err = assert_raises(ArgumentError) do
        Kobako::Extension::Backend.new(path: "File", object: Object.new, provider: -> { Object.new })
      end
      assert_match(/object.*provider|not both/, err.message,
                   "declaring both object: and provider: is ambiguous and must raise")
    end

    # @behavior EX-016 EX-017
    def test_one_provider_shared_by_several_extensions_resolves_once_per_invocation
      sink = []
      provider = counting_provider(sink)
      install(extension(name: :File, source: "1", backend: provider_backend("File", provider)))
      install(extension(name: :Dir, source: "2", backend: provider_backend("Dir", provider)))

      objects = @extensions.resolve

      assert_equal 1, sink.size, "one provider shared by several Extensions resolves once per invocation"
      assert_same objects.fetch("File"), objects.fetch("Dir"),
                  "a shared provider must back every path with the same object"
    end

    # @behavior EX-018
    def test_distinct_providers_resolve_to_distinct_objects
      install(extension(name: :File, source: "1", backend: provider_backend("File", -> { Object.new })))
      install(extension(name: :Dir, source: "2", backend: provider_backend("Dir", -> { Object.new })))

      objects = @extensions.resolve

      refute_same objects.fetch("File"), objects.fetch("Dir"),
                  "distinct providers must resolve to distinct objects"
    end

    # @behavior EX-019 EX-020
    # A raising provider is host code, so its own exception propagates
    # unwrapped; resolution being per-invocation, a later resolve whose
    # provider succeeds resolves the path normally.
    def test_raising_provider_propagates_unchanged_then_recovers_on_a_later_resolve
      install(extension(name: :File, source: "1", backend: provider_backend("File", raise_once_provider)))

      err = assert_raises(RuntimeError) { @extensions.resolve }
      assert_equal "provider boom", err.message,
                   "a raising provider's own exception must propagate unchanged, never a wrapped Kobako error"

      refute_nil @extensions.resolve.fetch("File"),
                 "per-invocation resolution must let a later resolve whose provider succeeds bind the path"
    end
  end
end
