#!/bin/bash
# Once a minute: resident memory (RSS) and 32-bit address space used by the game (Linux, needs gawk, reads /proc/<pid>/maps).
# One log per game session: $FA_MEM_DIR/fa-mem-<game id>.log (default ~/fa-mem/), same line format as before:
#   HH:MM:SS rss=368Mo adresses32=1221Mo
# <game id> is read from the ForgedAlliance.exe command line (game_<id>.log, /gameid <id> or /uid <id>);
# if none is found the session is named <yyyymmdd-HHMMSS>-<pid>.
# shortcut: the command-line id is best effort (not checked against every launcher), see the fallback name.
dir=${FA_MEM_DIR:-$HOME/fa-mem}
mkdir -p "$dir"
last=""; file=""
while true; do
  p=$(for q in $(pgrep -f ForgedAlliance.exe); do echo "$(ps -o rss= -p "$q") $q"; done | sort -n | tail -1 | awk '{print $2}')
  if [ -n "$p" ]; then
    if [ "$p" != "$last" ]; then
      last=$p
      cmd=$(tr '\0' ' ' < /proc/"$p"/cmdline)
      id=$(echo "$cmd" | grep -oE 'game_[0-9]+\.log|/(gameid|uid) [0-9]+' | grep -oE '[0-9]+' | head -1)
      file="$dir/fa-mem-${id:-$(date +%Y%m%d-%H%M%S)-$p}.log"
    fi
    used=$(awk '{split($1,a,"-"); s=strtonum("0x" a[1]); e=strtonum("0x" a[2]); if (e <= 4294967296 && $2 != "---p") t += e - s} END {printf "%d", t/1048576}' /proc/"$p"/maps)
    echo "$(date +%T) rss=$(( $(ps -o rss= -p "$p") / 1024 ))Mo adresses32=${used}Mo" >> "$file"
  else
    last=""
  fi
  sleep 60
done
