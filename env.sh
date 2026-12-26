# Adds a Rust toolchain that isn't on the PATH, if .local/env.sh names one.
[ -f .local/env.sh ] && . .local/env.sh; export CARGO_TERM_COLOR=never
