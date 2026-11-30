# The Linux host a soak runs on: the newest Ruby CI tests, with what the
# native ext builds with. `rake test:soak:linux` builds it once and reuses it.
ARG RUBY=4.0
FROM ruby:${RUBY}
ARG CHANNEL
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN apt-get update \
 && apt-get install -y --no-install-recommends clang libclang-dev \
 && rm -rf /var/lib/apt/lists/* \
 && curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$CHANNEL"
