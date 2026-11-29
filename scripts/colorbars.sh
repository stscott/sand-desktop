#!/bin/sh
while :; do for c in 41 42 43 44 45 46; do printf "\033[${c}m%300s\033[0m\n" " "; done; sleep 0; [ $((n+=1)) -gt 8 ] && break; done; sleep 600
