# It needs bash and what every Linux has, since nothing else is sure to be there.

# Each sandbox has a first process of its own. What another one has left here counts for
# nothing, because its numbers of processes mean somebody else now.
read -r first </proc/1/stat
first=(${first##*) })
state="${TMPDIR:-/tmp}/cruisectl-app-${first[19]}"
log="$state/log"
mkdir -p "$state" || exit 6

# Keeps the end of what the app writes. It goes on when the app is told to end, for the last
# words.
keep_log() {
    trap '' TERM
    local size=0 before
    while :; do
        before=$size
        # It writes at once what it gets, and counts how often it gets something, not how much.
        dd bs=16384 count=64 oflag=append conv=notrunc status=none of="$log"
        size=$(stat -c %s "$log")
        [ "$size" -gt "$before" ] || break
        if [ "$size" -ge "$half_a_log" ]; then
            mv -f "$log" "$log.old"
            : >"$log"
            size=0
        fi
    done
    # If the disk is full, the app may still go on.
    cat >/dev/null
    echo yes >"$state/is_logged"
}

run_app() {
    if [ -n "$path" ]; then
        bash -e -o pipefail -c "$command_of_app" </dev/null
        return
    fi
    local inner
    printf -v inner 'stty rows 24 cols 80; exec bash -e -o pipefail -c %q' "$command_of_app"
    # Nobody types, but the end of its input could end the program.
    SHELL=/bin/bash TERM=xterm-256color script -qefc "$inner" /dev/null <>"$state/keys"
}

is_running() {
    [ -s "$state/group" ] && kill -0 -- "-$(<"$state/group")" 2>/dev/null
}

start_app() {
    if is_running && [ ! -s "$state/code" ]; then
        echo "The app runs already."
        return 0
    fi
    # Something that it has started can still have the port.
    stop_app || return
    local file
    for file in log log.old code is_logged; do
        : >"$state/$file" || return 6
    done
    if [ -z "$path" ]; then
        if ! command -v script >/dev/null; then
            echo "The program \"script\" is missing, which gives the app a terminal."
            return 6
        fi
        [ -p "$state/keys" ] || mkfifo "$state/keys" || return 6
    fi
    # With this, the app and all that it starts are one group.
    set -m
    {
        {
            run_app
            echo "$?" >"$state/code"
        } 2>&1 | keep_log
    } </dev/null >/dev/null 2>&1 &
    echo "$!" >"$state/group"
    set +m
    wait_for_app
}

wait_for_app() {
    local begin=$SECONDS left
    while :; do
        if [ -s "$state/code" ] || ! is_running; then
            say_the_end
            return
        fi
        left=$((begin + patience - SECONDS))
        if [ -n "$path" ]; then
            if [ "$left" -le 0 ]; then
                echo "The app is not ready after $patience seconds."
                last_words
                return 4
            fi
            answers "$left" && break
        elif [ $((SECONDS - begin)) -ge 3 ]; then
            break
        fi
        sleep 0.5
    done
    echo "The app is ready."
}

# Without `curl`, which can be missing. An app that is just starting can take a call and forget
# it, so none may last for long.
answers() {
    local host code left=$1
    [ "$left" -le 10 ] || left=10
    for host in 127.0.0.1 ::1; do
        code=$(ask "$host" "$left" 2>/dev/null)
        [[ $code == [23][0-9][0-9] ]] && return 0
    done
    return 1
}

ask() {
    local version code
    exec 3<>"/dev/tcp/$1/$port" || return
    printf 'GET %s HTTP/1.1\r\nHost: localhost:%s\r\nAccept: */*\r\nConnection: close\r\n\r\n' \
        "$path" "$port" >&3
    read -r -t "$2" -n 100 -u 3 version code _
    [[ $version == HTTP/1.? ]] && echo "$code"
}

say_the_end() {
    local code
    code=$(<"$state/code")
    # Its last words are perhaps still on their way.
    for _ in {1..20}; do
        [ -s "$state/is_logged" ] && break
        sleep 0.1
    done
    if [ -z "$path" ] && [ "$code" = 0 ]; then
        echo "The app is ready. It ended without a fault."
        return 0
    fi
    echo "The app ended${code:+ with the code $code}."
    last_words
    return 3
}

last_words() {
    cat "$log.old" "$log" 2>/dev/null | tail -n "${1:-100}" | tail -c 20000
}

stop_app() {
    is_running || return 0
    local group
    group=$(<"$state/group")
    kill -TERM -- "-$group" 2>/dev/null
    for _ in {1..50}; do
        is_running || return 0
        sleep 0.1
    done
    kill -KILL -- "-$group" 2>/dev/null
    for _ in {1..50}; do
        is_running || return 0
        sleep 0.1
    done
    echo "The app could not be ended."
    return 5
}

case "${1-}" in
start) start_app ;;
stop) stop_app ;;
restart) stop_app && start_app ;;
log) last_words "${2-}" ;;
*)
    echo "Say what to do: start, stop, restart or log. After \"log\", a number says how many lines."
    exit 2
    ;;
esac
