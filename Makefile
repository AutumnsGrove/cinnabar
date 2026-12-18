.PHONY: help check fmt lint test deny audit

help:
	@echo "make check   fmt --check, clippy -D warnings, test, deny, tools (what CI runs)"
	@echo "make fmt     rewrite the source with rustfmt"
	@echo "make lint    clippy over every target, warnings are errors"
	@echo "make test    every unit and integration test"
	@echo "make deny    licences, advisories, duplicates, banned crates (deny.toml)"
	@echo "make audit   advisories against Cargo.lock (cargo audit)"

check:
	cargo fmt --check
	$(MAKE) lint
	$(MAKE) test
	$(MAKE) deny
	python3 -m unittest discover -s tools -p 'test_*.py'
	bash deploy/watcher/test.sh

fmt:
	cargo fmt

lint:
	cargo clippy --all-targets -- -D warnings

# Plain `cargo test` stops at the first failing test binary; --no-fail-fast runs the rest too.
test:
	cargo test --no-fail-fast

deny:
	cargo deny check

audit:
	cargo audit
