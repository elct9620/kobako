# frozen_string_literal: true

require_relative "../unresolved"

module Kobako
  module Catalog
    # The installed Extensions, composed onto the Service and snippet
    # registries. Providers resolve afresh for each invocation and are handed
    # back rather than stored, so concurrent invocations share nothing.
    class Extensions # :nodoc:
      def initialize
        @entries = [] # : Array[untyped]
        @asserted = false
      end

      # The Extension readers are duck-typed, so a malformed +name+ or
      # +backend.path+ surfaces through the registry it routes to. Either may
      # refuse, so the snippet joins only once the backend is bound, and a
      # refused Extension leaves nothing behind.
      def install(extension, snippets:, services:)
        validate(extension)
        snippet = snippets.source(extension.source, extension.name)
        backend = extension.backend
        services.bind(backend.path, object_of(backend)) if backend
        snippets.add(snippet)
        @entries << extension
        self
      end

      # The asserted flag flips only on success, so a check that failed
      # re-runs on the next invocation rather than silently passing a broken
      # Sandbox.
      def assert_dependencies
        return self if @asserted

        extension, dependency = unmet_dependency
        if extension
          raise ArgumentError,
                "Extension #{extension.name.inspect} depends on #{dependency.inspect}, which is not installed"
        end

        @asserted = true
        self
      end

      # One provider shared by several Extensions is invoked once and its
      # result shared, so provider identity is resource identity.
      def resolve
        objects = {} # : Hash[String, untyped]
        by_provider = {} # : Hash[untyped, untyped]
        by_provider.compare_by_identity
        @entries.each { |extension| resolve_backend(extension, objects, by_provider) }
        objects
      end

      private

      def object_of(backend) = backend.object.nil? ? Kobako::Unresolved : backend.object

      def resolve_backend(extension, objects, by_provider)
        backend = extension.backend
        return unless backend

        provider = backend.provider
        return if provider.nil?

        objects[backend.path.to_s] = by_provider.fetch(provider) { by_provider[provider] = provider.call }
      end

      def validate(extension)
        source = extension.source
        raise TypeError, "Extension #source must be a String, got #{source.class}" unless source.is_a?(String)

        validate_dependencies(extension.depends_on)
        backend = extension.backend
        return if backend.nil?
        return if backend.respond_to?(:path) && backend.respond_to?(:object) && backend.respond_to?(:provider)

        raise TypeError, "Extension #backend must expose #path, #object, and #provider"
      end

      # Each dependency names an Extension as its +name+ does.
      def validate_dependencies(dependencies)
        return if dependencies.nil?
        unless dependencies.is_a?(Array)
          raise TypeError,
                "Extension #depends_on must be an Array, got #{dependencies.class}"
        end

        dependencies.each { |dependency| Kobako.to_name(dependency, "Extension #depends_on entry") }
      end

      def unmet_dependency
        names = @entries.map { |extension| symbolize(extension.name) }
        @entries.each do |extension|
          (extension.depends_on || []).each do |dependency|
            return [extension, dependency] unless names.include?(symbolize(dependency))
          end
        end
        nil
      end

      def symbolize(name) = name.is_a?(String) ? name.to_sym : name
    end
  end
end
