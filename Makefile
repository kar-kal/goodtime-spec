.PHONY: fmt fmt-check test clippy check

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

test:
	cargo test --workspace

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

check:
	./tools/verify.sh
