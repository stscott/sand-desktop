import QtQuick
import Quickshell.Io
import qs.Commons
import qs.Ui

// On/off switch for sand-desktop (a separate process run by the systemd user
// service sand-desktop.service). Left click enables or disables the service,
// right click summons a random visitor. No polling: the state is read when the
// widget loads, after a click, on hover, and when `sand-desktop on|off|toggle`
// calls `omarchy-shell stscott.sand-desktop refresh`.
BarWidget {
  id: root
  moduleName: "stscott.sand-desktop"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  property bool running: false
  property bool refreshPending: false
  readonly property var visitors: ["pug", "cat", "ostrich", "beetle", "camel", "sandworm", "rake", "elephant"]

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  function refresh() {
    if (statusProc.running) refreshPending = true
    else statusProc.running = true
  }

  Component.onCompleted: refresh()

  ShellIpc {
    target: "stscott.sand-desktop"
    function refresh(): void { root.broadcast("refresh") }
  }

  Process {
    id: statusProc
    command: ["systemctl", "--user", "is-active", "--quiet", "sand-desktop.service"]
    onExited: function(exitCode) {
      root.running = exitCode === 0
      if (root.refreshPending) {
        root.refreshPending = false
        Qt.callLater(root.refresh)
      }
    }
  }

  Process {
    id: toggleProc
    command: ["systemctl", "--user", root.running ? "disable" : "enable", "--now", "--quiet", "sand-desktop.service"]
    onExited: root.broadcast("refresh")
  }

  Process {
    id: visitProc
    property string visitor: ""
    command: ["sh", "-c", "exec \"$HOME/.local/bin/sand-desktop\" ctl visit \"$1\"", "sh", visitor]
  }

  Connections {
    target: button
    function onTooltipHoveredChanged() { if (button.tooltipHovered) root.refresh() }
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: "\u{F0D7C}"
    dimmed: !root.running
    tooltipText: root.running ? strings.t("tooltip.on") : strings.t("tooltip.off")
    onPressed: function(mouseButton) {
      if (mouseButton === Qt.RightButton) {
        if (!root.running || visitProc.running) return
        visitProc.visitor = root.visitors[Math.floor(Math.random() * root.visitors.length)]
        visitProc.running = true
      } else if (!toggleProc.running) {
        toggleProc.running = true
      }
    }
  }
}
