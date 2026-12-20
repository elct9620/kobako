# frozen_string_literal: true

require "test_helper"

require_relative "../../tasks/support/release_wiring"

# Coverage for the release-wiring readers and the repository's own release
# config: the seats a crate takes to join the linked release group. Both
# seats the manifest and annotations hold fail without a symptom:
# release-please treats a package absent from the manifest as never
# released, and rewrites a version only on a line carrying the annotation —
# reporting success either way.
class KobakoReleaseWiringTest < Minitest::Test
  Reader = KobakoReleaseWiring

  def test_the_repository_leaves_no_seat_unfilled
    assert_empty Reader.unfilled_seats(TestPaths::ROOT),
                 "the repository's release config through .unfilled_seats must leave no seat empty; each line " \
                 "listed names the manifest entry, version annotation, dev-dependency version, or dependency " \
                 "rewrite to fix"
  end

  CONFIG = {
    "packages" => {
      "crates/kobako-transport" => {
        "component" => "kobako-transport",
        "extra-files" => [
          { "type" => "toml", "path" => "/Cargo.lock", "jsonpath" => "$.package[0].version" },
          { "type" => "generic", "path" => "/crates/kobako-transport/README.md" }
        ]
      },
      "crates/kobako-codec" => {
        "component" => "kobako-codec",
        "extra-files" => [{ "type" => "generic", "path" => "/crates/kobako-codec/README.md" }]
      }
    }
  }.freeze

  MANIFEST = { "crates/kobako-transport" => "0.12.0", "crates/kobako-codec" => "0.12.0" }.freeze

  # ---------- Manifest record ----------

  def test_a_package_the_manifest_omits_is_reported
    manifest = MANIFEST.except("crates/kobako-transport")

    assert_equal ["crates/kobako-transport"], Reader.unrecorded_packages(config: CONFIG, manifest: manifest),
                 "a package declared in the config but absent from the manifest must be reported, since " \
                 "release-please reads that absence as never released and never bumps it with the group"
  end

  def test_every_package_recorded_yields_no_violation
    assert_empty Reader.unrecorded_packages(config: CONFIG, manifest: MANIFEST),
                 "a config whose packages the manifest all record must pass the manifest half of the check"
  end

  # ---------- Annotated version files ----------

  # The generic updater is the only one an annotation drives; the others
  # name their target with a jsonpath, so they carry no annotation and must
  # not be demanded one.
  def test_only_generic_extra_files_are_collected
    assert_equal [["crates/kobako-transport", "crates/kobako-transport/README.md"],
                  ["crates/kobako-codec", "crates/kobako-codec/README.md"]],
                 Reader.annotated_files(CONFIG),
                 "extra-file collection must return the generic entries alone, path-relative, since a " \
                 "jsonpath-driven entry needs no in-file annotation"
  end

  def test_a_file_without_the_annotation_is_reported
    files = [["crates/kobako-transport", "README.md", "kobako-transport = \"0.12.0\"\n"]]

    assert_equal ["README.md: no x-release-please-version annotation"],
                 Reader.annotation_violations(files: files, manifest: MANIFEST),
                 "a generic extra-file carrying no annotation must be reported, since the updater rewrites " \
                 "only an annotated line and reports success having changed nothing"
  end

  def test_a_declared_file_that_does_not_exist_is_reported_as_absent
    files = [["crates/kobako-transport", "README.md", nil]]

    assert_equal ["README.md: declared as a generic extra-file but absent"],
                 Reader.annotation_violations(files: files, manifest: MANIFEST),
                 "a generic extra-file naming a path that does not exist must be reported as absent rather " \
                 "than as unannotated, since the two are fixed differently"
  end

  def test_an_annotated_version_behind_the_manifest_is_reported
    files = [["crates/kobako-transport", "README.md", "kobako-transport = \"0.11.0\" # x-release-please-version\n"]]

    assert_equal ["README.md: annotates 0.11.0, manifest records crates/kobako-transport at 0.12.0"],
                 Reader.annotation_violations(files: files, manifest: MANIFEST),
                 "an annotated version disagreeing with the manifest must be reported as drift"
  end

  # A README pinning a sibling alongside itself gets every annotated line
  # rewritten to the releasing package's version, so the two are only
  # correct while they agree.
  def test_every_annotated_line_is_checked_not_only_the_first
    content = <<~MD
      kobako-mruby = "0.12.0" # x-release-please-version
      kobako-core = "0.11.0" # x-release-please-version
    MD
    files = [["crates/kobako-transport", "README.md", content]]

    assert_equal ["README.md: annotates 0.11.0, manifest records crates/kobako-transport at 0.12.0"],
                 Reader.annotation_violations(files: files, manifest: MANIFEST),
                 "a second annotated line behind the manifest must be reported, since the updater sets " \
                 "every annotated line to the releasing package's version"
  end

  def test_a_file_whose_package_the_manifest_omits_is_left_to_the_manifest_check
    files = [["crates/kobako-json", "README.md", "no annotation here\n"]]

    assert_empty Reader.annotation_violations(files: files, manifest: MANIFEST),
                 "a file whose package the manifest never records must not be double-reported here, since " \
                 "the manifest check already names that package"
  end

  def test_an_annotation_matching_the_manifest_yields_no_violation
    files = [["crates/kobako-transport", "README.md", "kobako-transport = \"0.12.0\" # x-release-please-version\n"]]

    assert_empty Reader.annotation_violations(files: files, manifest: MANIFEST),
                 "an annotated version matching what the manifest records must pass the annotation half"
  end
end

