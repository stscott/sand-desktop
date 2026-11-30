# Sourced by check.sh and sweep.sh: when SAND_ADAPTER is unset and nvidia-smi lists a GPU that
# drives no display, run the test renders there so they stay off the display GPU. Otherwise
# SAND_ADAPTER stays unset and wgpu picks its default adapter.
if [[ -z ${SAND_ADAPTER:-} ]] && command -v nvidia-smi >/dev/null; then
  spare=$(nvidia-smi --query-gpu=name,display_active --format=csv,noheader 2>/dev/null |
    awk -F', ' '$2 == "Disabled" { print $1; exit }')
  if [[ -n $spare ]]; then export SAND_ADAPTER=$spare; fi
  unset spare
fi
