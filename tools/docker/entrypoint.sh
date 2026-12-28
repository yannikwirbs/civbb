#!/bin/sh
# Starts the node in its container (ADR 0277): the arguments if there are any, else Pelican's STARTUP, else a node on
# SERVER_PORT for MAX_PLAYERS. FLIGHT=1 or true lets players fly. It must end with exec: signals are for the node.
set -eu -f

if [ "$#" -eq 0 ]; then
    if [ -n "${STARTUP:-}" ]; then
        # Split into words; no shell reads it.
        set -- $STARTUP
    else
        set -- civbb-node serve --listen "0.0.0.0:${SERVER_PORT:-7777}" --max-players "${MAX_PLAYERS:-80}" \
            --identity node.pem --cert node.der --items items
    fi
fi
if [ "${1:-} ${2:-}" = "civbb-node serve" ]; then
    case "${FLIGHT:-}" in
    1 | true) set -- "$@" --flight ;;
    esac
    # The node does not start without the folder it is told to read.
    mkdir -p items
fi
exec "$@"
