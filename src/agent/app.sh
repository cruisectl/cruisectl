# It needs bash and what every Linux has, since nothing else is sure to be there.

# Each sandbox has a first process of its own. What another one has left here counts for
# nothing, because its numbers of processes mean somebody else now.
read -r first </proc/1/stat
first=(${first##*) })
state="${TMPDIR:-/tmp}/cruisectl-app-${first[19]}"
log="$state/log"
mkdir -p "$state" || exit 6

# All that the app starts gets this limit of its own, which nothing else has and no program
# changes. So all of it can be found, also what goes to the background with a session of its own
# or writes over its environment, as some databases do.
mark=4321
most=$(ulimit -H -i)
if [ "$most" != unlimited ] && [ "$most" -le "$mark" ]; then
    mark=$((most - 1))
fi
# The one around the app can have it by chance, and then a stop would end that too.
if [ "$(ulimit -S -i)" = "$mark" ]; then
    mark=$((mark - 1))
fi

# Two at once would start the app twice, and the second one finds its port taken. Nobody keeps
# the turn while they wait for the app, and it is free again whatever ends its owner.
take_turn() {
    if ! command -v flock >/dev/null; then
        echo "The program \"flock\" is missing, which lets only one start or stop run at a time."
        exit 6
    fi
    exec {turn}>>"$state/turn" && flock -w 60 "$turn" && return
    echo "Another start or stop of the app isn't over yet."
    exit 6
}

end_turn() {
    exec {turn}>&-
}

# Keeps the end of what the app writes. Each `dd` takes only what is there, because some hold
# back a block until the next one comes.
keep_log() {
    local size=0 before
    while :; do
        before=$size
        dd bs=65536 count=1 oflag=append conv=notrunc status=none of="$log"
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
    # It waits for the program that runs, which could otherwise lose its terminal before its
    # last words.
    local command="trap 'exit 143' TERM; $command_of_app"
    if [ -n "$path" ]; then
        (ulimit -S -i "$mark" && exec bash -e -o pipefail -c "$command") </dev/null
        return
    fi
    local inner
    printf -v inner 'stty rows 24 cols 80; ulimit -S -i %s && exec bash -e -o pipefail -c %q' \
        "$mark" "$command"
    # Nobody types, but the end of its input could end the program.
    SHELL=/bin/bash TERM=xterm-256color script -qefc "$inner" /dev/null <>"$state/keys"
}

processes_of_app() {
    local file
    for file in $(grep -ls "^Max pending signals  *$mark " /proc/[0-9]*/limits); do
        file=${file%/limits}
        echo "${file#/proc/}"
    done
}

# Whether the shell around the app is there. It comes before the app and ends after it.
is_open() {
    [ -s "$state/shell" ] && kill -0 "$(<"$state/shell")" 2>/dev/null
}

start_app() {
    if is_open && [ ! -s "$state/code" ]; then
        end_turn
        wait_for_app
        return
    fi
    # Something that it has started can still have the port.
    stop_app || return
    if [ -n "$path" ] && is_port_taken; then
        echo "Something else listens at port $port already, so nobody could tell whether the app does."
        return 6
    fi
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
    # With this, a signal for the group of this script doesn't reach the app.
    set -m
    {
        {
            run_app
            echo "$?" >"$state/code"
        } 2>&1 | keep_log
    } </dev/null >/dev/null 2>&1 {turn}>&- &
    echo "$!" >"$state/shell"
    # Otherwise bash tells how it ended, with lines of this script.
    disown
    set +m
    end_turn
    wait_for_app
}

wait_for_app() {
    local begin=$SECONDS answer
    while :; do
        if [ -s "$state/code" ] || ! is_open; then
            say_the_end
            return
        fi
        if [ -n "$path" ]; then
            is_ready $((begin + patience)) && break
            if [ "$SECONDS" -ge $((begin + patience)) ]; then
                echo "The app is not ready after $patience seconds: $answer."
                last_words
                return 4
            fi
        elif [ $((SECONDS - begin)) -ge 3 ]; then
            break
        fi
        sleep 0.5
    done
    echo "The app is ready."
}

# Says in `answer` what came back, unless it is good. An app that is just starting can take a
# call and forget it, so none may last for long.
is_ready() {
    local host said left
    answer="nothing listens at port $port"
    for host in 127.0.0.1 ::1; do
        left=$(($1 - SECONDS))
        [ "$left" -le 10 ] || left=10
        [ "$left" -ge 1 ] || left=1
        said=$(call "$left" "$host")
        case "$?:$said" in
        1:*) ;;
        *:[23][0-9][0-9]) return 0 ;;
        *:[0-9]*) answer="it answers with $said" ;;
        *:?*) answer="what it answers at port $port isn't HTTP" ;;
        *) answer="something listens at port $port, but doesn't answer" ;;
        esac
    done
    return 1
}