# The third seat the readers hold: release-please rewrites a
# version in +[dependencies]+ but walks no +[dev-dependencies]+ table, so a
# version named there stays at the last release while the crate beside it
# moves on — and the lockfile step is where that surfaces, one release later.
class KobakoReleaseWiringDevDependencyTest < Minitest::Test
  Reader = KobakoReleaseWiring

  def test_a_dev_dependency_naming_a_version_is_reported
    manifest = <<~TOML
      [dev-dependencies]
      kobako-codec = { path = "../kobako-codec", version = "0.12.0" }
    TOML

    assert_equal ["crates/kobako/Cargo.toml: dev-dependency kobako-codec names a version"],
                 Reader.pinned_dev_dependencies("crates/kobako/Cargo.toml", manifest),
                 "a path dev-dependency naming a version must be reported, since the release " \
                 "tooling rewrites no version in that table"
  end

  def test_a_path_only_dev_dependency_yields_no_violation
    manifest = <<~TOML
      [dev-dependencies]
      kobako-codec = { path = "../kobako-codec" }
    TOML

    assert_empty Reader.pinned_dev_dependencies("crates/kobako/Cargo.toml", manifest),
                 "a version-less path dev-dependency must pass: cargo strips it when packaging, " \
                 "so nothing needs rewriting"
  end

  def test_a_registry_dev_dependency_yields_no_violation
    manifest = <<~TOML
      [dev-dependencies]
      serde_json = "1.0"
    TOML

    assert_empty Reader.pinned_dev_dependencies("crates/kobako/Cargo.toml", manifest),
                 "a dev-dependency on a published crate must pass, since no release of ours moves it"
  end

  def test_a_version_outside_the_dev_dependency_table_is_left_alone
    manifest = <<~TOML
      [dependencies]
      kobako-codec = { path = "../kobako-codec", version = "0.12.0" }

      [features]
      default = []
    TOML

    assert_empty Reader.pinned_dev_dependencies("crates/kobako/Cargo.toml", manifest),
                 "a normal dependency must be left alone: the release tooling does rewrite that " \
                 "table, and cargo requires the version there"
  end
end

# The fourth seat: release-please rewrites a +[dependencies]+ or
# +[build-dependencies]+ version only
# where the depending package names it as a +toml+ extra-file, so a new path
# dependency left out of that list keeps the old version, and the lockfile
# step on the release branch fails against the sibling that moved on.
class KobakoReleaseWiringDependencyBumpTest < Minitest::Test
  Reader = KobakoReleaseWiring

  MANIFEST = <<~TOML
    [dependencies]
    kobako-transport = { path = "../kobako-transport", version = "0.12.0", optional = true }
    rmp = { version = "0.8", optional = true }

    [dev-dependencies]
    kobako-runtime = { path = "../kobako-runtime" }
  TOML

  BUMP_CONFIG = {
    "extra-files" => [
      { "type" => "toml", "path" => "/crates/kobako-codec/Cargo.toml",
        "jsonpath" => "$.dependencies['kobako-transport'].version" }
    ]
  }.freeze

  def test_a_path_dependency_no_extra_file_rewrites_is_reported
    assert_equal ["crates/kobako-codec/Cargo.toml: dependency kobako-transport names a version no " \
                  "extra-file rewrites"],
                 Reader.missing_bumps("crates/kobako-codec/Cargo.toml", MANIFEST, {}),
                 "a path dependency naming a version must be reported when its package rewrites it in " \
                 "no toml extra-file, since the release keeps the old version beside a sibling that moved on"
  end

  def test_a_rewritten_path_dependency_and_a_registry_one_yield_no_violation
    assert_empty Reader.missing_bumps("crates/kobako-codec/Cargo.toml", MANIFEST, BUMP_CONFIG),
                 "a path dependency its package rewrites must pass, as must a registry dependency no " \
                 "release of ours moves"
  end

  # A crate whose build script reads a sibling pins it a second time, and
  # packaging needs a version there as it does under +[dependencies]+.
  BUILD_MANIFEST = <<~TOML
    [dependencies]
    kobako-transport = { version = "0.26.0", path = "../../crates/kobako-transport" }

    [build-dependencies]
    kobako-transport = { version = "0.26.0", path = "../../crates/kobako-transport" }
    wit-parser = "0.264.0"
  TOML

  def build_config(*jsonpaths)
    { "extra-files" => jsonpaths.map do |jsonpath|
      { "type" => "toml", "path" => "/wasm/kobako-core/Cargo.toml", "jsonpath" => jsonpath }
    end }
  end

  def test_a_path_build_dependency_no_extra_file_rewrites_is_reported
    settings = build_config("$.dependencies['kobako-transport'].version")

    assert_equal ["wasm/kobako-core/Cargo.toml: build-dependency kobako-transport names a version no " \
                  "extra-file rewrites"],
                 Reader.missing_bumps("wasm/kobako-core/Cargo.toml", BUILD_MANIFEST, settings),
                 "a path build-dependency naming a version must be reported when only its [dependencies] " \
                 "twin is rewritten, since the release keeps the build pin behind its sibling"
  end

  def test_a_rewritten_path_build_dependency_yields_no_violation
    settings = build_config("$.dependencies['kobako-transport'].version",
                            "$['build-dependencies']['kobako-transport'].version")

    assert_empty Reader.missing_bumps("wasm/kobako-core/Cargo.toml", BUILD_MANIFEST, settings),
                 "a path build-dependency its package rewrites must pass beside its rewritten " \
                 "[dependencies] twin, as must a registry build-dependency"
  end
end
