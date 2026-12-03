.PHONY: fmt fmt-check test clippy check release release-binary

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

release:
	python3 tools/release.py --output dist/release --full

release-binary:
	python3 tools/release.py --output dist/release
