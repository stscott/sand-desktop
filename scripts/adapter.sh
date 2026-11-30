# Sourced by check.sh and sweep.sh: when SAND_ADAPTER is unset and nvidia-smi lists a GPU with no
# connected display output, run the test renders there so they stay off the display GPU.
# Otherwise (no such GPU, no nvidia-smi, or it fails) SAND_ADAPTER stays unset and wgpu picks
# its default adapter. Outputs are read from sysfs, which also counts a monitor that is asleep.
if [[ -z ${SAND_ADAPTER:-} ]] && command -v nvidia-smi >/dev/null; then
  spare=$(nvidia-smi --query-gpu=name,pci.bus_id --format=csv,noheader 2>/dev/null |
    while IFS=, read -r name bus; do
      bus=${bus# } bus=${bus,,} bus=${bus#0000} # 00000000:61:00.0 -> 0000:61:00.0
      if ! grep -qsx connected /sys/bus/pci/devices/"$bus"/drm/card*/card*-*/status; then
        echo "$name"
        break
      fi
    done) || true
  if [[ -n $spare ]]; then export SAND_ADAPTER=$spare; fi
  unset spare
fi
