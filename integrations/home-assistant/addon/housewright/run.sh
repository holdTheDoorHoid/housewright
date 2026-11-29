#!/bin/sh
# Starts the sync server and the bridge inside the add-on. Everything is
# kept in /data, which Home Assistant backs up with the add-on.
set -eu

OPTIONS=/data/options.json
opt() { jq -r "$1" "$OPTIONS"; }

mkdir -p /data/server /data/bridge
chmod 700 /data/server /data/bridge

# Tokens never go to the log (logs get copied into bug reports and are
# shown to every Home Assistant admin). They are left in a folder only
# Home Assistant (and add-ons given its config folder) can read:
# /homeassistant here is Home Assistant's own config folder.
HA_DIR=""
if [ -d /homeassistant ]; then
    HA_DIR=/homeassistant/housewright
fi
# share NAME VALUE: write VALUE to $HA_DIR/NAME, readable by root only.
share() {
    [ -n "$HA_DIR" ] || return 1
    (
        umask 077
        mkdir -p "$HA_DIR" && chmod 700 "$HA_DIR" &&
            printf '%s\n' "$2" >"$HA_DIR/$1.new" && chmod 600 "$HA_DIR/$1.new" &&
            mv -f "$HA_DIR/$1.new" "$HA_DIR/$1"
    )
}

pids=""

if [ "$(opt '.server')" = "true" ]; then
    set -- --listen 0.0.0.0:8787 --data-dir /data/server \
        --household-quota-mb "$(opt '.household_quota_mb')"
    reg_token=""
    if [ "$(opt '.open_registration')" = "true" ]; then
        set -- "$@" --open-registration
        [ -z "$HA_DIR" ] || rm -f "$HA_DIR/registration-token"
    else
        # Made here (not by the server, which would print it): 15 random
        # bytes as grouped Base32, the server's own format.
        reg=/data/server/registration-token
        if [ ! -s "$reg" ]; then
            (umask 077 && head -c 15 /dev/urandom | base32 | sed 's/..../&-/g; s/-$//' >"$reg")
        fi
        reg_token="$(cat "$reg")"
    fi
    if [ "$(opt '.ssl')" = "true" ]; then
        set -- "$@" --tls-cert "/ssl/$(opt '.certfile')" --tls-key "/ssl/$(opt '.keyfile')"
    fi
    # Plain HTTP: phones need HTTPS, so put a proxy with a certificate in
    # front (for example the NGINX Proxy Manager add-on). Only when the
    # option says one is there does the server trust the client address
    # the proxy passes on (X-Forwarded-For): port 8787 is published, and a
    # client reaching it directly could otherwise claim any address and
    # slip past the server's limits on repeated attempts.
    if [ "$(opt '.behind_proxy')" = "true" ]; then
        set -- "$@" --behind-proxy
    fi
    echo "Starting the Housewright sync server on port 8787."
    if [ -n "$reg_token" ]; then
        if share registration-token "$reg_token"; then
            echo "The registration token (typed once in the app when turning on sync) is in"
            echo "Home Assistant's config folder: housewright/registration-token."
        else
            echo "The registration token is in the add-on's data folder: server/registration-token."
        fi
        # Given to the server alone (not exported), so it does not print it.
        HW_REGISTRATION_TOKEN="$reg_token" housewright-server "$@" &
    else
        housewright-server "$@" &
    fi
    pids="$pids $!"
    unset reg_token
fi

if [ "$(opt '.bridge')" = "true" ]; then
    # The bridge's API listens on the add-on network only (port 8788 is not
    # published to the host), where Home Assistant reaches it by the
    # add-on's host name.
    echo "Starting the Housewright bridge for Home Assistant."
    echo "In Home Assistant, add the Housewright integration with:"
    echo "  address: http://$(hostname):8788"
    token="$(housewright-bridge --data-dir /data/bridge token)"
    if share bridge-token "$token"; then
        echo "  token:   leave it empty; Home Assistant reads it from housewright/bridge-token"
        echo "           in its config folder."
    else
        echo "  token:   in the add-on's data folder, bridge/api-token."
    fi
    unset token
    housewright-bridge --data-dir /data/bridge serve --listen 0.0.0.0:8788 &
    pids="$pids $!"
fi

if [ -z "$pids" ]; then
    echo "Both the server and the bridge are switched off in the options; nothing to do."
    exit 0
fi

trap 'kill $pids 2>/dev/null' TERM INT
# Stop when either program stops, so Supervisor can restart the add-on.
while :; do
    for p in $pids; do
        if ! kill -0 "$p" 2>/dev/null; then
            kill $pids 2>/dev/null || true
            wait || true
            exit 1
        fi
    done
    sleep 5
done
