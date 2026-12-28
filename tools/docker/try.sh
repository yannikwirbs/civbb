#!/bin/sh
# Runs the node's image the two ways it is used, joins each node and stops it (ADR 0277): tools/docker/try.sh <image>
# Needs docker, jq, sudo and cargo.
set -eu

image=${1:?usage: try.sh <image>}
here=$(cd "$(dirname "$0")" && pwd)
name=civbb-try
work=$(mktemp -d)

cleanup() {
    docker rm -f "$name" >/dev/null 2>&1 || true
    docker volume rm "$name" >/dev/null 2>&1 || true
    sudo rm -rf "$work"
}
trap cleanup EXIT

fail() {
    docker logs "$name" >&2 || true
    echo "try.sh: $*" >&2
    exit 1
}

# Waits up to 10 s until the node has said $1 times that it is ready.
ready() {
    tries=0
    until [ "$(docker logs "$name" 2>&1 | grep -c 'civbb-node: listening on')" -ge "$1" ]; do
        tries=$((tries + 1))
        [ "$tries" -lt 100 ] || fail "not ready"
        sleep 0.1
    done
}

# The running container: join the node on port $1, stop it with signal $2, start it again.
check() {
    ready 1
    docker cp "$name:/home/container/node.der" "$work/node.der"
    (cd "$here/../.." && CIVBB_NODE_ADDR="127.0.0.1:$1" CIVBB_NODE_CERT="$work/node.der" \
        cargo test --locked -p civbb-node --test all joins_a_node_elsewhere -- --ignored) >"$work/test.log" 2>&1 ||
        { cat "$work/test.log" >&2; fail "cannot join"; }
    grep -q '1 passed' "$work/test.log" || fail "the test that joins did not run"

    before=$(date +%s%N)
    docker stop -s "$2" -t 10 "$name" >/dev/null
    ms=$((($(date +%s%N) - before) / 1000000))
    echo "try.sh: stopped in $ms ms"
    [ "$ms" -lt 2000 ] || fail "too slow to stop"
    code=$(docker inspect -f '{{.State.ExitCode}}' "$name")
    [ "$code" = 0 ] || fail "exit code $code"

    docker start "$name" >/dev/null
    ready 2
    docker cp "$name:/home/container/node.der" "$work/node.again.der"
    cmp "$work/node.der" "$work/node.again.der" || fail "another certificate after a restart"
    docker rm -f "$name" >/dev/null
    rm "$work/node.der" "$work/node.again.der"
}

echo "try.sh: as compose.yml runs it"
docker run -d --name "$name" --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges \
    -v "$name:/home/container" -p 7777:7777/udp "$image" >/dev/null
check 7777 TERM

# Wings: the host's own user, a terminal, the egg's command in STARTUP, the server's files mounted, stopped by SIGINT.
echo "try.sh: as Pelican's Wings runs it"
startup=$(jq -r '.startup_commands | to_entries[0].value' "$here/egg-civbb-node.json" |
    sed 's/{{SERVER_PORT}}/7801/g; s/{{MAX_PLAYERS}}/80/g')
mkdir "$work/data"
sudo chown 988:988 "$work/data"
docker run -d -t --name "$name" --user 988:988 --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges \
    -e STARTUP="$startup" -e SERVER_PORT=7801 -e MAX_PLAYERS=80 -e FLIGHT=0 \
    -v "$work/data:/home/container" -p 7801:7801/udp "$image" >/dev/null
check 7801 INT
echo "try.sh: ok"
