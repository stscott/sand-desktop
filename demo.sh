#!/bin/bash
# sand-desktop demo: a guided show of every trick. Press Enter to advance each act.
# Run it in a terminal: ./demo.sh   (Ctrl-C quits; the sand stays as it is). Needs foot and jq.
set -u
C=sand-desktop
HERE=$(dirname "$(readlink -f "$0")")
W=$(hyprctl monitors -j | jq '.[0].width')
H=$(hyprctl monitors -j | jq '.[0].height')
DEMO_TITLE="sand-demo"

say() { # headline, description
  omarchy-notification-send -t 6000 "$1" "$2" >/dev/null 2>&1
  printf '\n\033[1;33m%s\033[0m  %s\n' "$1" "$2"
}
next() { printf '\033[2m[Enter] %s\033[0m ' "${1:-next}"; read -r; }
busy() { $C ctl status | grep -qE "^[A-Z0-9-]+: (elephant|pug|cat|ostrich|beetle|anteater|camel|sandworm|rake) "; }
wait_visitor() { # wait for the current visitor to arrive, then to leave
  for _ in $(seq 20); do busy && break; sleep 0.25; done
  while busy; do sleep 0.5; done
}
wait_idle() { for _ in $(seq 60); do $C ctl status | grep -q "state idle" && return; sleep 0.5; done; }
grains() { $C ctl status | grep -oE "grains [0-9]+" | tail -1 | cut -d' ' -f2; }
rain() { # sand falling from the top across the screen
  local n=$1 i
  for i in 1 2 3 4 5 6 7; do $C ctl pour $((W * i / 8)) 120 $((n / 7)) >/dev/null; sleep 0.15; done
}
demo_window() { hyprctl clients -j | jq -r --arg t "$DEMO_TITLE" '.[] | select(.title == $t) | .address' | head -1; }

$C ctl status >/dev/null 2>&1 || { echo "sand-desktop is not running: systemctl --user start sand-desktop"; exit 1; }
$C ctl draw off >/dev/null

say "Sand Desktop" "A falling-sand world living on top of the desktop."
next "start"
(( $(grains) < 120000 )) && { rain 150000; wait_idle; }

say "1. It's real sand" "Every grain is simulated on the GPU. Watch it pour and settle into dunes."
rain 60000; wait_idle
next

say "2. Windows are slippery glass" "Sand landing on a window slides off its sides."
hyprctl dispatch "hl.dsp.exec_cmd(\"foot --title $DEMO_TITLE $HERE/scripts/colorbars.sh\", { float = true, size = \"1400 900\", move = \"$((W / 2 - 700)) $((H / 2 - 600))\" })" >/dev/null
for _ in $(seq 20); do [[ -n $(demo_window) ]] && break; sleep 0.25; done
sleep 1
$C ctl pour $((W / 2)) 150 50000 >/dev/null; wait_idle
next "dissolve the window"

A=$(demo_window)
if [[ -n $A ]]; then
  say "3. Closing a window" "Super+W crumbles any window into sand in its own colours."
  $C ctl dissolve "$A" >/dev/null; sleep 1; wait_idle
else
  say "3. Closing a window" "(demo window didn't open; try Super+W on any window)"
fi
next "visitors"

say "4. The pug" "Click it to pet it! Pet it a few times for a belly roll."
$C ctl visit pug >/dev/null; wait_visitor
next

say "5. The cat" "It has... business to attend to."
$C ctl visit cat >/dev/null; wait_visitor
next

say "6. The dung beetle" "It smells what the cat left behind."
$C ctl visit beetle >/dev/null; wait_visitor
next

say "7. The ostrich" "Nervous. Move the mouse near it, or click it."
$C ctl visit ostrich >/dev/null; wait_visitor
next

say "8. The camel" "Unbothered. Bring the mouse close... it spits."
$C ctl visit camel >/dev/null; wait_visitor
next

say "9. Write in the sand" "Drag with the left mouse button on the desktop. Press Enter here when done."
$C ctl draw on >/dev/null
read -r
$C ctl draw off >/dev/null
next "rumble"

say "10. Rumble" "A sand dredger gets greedy. Click it to honk the horn."
$C ctl visit sandworm >/dev/null; wait_visitor
next "finale"

say "11. Finale: the elephant" "Too much sand? Call the cleaner."
# One bounded visit: `feed all` keeps sending elephants until the screen is clear.
$C ctl feed 120000 >/dev/null; wait_visitor
next "put the dunes back"
rain 150000; wait_idle
next "tidy up"

say "12. The groundskeeper bot" "Fresh sand is messy. Click it to make it happy."
$C ctl visit rake >/dev/null; wait_visitor
say "Sand Desktop" "That's the show. Pugs visit about 20 times an hour on their own."
