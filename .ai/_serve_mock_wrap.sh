#!/usr/bin/env bash
export AMPLIFIER_SERVE_CMD="python3 /Users/michaeljabbour/dev/newtui-rust-wt/question-tool-client/backend/serve_mock.py"
exec /Users/michaeljabbour/dev/newtui-rust-wt/question-tool-client/target/debug/amplifier-newtui-rs "$@"
