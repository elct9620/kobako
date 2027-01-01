# frozen_string_literal: true

require_relative "lib/kobako/version"

Gem::Specification.new do |spec|
  spec.name = "kobako"
  spec.version = Kobako::VERSION
  spec.authors = ["Aotokitsuruya"]
  spec.email = ["contact@aotoki.me"]

  spec.summary = "Embeddable Wasm sandbox for running untrusted mruby code, such as agent-generated code, from Ruby applications."
  spec.description = "kobako provides an in-process Wasm sandbox (wasmtime + mruby) with a MessagePack-based host/guest RPC, allowing Ruby applications to execute untrusted mruby scripts under capability-based Service injection."
  spec.homepage = "https://github.com/elct9620/kobako"
  spec.license = "Apache-2.0"
  spec.required_ruby_version = ">= 3.3.0"
  spec.required_rubygems_version = ">= 3.3.11"

  spec.metadata["allowed_push_host"] = "https://rubygems.org"
  spec.metadata["homepage_uri"] = spec.homepage
  spec.metadata["source_code_uri"] = "https://github.com/elct9620/kobako"
  spec.metadata["changelog_uri"] = "https://github.com/elct9620/kobako/blob/main/CHANGELOG.md"
  spec.metadata["bug_tracker_uri"] = "https://github.com/elct9620/kobako/issues"
  spec.metadata["rubygems_mfa_required"] = "true"

  # Specify which files should be added to the gem when it is released.
  # The `git ls-files -z` loads the files in the RubyGem that have been added into git.
  # `data/kobako.wasm` is gitignored (built by `rake wasm:build`) so it is
  # appended explicitly when present.
  #
  # The deny prefixes exclude dev-only / non-runtime artifacts:
  #   * source-tree tooling: bin/ tasks/ build_config/ .github/ .powerloop/
  #     .claude/ Rakefile .rubocop.yml Steepfile rbs_collection.yaml
  #     rbs_collection.lock.yaml .ruby-version — `gem install` uses
  #     extconf.rb, not rake
  #   * non-runtime content: test/ wasm/ docs/ web/ benchmark/ examples/
  #     AGENTS.md .spec/ .sumi.json
  #   * placeholder: data/.keep — superseded by the appended data/kobako.wasm
  #
  # `sig/` is intentionally **kept** so downstream gems can consume kobako's
  # RBS via Steep / RBS tooling. (The steep gem itself excludes sig/ because
  # it self-hosts; rbs ships its sig/. We follow the rbs convention.)
  # `sig/_external/` holds dev-only stubs for upstream gems whose
  # maintainers have not yet published RBS — kept out of the gem so
  # downstream consumers are not handed our partial third-party signatures.
  #
  # `crates/` ships exactly the ext's path-dependency closure — an
  # allowlist, so a new crate stays out of the gem until the ext actually
  # depends on it. The workspace manifest and lock at `crates/` root must
  # never ship: a member listed there but absent from the gem would break
  # `cargo` at install; without them the shipped crates resolve as
  # standalone packages under the root manifest's `exclude`. A crate's
  # `tests/` stays out, as each crate's own `exclude` keeps it off crates.io.
  gemspec = File.basename(__FILE__)
  ext_crates = %w[crates/kobako-transport/ crates/kobako-codec/ crates/kobako-runtime/ crates/kobako-wasmtime/]
  spec.files = IO.popen(%w[git ls-files -z], chdir: __dir__, err: IO::NULL) do |ls|
    ls.readlines("\x0", chomp: true).reject do |f|
      (f == gemspec) ||
        (f.start_with?("crates/") && !f.start_with?(*ext_crates)) ||
        f.match?(%r{\Acrates/[^/]+/tests/}) ||
        f.start_with?(*%w[bin/ Gemfile Gemfile.lock .gitignore test/ .github/ .cargo/ .rubocop.yml
                          tasks/ build_config/ wasm/ docs/ web/ benchmark/ examples/ .powerloop/
                          .spec/ .sumi.json .claude/ AGENTS.md Rakefile Steepfile
                          rbs_collection.yaml rbs_collection.lock.yaml sig/_external/ data/.keep
                          rust-toolchain.toml .ruby-version])
    end
  end
  # Bypass-path guard: `gem build kobako.gemspec` direct invocation would
  # silently package a gem without the Guest Binary. The warn is gated to
  # the `gem` program so it doesn't fire during rake's eager gemspec load.
  wasm_path = File.join(__dir__, "data/kobako.wasm")
  if File.exist?(wasm_path)
    spec.files += ["data/kobako.wasm"]
  elsif File.basename($PROGRAM_NAME) == "gem"
    warn "kobako.gemspec: data/kobako.wasm is absent — run " \
         "`bundle exec rake wasm:build` before `gem build`."
  end
  spec.bindir = "exe"
  spec.executables = []
  spec.require_paths = ["lib"]
  spec.extensions = ["ext/kobako/extconf.rb"]

  # MessagePack codec backbone for the host side of the kobako wire
  # payloads. The Host Gem registers ext type 0x00 (Symbol) and ext type
  # 0x01 (Capability Handle) on a `MessagePack::Factory`.
  # 1.8.6 is the floor because earlier releases let a cleared Buffer alias
  # another's memory (CVE-2026-54522) and size a container by its header
  # rather than by the bytes behind it, which a guest's payload controls.
  spec.add_dependency "msgpack", ">= 1.8.6", "< 2"
  # Pin to rb_sys 0.9.128+ so the oxidize-rb/cross-gem action picks up the
  # rb-sys-dock image variant whose orchestration Ruby is new enough to
  # satisfy our dev-tool Gemfile entries (steep ~> 2.0 needs Ruby >= 3.2).
  spec.add_dependency "rb_sys", "~> 0.9.128"

  # For more information and examples about making a new gem, check out our
  # guide at: https://bundler.io/guides/creating_gem.html
end
