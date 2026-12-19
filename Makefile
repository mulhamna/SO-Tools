.PHONY: build test tui

build:
	cargo build --release --locked

test:
	cargo test --locked

tui:
	cargo run --locked -- --demo-tui
