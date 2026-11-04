#!/bin/sh
# Keeps the playground server running; restart it with:
#   pkill -TERM -f 'Python -I playground/server.py 8850$'
cd "$(dirname "$0")/.." || exit 1
while true; do
    python3 -I playground/server.py 8850
    sleep 1
done
