import QtCore
import QtQuick
import Quickshell.Io
import qs.Common

QtObject {
    id: root
    property string pluginId
    property var pluginService

    function rgb(color) {
        return [color.r, color.g, color.b];
    }

    readonly property string palette: JSON.stringify({
        background: rgb(Theme.surface),
        text: rgb(Theme.surfaceText),
        accent: rgb(Theme.primary),
        selection: rgb(Theme.primaryContainer)
    })

    Component.onCompleted: publish.restart()
    onPaletteChanged: publish.restart()

    readonly property FileView output: FileView {
        path: Paths.strip(StandardPaths.writableLocation(StandardPaths.GenericConfigLocation).toString()) + "/axial/palette.yaml"
        preload: false
    }

    // Publish one consistent palette after the theme transition.
    readonly property Timer publish: Timer {
        interval: 250
        onTriggered: output.setText(root.palette + "\n")
    }
}
