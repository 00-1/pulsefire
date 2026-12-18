#!/bin/sh
# Run the default Quest host suite, including the callback_rt integration test.
cd "$(dirname "$0")/../crates/quest" || exit 1
if [ -f ~/.local/zigcc/env.sh ]; then
    . ~/.local/zigcc/env.sh
fi
exec cargo test -- --test-threads=6
