check:
  cargo check --target wasm32-unknown-unknown --lib

clippy:
  cargo +nightly clippy --tests

format:
    cargo +nightly fmt

test:
  cargo test

# Local wasm build. Pinned to Rust 1.78: linking the contracts for wasm fails on current stable.
# Arguments go to cargo, e.g. `just wasm -p pfc-lst-to-xluna`; the default is every crate.
wasm *args='--workspace':
  cargo +1.78.0 build --release --locked --lib --target wasm32-unknown-unknown {{args}}

# Build the converter and its adapters, then check them as the chain would.
check-xluna: (wasm "-p" "pfc-lst-to-xluna" "-p" "pfc-lst-adapter-steak" "-p" "pfc-lst-adapter-eris")
  cosmwasm-check target/wasm32-unknown-unknown/release/pfc_lst_*.wasm
  python3 scripts/check-wasm-locals.py target/wasm32-unknown-unknown/release/pfc_lst_*.wasm

optimize:
  docker run --rm -v "$(pwd)":/code \
    --mount type=volume,source="$(basename "$(pwd)")_cache",target=/target \
    --mount type=volume,source=registry_cache,target=/usr/local/cargo/registry \
    --platform linux/amd64 \
    cosmwasm/optimizer:0.16.0

# wasmvm 2 refuses a function with more than 100 locals; cosmwasm-check does not report it.
check-wasm:
  python3 scripts/check-wasm-locals.py artifacts/*.wasm