is_port_taken() {
    local host
    for host in 127.0.0.1 ::1; do
        timeout 1 bash -c 'exec 3<>"/dev/tcp/$1/$2"' look "$host" "$port" 2>/dev/null
        [ $? -eq 1 ] || return 0
    done
    return 1
}

# Without `curl`, which can be missing. With 1, nobody took the call. A full queue would hold it
# for minutes, and bash itself has no limit for that.
call() {
    timeout "$1" bash -c "$(declare -f ask); ask \"\$@\"" ask "$2" "$port" "$path" 2>/dev/null
}

ask() {
    local version code
    exec 3<>"/dev/tcp/$1/$2" || return 1
    printf 'GET %s HTTP/1.1\r\nHost: localhost:%s\r\nAccept: */*\r\nConnection: close\r\n\r\n' \
        "$3" "$2" >&3
    read -r -n 100 -u 3 version code _
    code=${code%$'\r'}
    if [[ $version == HTTP/1.? && $code == [1-9][0-9][0-9] ]]; then
        echo "$code"
    elif [ -n "$version" ]; then
        echo other
    fi
    return 0
}

say_the_end() {
    local code
    code=$(<"$state/code")
    wait_for_log
    if [ -z "$path" ] && [ "$code" = 0 ]; then
        echo "The app is ready. It ended without a fault."
        return 0
    fi
    echo "The app ended${code:+ with the code $code}."
    last_words
    return 3
}

# Its last words are perhaps still on their way.
wait_for_log() {
    for _ in {1..20}; do
        [ ! -s "$state/is_logged" ] && is_open || break
        sleep 0.1
    done
}

last_words() {
    local LC_ALL=C text
    text=$(cat "$log.old" "$log" 2>/dev/null | tail -n "${1:-100}" | tail -c 20001 | tr -d '\0')
    # The first line isn't whole then, and could begin inside a color.
    if [ "${#text}" -ge 20000 ]; then
        text=${text#*$'\n'}
    fi
    [ -z "$text" ] || printf '%s\n' "$text"
}

stop_app() {
    local try all
    for try in {0..100}; do
        all=$(processes_of_app)
        if [ -z "$all" ]; then
            wait_for_log
            return 0
        fi
        # Once, since many end at once if they are asked again. What they start for their end
        # isn't asked at all.
        if [ "$try" -eq 0 ]; then
            kill -TERM $all 2>/dev/null
        elif [ "$try" -gt 50 ]; then
            kill -KILL $all 2>/dev/null
        fi
        sleep 0.1
    done
    echo "The app could not be ended."
    return 5
}

case "${1-}" in
start) take_turn && start_app ;;
stop) take_turn && stop_app ;;
restart) take_turn && stop_app && start_app ;;
log) last_words "${2-}" ;;
*)
    echo "Say what to do: start, stop, restart or log. After \"log\", a number says how many lines."
    exit 2
    ;;
esac
